//! What a coding tool says that it works on.
//!
//! Coding tools put that into the title of their terminal, as `ESC ] 0 ; ... BEL`.
//! It is what tells six of them apart. The program can say anything, so this is
//! text to be shown and nothing else: cleaned, cut, in no event and no log, and
//! never told to the program again. Here it is only in memory and ends with the
//! terminal. Its run keeps the last one: see `last_title` in the protocol.
//!
//! Only for coding tools. The title of a shell is mostly the folder, and whatever
//! prints a file can print a title too.

use std::path::Path;
use std::sync::Arc;
use std::time::Duration;

use goober_protocol::terminal::{TerminalLimits, TerminalTitled};
use goober_text::visible;
use tokio::time::sleep;

use super::{Live, Terminals, lock};

/// After a new title the next one is looked at only then, and it is the last of
/// all that came meanwhile.
const PAUSE: Duration = Duration::from_millis(200);

impl Terminals {
    /// Keep the title of `live` up to date for as long as its program runs. The
    /// last one stays after that.
    pub(super) async fn follow_title(self, live: Arc<Live>, folder: String) {
        let mut said = None;
        loop {
            said = tokio::select! {
                // So that the last one before the end counts.
                biased;
                next = live.terminal.next_title(said.as_deref()) => next,
                _ = live.terminal.ended() => return,
            };
            let title = said.as_deref().and_then(|said| of_use(said, &folder));
            let is_new = {
                let mut now = lock(&live.title);
                let is_new = *now != title;
                *now = title;
                is_new
            };
            if is_new {
                let id = live.id.to_string();
                self.tell(&live.id, "terminal.titled", TerminalTitled { id });
            }
            sleep(PAUSE).await;
        }
    }
}

/// One line of it to show, or None when it says nothing that isn't known.
fn of_use(said: &str, folder: &str) -> Option<String> {
    let said = without_mark(said.trim());
    // Some say where they are and not what they do.
    if said.is_empty() || Path::new(folder).ends_with(said) {
        return None;
    }
    let shown = visible(said, "");
    let end = shown.char_indices().nth(TerminalLimits::TITLE);
    Some(match end {
        None => shown.into_owned(),
        Some(_) => {
            let most = TerminalLimits::TITLE - 1;
            let cut: String = shown.chars().take(most).collect();
            format!("{}\u{2026}", cut.trim_end())
        }
    })
}

/// Many begin with a sign that turns while they work. The tab has its own.
fn without_mark(said: &str) -> &str {
    let mut chars = said.chars();
    match chars.next() {
        Some(mark) if mark == '*' || (!mark.is_ascii() && !mark.is_alphanumeric()) => {
            let rest = chars.as_str();
            // Also one with a sign behind it that says how it is drawn.
            let rest = rest.strip_prefix(['\u{fe0e}', '\u{fe0f}']).unwrap_or(rest);
            if rest.starts_with(' ') || rest.is_empty() {
                rest.trim_start()
            } else {
                said
            }
        }
        _ => said,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn shown(said: &str) -> Option<String> {
        of_use(said, "/a/fix-refunds")
    }

    /// `title_cleaned_and_cut`
    #[test]
    fn a_title_is_one_line_that_shows_all_that_is_in_it() {
        for (said, title) in [
            ("Round fees", Some("Round fees")),
            ("  Round fees \t", Some("Round fees")),
            ("\u{2733} Round fees", Some("Round fees")),
            ("\u{2810} Round fees", Some("Round fees")),
            ("\u{2733}\u{fe0f} Round fees", Some("Round fees")),
            ("\u{4f60}\u{597d}", Some("\u{4f60}\u{597d}")),
            ("\u{e9}t\u{e9} fees", Some("\u{e9}t\u{e9} fees")),
            ("* Round fees", Some("Round fees")),
            ("*.ts", Some("*.ts")),
            ("/clear", Some("/clear")),
            ("a\u{202e}b\nc\u{9b}", Some("a<U+202E>b<U+000A>c<U+009B>")),
            ("a\u{e0041}", Some("a<U+E0041>")),
            ("", None),
            ("\u{2733} ", None),
            ("fix-refunds", None),
            ("\u{2810} fix-refunds", None),
            ("/a/fix-refunds", None),
            ("refunds", Some("refunds")),
        ] {
            assert_eq!(shown(said).as_deref(), title, "{said:?}");
        }
    }

    #[test]
    fn also_where_the_folder_has_no_name() {
        assert_eq!(of_use("Round fees", "/").as_deref(), Some("Round fees"));
    }

    #[test]
    fn a_long_title_is_cut_once() {
        let most = "\u{e9}".repeat(TerminalLimits::TITLE);
        assert_eq!(shown(&most).as_deref(), Some(&*most));
        for long in [format!("{most}x"), "\u{202e}".repeat(10_000)] {
            let cut = shown(&long).expect("a title");
            assert_eq!(cut.chars().count(), TerminalLimits::TITLE);
            assert!(cut.ends_with('\u{2026}'));
        }
    }
}
