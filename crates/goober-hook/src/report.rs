//! What the hook program tells the engine.
//!
//! One report is one JSON object on one connection. It says that something
//! happened in a coding session and, when the session waits for the user, what
//! it asks. It never has what the user wrote, what the agent wrote, or what is
//! in a file.

use serde::{Deserialize, Serialize};

/// The largest report. The engine reads no more than this.
pub const REPORT_BYTES: usize = 64 * 1024;

/// The longest question, in characters. What is cut off is replaced by
/// [`SHORTENED`].
pub const QUESTION_CHARS: usize = 500;

/// The end of a question that was cut.
pub const SHORTENED: &str = " Shortened. Open the terminal to read it all.";

/// The longest word, such as the name of a tool.
const WORD_CHARS: usize = 100;

/// More kinds of background work than anybody runs at once.
pub const BACKGROUND: usize = 100;

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Report {
    /// Says which terminal this is about. Nothing else in here does.
    pub token: String,
    /// When the hook started, in microseconds since 1970. Hooks that run beside
    /// each other can arrive in another order than they happened.
    pub at: u64,
    /// The name of the event, as the settings of the run have it and not as the
    /// input says.
    pub event: String,
    /// The input could not be read to its end. The fields below may be missing.
    #[serde(default, skip_serializing_if = "is_false")]
    pub cut_off: bool,
    /// The id that the tool gives its conversation.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub session: Option<String>,
    /// The folder of the session. Only when one starts.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub folder: Option<String>,
    /// One word that says more about the event: how a session started, which
    /// notification it is, why a turn failed.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub detail: Option<String>,
    /// The name of the tool that the event is about.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tool: Option<String>,
    /// It happened in an agent that the session started, and not in the session
    /// itself.
    #[serde(default, skip_serializing_if = "is_false")]
    pub in_subagent: bool,
    /// The tool was told to go on in the background.
    #[serde(default, skip_serializing_if = "is_false")]
    pub in_background: bool,
    /// What still runs at the end of a turn, by its kind. None when the tool did
    /// not say.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub background: Option<Vec<String>>,
    /// How many times the session will wake up by itself. None when the tool did
    /// not say.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub wakeups: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub question: Option<Question>,
}

/// What a session waits for an answer to.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Question {
    pub about: About,
    /// One line, cut and without hidden characters.
    pub text: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum About {
    /// A command that wants to run.
    #[serde(rename = "command")]
    CommandLine,
    /// A file that wants to be changed or read.
    File,
    Url,
    /// A question in words.
    Question,
}

impl About {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::CommandLine => "command",
            Self::File => "file",
            Self::Url => "url",
            Self::Question => "question",
        }
    }
}

impl Question {
    pub fn new(about: About, text: &str) -> Option<Self> {
        let text = question_text(text);
        (!text.is_empty()).then_some(Self { about, text })
    }
}

#[allow(clippy::trivially_copy_pass_by_ref)] // What serde calls.
fn is_false(it: &bool) -> bool {
    !it
}

/// Text that may be shown as a question: one line, without characters that hide
/// something or control a terminal, and cut to what is allowed. Doing it again
/// changes nothing.
pub fn question_text(text: &str) -> String {
    let body = text.strip_suffix(SHORTENED).unwrap_or(text);
    // Never more than is needed of a text that can be very long.
    let most = body
        .char_indices()
        .nth(QUESTION_CHARS * 4)
        .map_or(body.len(), |(at, _)| at);
    let mut line = one_line(&body[..most]);
    let end = line.char_indices().nth(QUESTION_CHARS).map(|(at, _)| at);
    if end.is_some() || most < body.len() || body.len() < text.len() {
        line.truncate(end.unwrap_or(line.len()));
        line.truncate(line.trim_end().len());
        line.push_str(SHORTENED);
    }
    line
}

/// Line breaks and tabs become one space, other hidden characters go.
fn one_line(text: &str) -> String {
    let mut line = String::with_capacity(text.len());
    let mut hidden = goober_text::hidden(text).map(|(at, _)| at).peekable();
    for (at, it) in text.char_indices() {
        let hides = hidden.next_if_eq(&at).is_some();
        if it.is_whitespace() {
            if !line.ends_with(' ') && !line.is_empty() {
                line.push(' ');
            }
        } else if !hides {
            line.push(it);
        }
    }
    line.truncate(line.trim_end().len());
    line
}

/// A name that a program gave to something, if it looks like one.
pub fn word(text: &str) -> Option<String> {
    let fits = |it: char| it.is_ascii_alphanumeric() || " ._:/@+-".contains(it);
    let short = text.chars().take(WORD_CHARS + 1).count() <= WORD_CHARS;
    let good = !text.is_empty() && short && text.chars().all(fits);
    good.then(|| text.to_owned())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn questions_are_one_short_line() {
        for (text, shown) in [
            ("npm test", "npm test"),
            ("  a \r\n\t b\n", "a b"),
            ("\u{1b}]0;title\u{7}ls\u{1b}[31m", "]0;titlels[31m"),
            ("rm \u{202e}txt.exe\u{200b}", "rm txt.exe"),
            ("\u{0}\u{9b}\u{feff}", ""),
            (
                "caf\u{e9} \u{1F469}\u{200D}\u{1F4BB}",
                "caf\u{e9} \u{1F469}\u{200D}\u{1F4BB}",
            ),
        ] {
            assert_eq!(question_text(text), shown, "{text:?}");
        }
        assert_eq!(Question::new(About::CommandLine, "\u{200b}"), None);
    }

    #[test]
    fn long_questions_are_cut_and_say_so() {
        let fits = "\u{e9}".repeat(QUESTION_CHARS);
        assert_eq!(question_text(&fits), fits);
        let cut = question_text(&format!("{fits}x"));
        assert_eq!(cut, format!("{fits}{SHORTENED}"));
        assert_eq!(question_text(&cut), cut, "cutting again changes nothing");
        // Cut where only hidden characters were left to read.
        let hidden = question_text(&format!("ls{}rm", "\u{200b}".repeat(1_000_000)));
        assert_eq!(hidden, format!("ls{SHORTENED}"));
        // Nobody can pass a text off as a short one.
        let forged = question_text(&format!("ls{SHORTENED}{SHORTENED}"));
        assert!(forged.ends_with(SHORTENED));
    }

    #[test]
    fn words_are_names() {
        for good in ["Bash", "mcp__memory__create", "MCP task", "cloud session"] {
            assert_eq!(word(good).as_deref(), Some(good));
        }
        for bad in [
            "",
            "a\nb",
            "\u{1b}[0m",
            "caf\u{e9}",
            "a\"b",
            &"x".repeat(101),
        ] {
            assert_eq!(word(bad), None, "{bad:?}");
        }
    }
}
