//! Text that somebody else wrote, for showing.

use goober_text::visible;

/// Says that there was more.
const CUT: char = '\u{2026}';

/// At most this many characters of a text, on one line and with everything
/// written out that hides in it.
pub(crate) fn short(text: &str, most: usize) -> String {
    // Writing something out makes it longer. So nobody has to go through more of
    // a very long text than can be shown.
    let (begin, more) = cut(text, most);
    let shown = visible(begin, "");
    let (begin, more_shown) = cut(&shown, most);
    if !more && !more_shown {
        return shown.into_owned();
    }
    let (begin, _) = cut(begin, most.saturating_sub(1));
    format!("{begin}{CUT}")
}

/// The first characters of a text, and whether there are more.
fn cut(text: &str, most: usize) -> (&str, bool) {
    match text.char_indices().nth(most) {
        Some((end, _)) => (&text[..end], true),
        None => (text, false),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn short_and_visible() {
        assert_eq!(short("build (macos)", 20), "build (macos)");
        assert_eq!(short("", 20), "");
        assert_eq!(short("a\nb\u{202E}c", 20), "a<U+000A>b<U+202E>c");
        assert_eq!(short("abcde", 5), "abcde");
        assert_eq!(short("abcdef", 5), "abcd\u{2026}");
        assert_eq!(short("\u{4e00}\u{4e01}\u{4e02}", 2), "\u{4e00}\u{2026}");
        for text in ["\u{200B}".repeat(10_000), "<b>x".repeat(10_000)] {
            let shown = short(&text, 200);
            assert_eq!(shown.chars().count(), 200);
            assert!(shown.ends_with(CUT) && !goober_text::has_hidden(&shown));
        }
        // Longer only because something is written out.
        let shown = short(&"\u{200B}".repeat(3), 10);
        assert_eq!(shown, "<U+200B><\u{2026}");
    }
}
