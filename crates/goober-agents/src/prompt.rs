//! Instructions for a run, as one argument.
//!
//! They are the last argument of the program and nothing that a shell or the
//! tool reads as a command. In a prompt a coding tool can take `!` for a command
//! to run, `/` for one of its own and `@` for a file to read, when they come
//! first. So a fixed line comes first, always.
//!
//! Characters that nobody sees are written out, so what the user approved is
//! what the tool gets. Nothing is ever left out silently.

use std::error;
use std::fmt;

/// The largest argument, in bytes, with everything that was added.
pub const BYTES: usize = 64 * 1024;

/// What every argument begins with.
pub const FIRST_LINE: &str = "The user sent the text below from Goober.";

/// Instructions that were checked. Prints without them.
#[derive(Clone, PartialEq, Eq)]
pub struct Argument(String);

impl Argument {
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl fmt::Debug for Argument {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "Argument({} bytes)", self.0.len())
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Refused {
    Empty,
    TooLong,
}

impl fmt::Display for Refused {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::Empty => "there is nothing to send",
            Self::TooLong => "at most 64 KiB, with hidden characters written out",
        })
    }
}

impl error::Error for Refused {}

/// Make the argument. This is the only way to get one, and it is also what the
/// user has to be shown before.
pub fn argument(text: &str) -> Result<Argument, Refused> {
    if text.trim().is_empty() {
        return Err(Refused::Empty);
    }
    // Written out, a character takes up to nine bytes instead of one.
    if text.len() > BYTES {
        return Err(Refused::TooLong);
    }
    let text = text.replace("\r\n", "\n");
    let shown = goober_text::visible(&text, "\n\t");
    let argument = format!("{FIRST_LINE}\n\n{shown}");
    if argument.len() > BYTES {
        return Err(Refused::TooLong);
    }
    Ok(Argument(argument))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn nothing_is_read_as_a_command() {
        for text in [
            "!rm -rf x",
            "/clear",
            "@/etc/hosts",
            "-p",
            "--resume",
            "# note",
        ] {
            let argument = argument(text).expect("fits");
            assert_eq!(argument.as_str(), format!("{FIRST_LINE}\n\n{text}"));
        }
        assert!(FIRST_LINE.starts_with(|first: char| first.is_ascii_uppercase()));
    }

    #[test]
    fn hidden_characters_are_written_out() {
        let text =
            "a\u{1b}[2J\u{200b}b\u{202e}c\u{0}\u{e0041}\n\td\r\ne\rf \u{1F469}\u{200D}\u{1F4BB}";
        let argument = argument(text).expect("fits");
        let shown = argument
            .as_str()
            .strip_prefix(FIRST_LINE)
            .expect("is first");
        let expected = "\n\na<U+001B>[2J<U+200B>b<U+202E>c<U+0000><U+E0041>\n\td\ne<U+000D>f \u{1F469}\u{200D}\u{1F4BB}";
        assert_eq!(shown, expected);
    }

    #[test]
    fn sizes_are_checked_at_the_end() {
        let room = BYTES - FIRST_LINE.len() - 2;
        assert!(argument(&"x".repeat(room)).is_ok());
        assert_eq!(argument(&"x".repeat(room + 1)), Err(Refused::TooLong));
        assert_eq!(argument(&"\u{7}".repeat(BYTES / 4)), Err(Refused::TooLong));
        for empty in ["", " \n\t"] {
            assert_eq!(argument(empty), Err(Refused::Empty));
        }
    }

    #[test]
    fn it_prints_without_the_text() {
        let argument = argument("canary").expect("fits");
        assert!(!format!("{argument:?}").contains("canary"));
    }
}
