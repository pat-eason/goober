//! The list of tasks at the end of a message.
//!
//! ```text
//! We are agreed, then.
//!
//! TASKS:
//! - Plant the beans | In the shade, two rows | done when: they are in the ground
//! ```
//!
//! The caller has made sure that the message came to its end by itself.

use goober_text::fence::Fences;

use crate::{Text, decisions, limits};

/// Stands alone above the list.
pub const HEADER: &str = "TASKS:";

const ITEM: &str = "- ";
const DONE_WHEN: &str = "done when:";

/// What a list gives.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Block {
    pub tasks: Vec<Text>,
    /// Lines that are not in the form, or say too much.
    pub skipped: usize,
    /// Lines that are fine, after as many as are taken.
    pub over: usize,
}

/// The list at the end of a message. None when there is none, or when there is
/// any doubt that the author meant it as one. That is also when the message has
/// the header of a question: [`decisions`] says so then.
pub fn read(message: &str) -> Option<Block> {
    if Headers::of(message).decisions.all > 0 {
        return None;
    }
    let mut block = Block::default();
    for line in lines_in(message)? {
        match task(line) {
            None => block.skipped += 1,
            Some(_) if block.tasks.len() == limits::PER_MESSAGE => block.over += 1,
            Some(task) => block.tasks.push(task),
        }
    }
    Some(block)
}

/// What a message says before its list, and all of it when it has none.
pub fn before(message: &str) -> &str {
    if read(message).is_none() {
        return message;
    }
    let lines = message.split_inclusive('\n');
    let before = lines.take_while(|line| line.trim_end_matches('\n') != HEADER);
    &message[..before.map(str::len).sum()]
}

/// The lines of a message, and whether each is the author's own: in no code and
/// in no quote.
fn lines(message: &str) -> impl Iterator<Item = (&str, bool)> {
    let mut fences = Fences::default();
    let mut quoted = false;
    message.split('\n').map(move |line| {
        let outside = fences.is_outside(line);
        // A quote goes on until an empty line, also without its mark.
        quoted = line.trim_start().starts_with('>') || (quoted && !line.trim().is_empty());
        (line, outside && !quoted)
    })
}

/// How often a header stands in a message.
#[derive(Debug, Default, PartialEq, Eq)]
pub(crate) struct Seen {
    /// As a line of the author's own.
    pub(crate) own: usize,
    /// Anywhere, so also where the author only shows it.
    pub(crate) all: usize,
}

/// The headers of a message, of both kinds.
#[derive(Debug, Default, PartialEq, Eq)]
pub(crate) struct Headers {
    pub(crate) tasks: Seen,
    pub(crate) decisions: Seen,
}

impl Headers {
    pub(crate) fn of(message: &str) -> Self {
        let mut headers = Self::default();
        for (line, own) in lines(message) {
            let asks = |line: &str| line.starts_with(decisions::HEADER);
            headers.tasks.own += usize::from(own && line == HEADER);
            headers.decisions.own += usize::from(own && asks(line));
            // Something in it can end a line for somebody, who then sees more
            // than one.
            for line in line.split(ends_a_line) {
                let start = line.trim_start();
                let shown = match start.starts_with('>') {
                    true => start.trim_start_matches(|it: char| it == '>' || it.is_whitespace()),
                    false => line,
                };
                headers.tasks.all += usize::from(shown == HEADER);
                headers.decisions.all += usize::from(asks(shown));
            }
        }
        headers
    }
}

/// The lines under the header, without their dash. The header is alone on its
/// line, and there only once. A line like it in code or in a quote means that
/// somebody shows a list, and then none is read. After the list there can only
/// be empty lines.
pub(crate) fn lines_in(message: &str) -> Option<Vec<&str>> {
    let mut found: Option<Vec<&str>> = None;
    let mut over = false;
    for (line, own) in lines(message) {
        if line == HEADER {
            if found.is_some() || !own {
                return None;
            }
            found = Some(Vec::new());
        } else if let Some(lines) = &mut found {
            if line.trim().is_empty() {
                over = true;
            } else if over {
                return None;
            } else {
                lines.push(line.strip_prefix(ITEM)?);
            }
        }
    }
    found
}

/// One line in the form `title | details | done when: check`. The last part can
/// have more bars in it.
pub(crate) fn task(line: &str) -> Option<Text> {
    let mut parts = line.splitn(3, '|');
    let (title, details, check) = (parts.next()?, parts.next()?, parts.next()?);
    let check = check.trim_start().strip_prefix(DONE_WHEN)?;
    let some = |text: String| (!text.is_empty()).then_some(text);
    Some(Text {
        title: some(part(title, limits::TITLE)?)?,
        details: some(part(details, limits::DETAILS)?),
        done_when: some(part(check, limits::DONE_WHEN)?),
    })
}

/// A part of a line without the spaces around it. None when it is too long, or
/// has something in it that ends a line for somebody.
pub(crate) fn part(text: &str, most: usize) -> Option<String> {
    if text.contains(ends_a_line) {
        return None;
    }
    let text = text.trim();
    text.chars().nth(most).is_none().then(|| text.to_owned())
}

/// Whether some program goes to the next line here.
pub(crate) fn ends_a_line(it: char) -> bool {
    matches!(it, '\n'..='\r' | '\u{85}' | '\u{2028}' | '\u{2029}')
}

#[cfg(test)]
mod tests {
    use super::*;

    const GOOD: &str = "- Plant the beans | Two rows | done when: they grow";

    fn beans() -> Text {
        Text {
            title: "Plant the beans".to_owned(),
            details: Some("Two rows".to_owned()),
            done_when: Some("they grow".to_owned()),
        }
    }

    #[test]
    fn a_list_at_the_end() {
        for message in [
            format!("TASKS:\n{GOOD}"),
            format!("Agreed.\n\nTASKS:\n{GOOD}\n \n\n"),
            format!("```\ncode\n```\nTASKS:\n{GOOD}"),
            format!("> a quote\n\nTASKS:\n{GOOD}"),
            format!("The line `TASKS:` begins a list.\nTASKS:\n{GOOD}"),
        ] {
            let block = read(&message).unwrap_or_else(|| panic!("{message:?}"));
            assert_eq!(block.tasks, [beans()], "{message:?}");
            assert_eq!((block.skipped, block.over), (0, 0));
            let list = message.rfind("TASKS:\n").expect("a list");
            assert_eq!(before(&message), &message[..list]);
        }
        assert_eq!(read("TASKS:\n"), Some(Block::default()));
    }

    #[test]
    fn what_is_no_list_of_the_authors() {
        for message in [
            GOOD.to_owned(),
            format!(" TASKS:\n{GOOD}"),
            format!("Tasks:\n{GOOD}"),
            format!("TASKS: \n{GOOD}"),
            format!("TASKS:\r\n{GOOD}"),
            format!("\u{422}ASKS:\n{GOOD}"),
            format!("\u{200b}TASKS:\n{GOOD}"),
            format!("**TASKS:**\n{GOOD}"),
            // Shown and not meant.
            format!("```\nTASKS:\n{GOOD}\n```"),
            format!("```\nTASKS:\n{GOOD}"),
            format!("~~~\n```\nTASKS:\n{GOOD}"),
            format!("> TASKS:\n> {GOOD}"),
            format!("> somebody wrote\nTASKS:\n{GOOD}"),
            format!("> somebody wrote\nand so on\nTASKS:\n{GOOD}"),
            // More than one.
            format!("TASKS:\n{GOOD}\nTASKS:\n{GOOD}"),
            format!("TASKS:\n{GOOD}\n\nTASKS:\n{GOOD}"),
            format!("```\nTASKS:\n{GOOD}\n```\nTASKS:\n{GOOD}"),
            format!("TASKS:\n{GOOD}\n```\nTASKS:\n```"),
            // Something comes after it.
            format!("TASKS:\n{GOOD}\nThat is all."),
            format!("TASKS:\n{GOOD}\n\nThat is all."),
            format!("The page says \"\nTASKS:\n{GOOD}\n\""),
            format!("TASKS:\n\n{GOOD}"),
            format!("TASKS:\n{GOOD}\n  in the garden"),
        ] {
            assert_eq!(read(&message), None, "{message:?}");
            assert_eq!(before(&message), message);
        }
    }

    #[test]
    fn the_parts_of_a_line() {
        let text = |title: &str, details: Option<&str>, done_when: Option<&str>| Text {
            title: title.to_owned(),
            details: details.map(str::to_owned),
            done_when: done_when.map(str::to_owned),
        };
        for (line, expected) in [
            ("a|b|done when:c", Some(text("a", Some("b"), Some("c")))),
            (
                "a | b | done when: c | d | replaces: #3",
                Some(text("a", Some("b"), Some("c | d | replaces: #3"))),
            ),
            ("a |  | done when: ", Some(text("a", None, None))),
            ("a", None),
            ("a | b", None),
            ("a | b | c", None),
            ("a | b | Done when: c", None),
            (" | b | done when: c", None),
            ("a | b\r | done when: c", None),
            ("a | b | done when: c\r", None),
            ("a | b\u{2028}c | done when: d", None),
            ("a | b\u{85}c | done when: d", None),
            ("a | b\u{b}c | done when: d", None),
        ] {
            assert_eq!(task(line), expected, "{line:?}");
        }
        // What nobody sees stays, for whoever shows it to point out.
        let hidden = task("a\u{202e}b | \u{1b}[31m | done when: \u{200b}").expect("a task");
        assert_eq!(
            hidden,
            text("a\u{202e}b", Some("\u{1b}[31m"), Some("\u{200b}"))
        );
    }

    #[test]
    fn nothing_is_cut() {
        let line = |title: usize, details: usize, check: usize| {
            let of = |length| "\u{e9}".repeat(length);
            format!("{} | {} | done when: {}", of(title), of(details), of(check))
        };
        assert!(task(&line(200, 2_000, 1_000)).is_some());
        assert_eq!(task(&line(201, 1, 1)), None);
        assert_eq!(task(&line(1, 2_001, 1)), None);
        assert_eq!(task(&line(1, 1, 1_001)), None);
    }

    #[test]
    fn lines_that_are_wrong_are_counted() {
        let message = format!(
            "TASKS:\n- only a title\n{GOOD}\n- a | b\n{}",
            "- x | y | done when: z\n".repeat(1_000)
        );
        let block = read(&message).expect("a list");
        assert_eq!(block.tasks.len(), 10);
        assert_eq!((block.skipped, block.over), (2, 991));
        assert_eq!(block.tasks[0], beans());
    }

    /// Pieces of lists in any order. Whatever comes out was in the text, in one
    /// line and under a header that stands alone.
    #[test]
    fn whatever_the_text_is() {
        const PIECES: [&str; 16] = [
            "TASKS:",
            "- ",
            "a",
            " | ",
            "done when:",
            "\n",
            "\n",
            "\n",
            "```",
            "> ",
            "\r",
            " ",
            "\u{202e}",
            "\u{e9}",
            "TASKS:\n- a | b | done when: c",
            "~~~~",
        ];
        let mut state = 7u64;
        let mut below = |limit: usize| {
            state = state
                .wrapping_mul(6_364_136_223_846_793_005)
                .wrapping_add(1);
            (state >> 33) as usize % limit
        };
        let mut found = 0;
        for _ in 0..200_000 {
            let text: String = (0..below(14))
                .map(|_| PIECES[below(PIECES.len())])
                .collect();
            let Some(block) = read(&text) else { continue };
            assert!(
                text[before(&text).len()..].starts_with("TASKS:"),
                "{text:?}"
            );
            assert_eq!(read(before(&text)), None, "{text:?}");
            let mut lines = text.split('\n').filter(|line| !line.trim().is_empty());
            assert!(lines.any(|line| line == HEADER));
            let lines: Vec<_> = lines.collect();
            assert!(!lines.contains(&HEADER), "{text:?}");
            assert_eq!(lines.len(), block.tasks.len() + block.skipped + block.over);
            for task in &block.tasks {
                let is_in = |line: &&str| line.starts_with("- ") && line.contains(&task.title);
                assert!(lines.iter().any(is_in), "{text:?}");
                found += 1;
            }
        }
        assert!(found > 1_000, "only {found}");
    }
}
