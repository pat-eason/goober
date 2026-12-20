//! Spaces where the tokenizer needs them and the text has none.

/// What stands for a match's beginning and end while [`lens`](crate::lens)
/// looks for them. Two of the code points that Unicode keeps out of texts.
pub(crate) const OPEN: char = '\u{FDD0}';
pub(crate) const CLOSE: char = '\u{FDD1}';

/// A text with spaces put in, which remembers where.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Spread {
    pub text: String,
    /// Where they are, in bytes of `text`.
    added: Vec<usize>,
}

impl Spread {
    /// Space between the letters of scripts that have no spaces between words.
    pub(crate) fn letters(text: &str) -> Self {
        Self::at(text, |before, after, _| {
            is_unspaced(before) || is_unspaced(after)
        })
    }

    /// The same, and space between the words of a name like `PaymentStep` or
    /// `HTTPServer`.
    pub(crate) fn words(text: &str) -> Self {
        Self::at(text, |before, after, next| {
            is_unspaced(before)
                || is_unspaced(after)
                || (after.is_uppercase()
                    && (before.is_lowercase()
                        || before.is_numeric()
                        || before.is_uppercase() && next.is_some_and(char::is_lowercase)))
        })
    }

    /// `gap` says whether to put a space between two characters, and gets the
    /// one after them as well.
    fn at(text: &str, gap: impl Fn(char, char, Option<char>) -> bool) -> Self {
        let mut spread = String::with_capacity(text.len());
        let mut added = Vec::new();
        let mut before = None;
        let mut rest = text.chars().peekable();
        while let Some(this) = rest.next() {
            let next = rest.peek().copied();
            if before.is_some_and(|before| gap(before, this, next)) {
                added.push(spread.len());
                spread.push(' ');
            }
            spread.push(harmless(this));
            before = Some(this);
        }
        Self {
            text: spread,
            added,
        }
    }

    /// Where a place in `text` is in the original.
    pub(crate) fn original(&self, place: usize) -> usize {
        place - self.added.partition_point(|added| *added < place)
    }
}

/// A character that can go through SQLite's functions for text, some of which
/// stop at a zero byte. As long as before, and no letter either way.
fn harmless(this: char) -> char {
    match this {
        '\0' => ' ',
        '\u{FDD0}'..='\u{FDEF}' => '\u{FFFD}',
        _ => this,
    }
}

/// Letters of scripts that are written without spaces between words. Korean has
/// them.
fn is_unspaced(this: char) -> bool {
    matches!(this,
        // Thai, Lao, Burmese, Khmer.
        '\u{E00}'..='\u{EFF}' | '\u{1000}'..='\u{109F}' | '\u{1780}'..='\u{17FF}'
        // Kana, also half width, and Bopomofo.
        | '\u{3040}'..='\u{312F}' | '\u{31A0}'..='\u{31BF}' | '\u{31F0}'..='\u{31FF}'
        | '\u{FF66}'..='\u{FF9D}'
        // Chinese characters.
        | '\u{3005}'..='\u{3007}' | '\u{3400}'..='\u{4DBF}' | '\u{4E00}'..='\u{9FFF}'
        | '\u{F900}'..='\u{FAFF}' | '\u{20000}'..='\u{3FFFF}')
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn spaces_go_where_words_end() {
        for (text, letters, words) in [
            ("plain text", "plain text", "plain text"),
            ("PaymentStep.tsx", "PaymentStep.tsx", "Payment Step.tsx"),
            ("HTTPServer", "HTTPServer", "HTTP Server"),
            ("utf8Parser", "utf8Parser", "utf8 Parser"),
            ("README", "README", "README"),
            ("检查付款step", "检 查 付 款 step", "检 查 付 款 step"),
            ("한국어 글", "한국어 글", "한국어 글"),
            ("", "", ""),
        ] {
            assert_eq!(Spread::letters(text).text, letters);
            assert_eq!(Spread::words(text).text, words);
        }
    }

    #[test]
    fn every_place_is_found_again() {
        for text in [
            "付款Step.tsx",
            "aB付cD\0eF\u{FDD0}Gh",
            "e\u{301}É付\u{FE0F}款",
        ] {
            let spread = Spread::words(text);
            assert!(spread.added.len() > 1);
            assert!(!spread.text.contains(['\0', OPEN, CLOSE]));
            let mut chars = text.char_indices();
            for (place, this) in spread.text.char_indices() {
                if spread.added.contains(&place) {
                    continue;
                }
                let (original, was) = chars.next().expect("as many characters");
                assert_eq!(spread.original(place), original);
                // And the end of it.
                assert_eq!(
                    spread.original(place + this.len_utf8()),
                    original + was.len_utf8()
                );
            }
            assert_eq!(chars.next(), None);
        }
    }
}
