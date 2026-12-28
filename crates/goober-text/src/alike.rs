//! Texts that are the same to a person, or look like it.

use unicode_normalization::UnicodeNormalization;
use unicode_security::confusable_detection::skeleton;

use crate::hidden;

/// The same for two texts that differ only in capitals, spaces, characters that
/// nobody sees, or in which of the forms of a letter was used.
pub fn plain(text: &str) -> String {
    let mut seen = String::with_capacity(text.len());
    let mut copied = 0;
    for (at, it) in hidden(text) {
        seen.push_str(&text[copied..at]);
        // A line break separates words, as a space does.
        seen.extend(it.is_whitespace().then_some(' '));
        copied = at + it.len_utf8();
    }
    seen.push_str(&text[copied..]);
    let one_form: String = seen.nfkc().flat_map(char::to_lowercase).nfkc().collect();
    let words: Vec<_> = one_form.split_whitespace().collect();
    words.join(" ")
}

/// The same name with each accent as a part of its letter. The names on a drive
/// can have them apart, and a rule about a name most likely has not.
pub fn composed(name: &str) -> String {
    name.nfc().collect()
}

/// The same also for two texts with letters of different scripts that look
/// alike, such as a Cyrillic and a Latin `c`. Only for comparing: it is no text
/// that anybody should read.
pub fn looks(text: &str) -> String {
    // Without the case first, because letters can look alike in one and not in
    // the other.
    let looks: String = skeleton(&plain(text)).collect();
    plain(&looks)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_same_to_a_person() {
        let same = "fix the login";
        for text in [
            "Fix the login",
            "  FIX\tthe\n login ",
            "fix\u{a0}the login",
            "fix the lo\u{200b}gin",
            "\u{ff26}ix the login",
            "\u{fb01}x the login",
        ] {
            assert_eq!(plain(text), same, "{text:?}");
        }
        assert_eq!(plain("Cafe\u{301}"), plain("caf\u{e9}"));
        for other in ["fix the logins", "fixthelogin", "fix the log in", ""] {
            assert_ne!(plain(other), same);
        }
    }

    #[test]
    fn a_name_with_its_accents_in_place() {
        assert_eq!(composed("Cafe\u{301}/a.md"), "Caf\u{e9}/a.md");
        assert_eq!(composed("Caf\u{e9} \u{ff26}"), "Caf\u{e9} \u{ff26}");
    }

    #[test]
    fn letters_of_other_scripts() {
        for (one, other) in [
            ("clean the cache", "\u{441}lean the \u{441}ache"),
            // A capital that looks like another letter than its small one.
            ("CACHE", "\u{421}ACHE"),
            ("pay", "\u{440}\u{430}\u{443}"),
            ("scope", "sc\u{3bf}pe"),
        ] {
            assert_ne!(plain(one), plain(other));
            assert_eq!(looks(one), looks(other), "{one}");
        }
        for (one, other) in [("step 1", "step 2"), ("add a", "add b"), ("sun", "son")] {
            assert_ne!(looks(one), looks(other));
        }
    }
}
