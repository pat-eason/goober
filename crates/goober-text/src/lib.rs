//! Characters that nobody sees, or that make text read differently from what it
//! is.
//!
//! A file name, a line of code or a task can hold some of them, and what a
//! person approves is then not what a program gets. This is the one list of them
//! for all of Goober. `packages/protocol` has a copy of it for the app, made by
//! `scripts/gen-protocol.sh`, and `scripts/check-hidden-characters.sh` fails
//! when there is another list somewhere.
//!
//! Two groups in it are also used for what they are meant for, so whether one of
//! these hides depends on what is around it: [`JOINERS`] and [`SELECTORS`].
//! [`has_hidden`] and [`visible`] know the rules. A view that has to show
//! everything, such as that of a file, can go by the list alone.
//!
//! Control characters are not in the list, because `char::is_control` knows
//! them. Both functions count them as hidden.

#[cfg(feature = "alike")]
pub mod alike;
pub mod fence;

use std::borrow::Cow;
use std::fmt::Write as _;

/// What every text for a coding tool begins with. Whoever starts the tool puts it
/// there, and whoever puts together again what a run was given does too, and only
/// the first of them knows about coding tools.
pub const FIRST_LINE: &str = "The user sent the text below from Goober.";

/// The characters from the first to the second, with both.
pub type Range = (char, char);

/// Everything that shows nothing where it stands or reorders what is around it,
/// in order. Contains the two lists below.
pub const HIDDEN: &[Range] = &[
    // The soft hyphen and the grapheme joiner.
    ('\u{AD}', '\u{AD}'),
    ('\u{34F}', '\u{34F}'),
    // A mark of direction.
    ('\u{61C}', '\u{61C}'),
    // Fillers of scripts that are put together from parts.
    ('\u{115F}', '\u{1160}'),
    ('\u{17B4}', '\u{17B5}'),
    ('\u{180B}', '\u{180F}'),
    // Zero width, with the joiners, and marks of direction.
    ('\u{200B}', '\u{200F}'),
    // Line breaks that are no control characters, and reordering.
    ('\u{2028}', '\u{202E}'),
    // The word joiner, what looks like no operator at all, and isolates.
    ('\u{2060}', '\u{206F}'),
    // Blanks that count as letters.
    ('\u{2800}', '\u{2800}'),
    ('\u{3164}', '\u{3164}'),
    ('\u{FE00}', '\u{FE0F}'),
    // The byte order mark.
    ('\u{FEFF}', '\u{FEFF}'),
    ('\u{FFA0}', '\u{FFA0}'),
    ('\u{FFF0}', '\u{FFFB}'),
    // What arranges hieroglyphs, shorthand and notes.
    ('\u{13430}', '\u{1343F}'),
    ('\u{1BCA0}', '\u{1BCA3}'),
    ('\u{1D173}', '\u{1D17A}'),
    // Copies of ASCII that nothing draws, and more selectors.
    ('\u{E0000}', '\u{E0FFF}'),
];

/// They join or separate the letters of some scripts and the parts of some
/// emoji. Between other characters they only hide, and a row of them can spell
/// out a message that nobody sees.
pub const JOINERS: &[Range] = &[('\u{200C}', '\u{200D}')];

/// They choose how the character before them is drawn, one for each.
pub const SELECTORS: &[Range] = &[('\u{FE00}', '\u{FE0F}'), ('\u{E0100}', '\u{E01EF}')];

fn is_in(list: &[Range], it: char) -> bool {
    list.iter()
        .any(|(first, last)| (*first..=*last).contains(&it))
}

/// Whether a character is in [`HIDDEN`], whatever is around it.
pub fn is_hidden(it: char) -> bool {
    // Nearly every character is one of these.
    !it.is_ascii() && is_in(HIDDEN, it)
}

/// The hidden characters of a text and where they are, in bytes. Control
/// characters count, so line breaks and tabs do too.
pub fn hidden(text: &str) -> impl Iterator<Item = (usize, char)> {
    let mut before = None;
    let mut rest = text.char_indices().peekable();
    std::iter::from_fn(move || {
        loop {
            let (at, this) = rest.next()?;
            let after = rest.peek().map(|(_, it)| *it);
            let hides = hides(before, this, after);
            // One that is written out holds up nothing after it. So writing out a
            // text that was written out already changes nothing.
            before = (!hides).then_some(this);
            if hides {
                return Some((at, this));
            }
        }
    })
}

fn hides(before: Option<char>, this: char, after: Option<char>) -> bool {
    if this.is_ascii() {
        return this.is_ascii_control();
    }
    let selector = |it| is_in(SELECTORS, it);
    let seen = |it: char| !it.is_ascii() && !it.is_control() && !is_in(HIDDEN, it);
    if is_in(JOINERS, this) {
        let left = before.is_some_and(|it| seen(it) || selector(it));
        return !left || !after.is_some_and(seen);
    }
    if selector(this) {
        // Digits, `#` and `*` are there because of the emoji for keys.
        let key = |it: char| it.is_ascii_digit() || it == '#' || it == '*';
        return !before.is_some_and(|it| seen(it) || key(it));
    }
    this.is_control() || is_in(HIDDEN, this)
}

/// Whether a line of text shows less than it holds, or in another order.
pub fn has_hidden(text: &str) -> bool {
    hidden(text).next().is_some()
}

/// The text with each hidden character written out, like `<U+202E>`. Those in
/// `keep` stay as they are: `"\n\t"` for a text with several lines, and nothing
/// for a name.
pub fn visible<'a>(text: &'a str, keep: &str) -> Cow<'a, str> {
    let mut out = String::new();
    let mut copied = 0;
    for (at, it) in hidden(text).filter(|(_, it)| !keep.contains(*it)) {
        out.push_str(&text[copied..at]);
        let _ = write!(out, "<U+{:04X}>", u32::from(it));
        copied = at + it.len_utf8();
    }
    if copied == 0 {
        return Cow::Borrowed(text);
    }
    out.push_str(&text[copied..]);
    Cow::Owned(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn all(list: &[Range]) -> impl Iterator<Item = char> {
        list.iter().flat_map(|(first, last)| *first..=*last)
    }

    #[test]
    fn hidden_chars_list() {
        for (first, last) in [
            ('\u{202A}', '\u{202E}'),
            ('\u{2066}', '\u{2069}'),
            ('\u{200B}', '\u{200D}'),
            ('\u{2060}', '\u{2060}'),
            ('\u{FEFF}', '\u{FEFF}'),
            ('\u{3164}', '\u{3164}'),
            ('\u{E0000}', '\u{E007F}'),
        ] {
            assert!((first..=last).all(is_hidden), "{first:?} to {last:?}");
        }
        assert!(HIDDEN.windows(2).all(|it| it[0].1 < it[1].0), "in order");
        for list in [JOINERS, SELECTORS] {
            assert!(all(list).all(is_hidden));
        }
        for shown in "aZ9 \n\t\u{e9}\u{301}\u{a0}\u{4e00}\u{5d0}\u{1f469}".chars() {
            assert!(!is_hidden(shown), "{shown:?}");
        }
    }

    #[test]
    fn everything_in_the_list_hides_by_itself() {
        for it in all(HIDDEN) {
            for text in [format!("{it}"), format!("a{it}b"), format!(" {it} ")] {
                assert!(has_hidden(&text), "{text:?}");
            }
        }
    }

    #[test]
    fn what_is_used_as_it_is_meant() {
        for shown in [
            "",
            "Cafe\u{301} \u{a0}x",
            "\u{1F469}\u{200D}\u{1F4BB}",
            // A heart on fire: a joiner may follow a selector.
            "\u{2764}\u{FE0F}\u{200D}\u{1F525}",
            "\u{2764}\u{FE0F} 1\u{FE0F}\u{20E3}",
            // Persian, which needs the non-joiner.
            "\u{645}\u{6CC}\u{200C}\u{62E}",
            "\u{5E9}\u{5DC}\u{5D5}\u{5DD}",
        ] {
            assert!(!has_hidden(shown), "{shown:?}");
            assert_eq!(visible(shown, ""), shown);
        }
    }

    #[test]
    fn what_is_hidden_is_written_out() {
        for (text, shown) in [
            ("rtl\u{202E}fdp.exe", "rtl<U+202E>fdp.exe"),
            ("\u{E0041}tag", "<U+E0041>tag"),
            ("end\u{200B}", "end<U+200B>"),
            ("a\u{200D}b", "a<U+200D>b"),
            ("\u{1b}[31m", "<U+001B>[31m"),
            ("a\n\tb\r", "a<U+000A><U+0009>b<U+000D>"),
            // One emoji can carry a whole sentence behind it.
            (
                "\u{1F469}\u{E0162}\u{E0165}\u{E015E}",
                "\u{1F469}\u{E0162}<U+E0165><U+E015E>",
            ),
            ("\u{2764}\u{FE0F}\u{FE0F}", "\u{2764}\u{FE0F}<U+FE0F>"),
            (
                "\u{1F469}\u{200D}\u{200D}\u{200D}\u{200D}\u{1F4BB}",
                "\u{1F469}<U+200D><U+200D><U+200D><U+200D>\u{1F4BB}",
            ),
            (
                "\u{645}\u{200C}\u{200C}\u{62E}",
                "\u{645}<U+200C><U+200C>\u{62E}",
            ),
            // One that hides does not make room for the next.
            (
                "\u{645}\u{200B}\u{200C}\u{62E}",
                "\u{645}<U+200B><U+200C>\u{62E}",
            ),
            ("\u{2066}\u{FE0F}", "<U+2066><U+FE0F>"),
            ("a\u{FE0F}\u{200D}\u{628}", "a<U+FE0F><U+200D>\u{628}"),
        ] {
            assert!(has_hidden(text));
            assert_eq!(visible(text, ""), shown, "{text:?}");
            assert_eq!(visible(shown, ""), shown, "again");
        }
        assert_eq!(
            visible("a\n\tb\r\u{200B}", "\n\t"),
            "a\n\tb<U+000D><U+200B>"
        );
    }
}
