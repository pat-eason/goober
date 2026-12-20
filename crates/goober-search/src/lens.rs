//! Asking SQLite itself where the words of a text begin and end.
//!
//! The index has only words, so it cannot say which letters matched. Working it
//! out here would need a copy of the tokenizer with its tables of letters, and
//! the smallest difference would mark the wrong ones. So the few texts of an
//! answer go into a tiny index of their own, in memory, with the same tokenizer.
//! It lives as long as one search does.

use std::collections::BTreeMap;

use goober_store::StoreError;
use rusqlite::Connection;

use crate::marks::{Range, tidy};
use crate::spread::{CLOSE, OPEN, Spread};

/// How `search_fts` was made. A test compares the two.
pub(crate) const TOKENIZER: &str = "unicode61 remove_diacritics 2";

/// The most words, of all terms together, that are looked for.
const MAX_WORDS: usize = 32;

/// Some words that have to stand next to each other: what was typed between two
/// spaces.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Term {
    /// As they are in the index.
    pub words: Vec<String>,
    /// The last one may go on. It is the one that is being typed.
    pub open: bool,
}

impl Term {
    /// As part of a search expression. Words are letters and digits, so there
    /// is nothing in them that could end the quotes.
    pub(crate) fn expression(&self) -> String {
        let star = if self.open { "*" } else { "" };
        format!("\"{}\"{star}", self.words.join(" "))
    }
}

pub(crate) struct Lens {
    db: Connection,
}

impl Lens {
    pub(crate) fn new() -> Result<Self, StoreError> {
        let db = Connection::open_in_memory()?;
        db.execute_batch(&format!(
            "CREATE VIRTUAL TABLE text USING fts5 (body, tokenize = '{TOKENIZER}');
             CREATE VIRTUAL TABLE word USING fts5vocab (text, instance);"
        ))?;
        Ok(Self { db })
    }

    /// The first `most` parts of what was typed that have a word in them.
    /// `parts` are separated by spaces.
    pub(crate) fn terms(&self, parts: &[&str], most: usize) -> Result<Vec<Term>, StoreError> {
        let spread = parts.iter().map(|part| Spread::letters(part).text);
        self.fill(spread)?;
        let mut terms = BTreeMap::<i64, Vec<String>>::new();
        let mut words = self
            .db
            .prepare("SELECT doc, term FROM word ORDER BY doc, \"offset\"")?;
        let mut rows = words.query([])?;
        let mut count = 0;
        while let Some(row) = rows.next()?
            && count < MAX_WORDS
        {
            terms.entry(row.get(0)?).or_default().push(row.get(1)?);
            count += 1;
        }
        let mut terms: Vec<_> = terms
            .into_values()
            .take(most)
            .map(|words| Term { words, open: false })
            .collect();
        if let Some(last) = terms.last_mut() {
            last.open = true;
        }
        Ok(terms)
    }

    /// Which parts of each text match any of the terms, in bytes.
    pub(crate) fn matches(
        &self,
        texts: &[Spread],
        terms: &[Term],
    ) -> Result<Vec<Vec<Range>>, StoreError> {
        self.fill(texts.iter().map(|text| text.text.as_str()))?;
        let mut found = vec![Vec::new(); texts.len()];
        for term in terms {
            let mut places = self.places(&term.expression())?;
            if term.open
                && let Some(typed) = term.words.last()
            {
                self.cut_to_typed(texts, typed, &mut places)?;
            }
            for (text, ranges) in places {
                found[text].extend(ranges);
            }
        }
        for (text, ranges) in texts.iter().zip(&mut found) {
            for range in ranges.iter_mut() {
                *range = text.original(range.start)..text.original(range.end);
            }
            tidy(ranges);
        }
        Ok(found)
    }

    /// Only the letters that were typed match, not the rest of their word.
    fn cut_to_typed(
        &self,
        texts: &[Spread],
        typed: &str,
        places: &mut BTreeMap<usize, Vec<Range>>,
    ) -> Result<(), StoreError> {
        let word = Term {
            words: vec![typed.to_owned()],
            open: true,
        };
        let words = self.places(&word.expression())?;
        for (text, ranges) in places {
            let all = &texts[*text].text;
            let words = words.get(text).map_or(&[][..], Vec::as_slice);
            for range in ranges {
                // The word that the match ends with.
                if let Some(word) = words.iter().find(|word| word.end == range.end) {
                    range.end = word.start + letters(&all[word.clone()], typed.chars().count());
                }
            }
        }
        Ok(())
    }

    /// Where an expression matches, by the number of the text.
    fn places(&self, expression: &str) -> Result<BTreeMap<usize, Vec<Range>>, StoreError> {
        let mut query = self.db.prepare_cached(
            "SELECT rowid, highlight(text, 0, ?2, ?3) FROM text WHERE text MATCH ?1",
        )?;
        let marks = (expression, OPEN.to_string(), CLOSE.to_string());
        let mut rows = query.query(marks)?;
        let mut places = BTreeMap::new();
        while let Some(row) = rows.next()? {
            let number: i64 = row.get(0)?;
            let marked = row.get_ref(1)?.as_str().unwrap_or_default();
            let mut ranges = Vec::new();
            let (mut place, mut start) = (0, 0);
            for this in marked.chars() {
                match this {
                    OPEN => start = place,
                    CLOSE => ranges.push(start..place),
                    _ => place += this.len_utf8(),
                }
            }
            places.insert(usize::try_from(number).unwrap_or(0), ranges);
        }
        Ok(places)
    }

    /// Replace the texts. They are numbered from 0.
    fn fill(&self, texts: impl Iterator<Item = impl AsRef<str>>) -> Result<(), StoreError> {
        self.db.execute_batch("BEGIN; DELETE FROM text;")?;
        {
            let mut insert = self
                .db
                .prepare_cached("INSERT INTO text (rowid, body) VALUES (?1, ?2)")?;
            for (number, text) in (0i64..).zip(texts) {
                insert.execute((number, text.as_ref()))?;
            }
        }
        Ok(self.db.execute_batch("COMMIT")?)
    }
}

/// How many bytes the first `count` letters of a word take in a text, with the
/// accents that belong to them. The tokenizer makes one letter of each
/// character, except for the accents, of which it makes nothing.
fn letters(word: &str, count: usize) -> usize {
    let mut left = count;
    for (place, this) in word.char_indices() {
        if is_accent(this) {
            continue;
        }
        if left == 0 {
            return place;
        }
        left -= 1;
    }
    word.len()
}

/// The accents that the tokenizer takes for part of a word. All other signs
/// that combine with a letter end it.
pub(crate) fn is_accent(this: char) -> bool {
    const FROM_300: u64 = 0x0003_61F8_0802_9FDF;
    let place = u32::from(this).wrapping_sub(0x300);
    place < 50 && FROM_300 >> place & 1 == 1
}

#[cfg(test)]
mod tests {
    use super::*;

    fn every_char() -> impl Iterator<Item = char> {
        // Beyond these planes nothing is assigned, except for private use.
        (1..0x32000)
            .chain([0xE000, 0xF0000])
            .filter_map(char::from_u32)
    }

    /// What this file says about characters is what SQLite does with them.
    #[test]
    fn words_are_made_as_the_tokenizer_makes_them() {
        let lens = Lens::new().expect("opens");
        let all: Vec<char> = every_char().collect();
        // Between letters, so that an accent shows as well.
        let texts = all.iter().map(|this| format!("a{this}b"));
        lens.fill(texts).expect("fills");
        let mut query = lens
            .db
            .prepare("SELECT doc, term FROM word ORDER BY doc, \"offset\"")
            .expect("prepares");
        let mut words = vec![Vec::new(); all.len()];
        let rows = query
            .query_map([], |row| Ok((row.get(0)?, row.get(1)?)))
            .expect("runs");
        for row in rows {
            let (doc, word): (i64, String) = row.expect("reads");
            words[doc as usize].push(word);
        }
        drop(query);
        let mut letters = 0;
        let mut folded = Vec::new();
        for (this, words) in all.iter().zip(&words) {
            let code = u32::from(*this);
            match words.as_slice() {
                [word] if word == "ab" => assert!(is_accent(*this), "{code:x}"),
                [word] => {
                    assert_eq!(word.chars().count(), 3, "{code:x}");
                    assert!(!is_accent(*this), "{code:x}");
                    letters += 1;
                    folded.push(word.clone());
                }
                words => {
                    assert_eq!(words, ["a", "b"], "{code:x}");
                    assert!(!is_accent(*this), "{code:x}");
                }
            }
        }
        assert!(letters > 100_000, "{letters}");

        // A word that went through it once comes out the same the second time,
        // which is what a search expression relies on.
        lens.fill(folded.iter()).expect("fills");
        let count = "SELECT count(*), count(DISTINCT doc) FROM word";
        let counts: (i64, i64) = lens
            .db
            .query_row(count, [], |row| Ok((row.get(0)?, row.get(1)?)))
            .expect("counts");
        assert_eq!(counts, (letters, letters));
        let mut query = lens
            .db
            .prepare("SELECT term FROM word ORDER BY doc")
            .expect("prepares");
        let again = query.query_map([], |row| row.get::<_, String>(0));
        for (before, after) in folded.iter().zip(again.expect("runs")) {
            assert_eq!(*before, after.expect("reads"));
        }
    }

    fn marked(text: &str, typed: &str) -> Vec<String> {
        let lens = Lens::new().expect("opens");
        let parts: Vec<_> = typed.split(' ').collect();
        let terms = lens.terms(&parts, 8).expect("reads");
        let found = lens
            .matches(&[Spread::letters(text)], &terms)
            .expect("finds");
        found[0]
            .iter()
            .map(|it| text[it.clone()].to_owned())
            .collect()
    }

    #[test]
    fn only_the_letters_that_were_typed_match() {
        for (text, typed, found) in [
            ("Checkout redesign", "che", vec!["Che"]),
            ("Checkout redesign", "redesign che", vec!["Che", "redesign"]),
            // Only the last word may go on.
            ("Checkout redesign", "che redesign", vec!["redesign"]),
            (
                "check checkout CHECK",
                "check",
                vec!["check", "check", "CHECK"],
            ),
            ("a payment-step.tsx b", "payment-st", vec!["payment-st"]),
            ("payment pay", "payment pay", vec!["payment", "pay"]),
            // An accent by itself belongs to the letter before it.
            ("Cafe\u{301}s", "cafe", vec!["Cafe\u{301}"]),
            ("Cafe\u{301}s", "caf", vec!["Caf"]),
            (
                "Caf\u{e9}s \u{1F600}caf\u{e9}",
                "cafe",
                vec!["Caf\u{e9}", "caf\u{e9}"],
            ),
            ("请检查付款步骤", "付款", vec!["付款"]),
            ("请检查付款步骤", "款付", vec![]),
            ("ตรวจสอบการชำระเงิน", "การ", vec!["การ"]),
            ("결제 단계를 확인", "단계", vec!["단계"]),
            ("a\0b\u{FDD0}c ab", "ab", vec!["ab"]),
            ("", "a", vec![]),
        ] {
            assert_eq!(marked(text, typed), found, "{typed} in {text}");
        }
    }

    #[test]
    fn what_was_typed_becomes_a_few_words() {
        let lens = Lens::new().expect("opens");
        let words = |parts: &[&str]| {
            let terms = lens.terms(parts, 8).expect("reads");
            terms.iter().map(Term::expression).collect::<Vec<_>>()
        };
        assert_eq!(words(&["Foo-Bar", "baz"]), ["\"foo bar\"", "\"baz\"*"]);
        assert_eq!(words(&["--", "x", "\u{1F600}"]), ["\"x\"*"]);
        assert_eq!(
            words(&["title:a\"OR", "NEAR(b)"]),
            ["\"title a or\"", "\"near b\"*"]
        );
        assert_eq!(words(&["...", ""]), [""; 0]);
        assert_eq!(words(&[]), [""; 0]);
        assert_eq!(words(&["a"; 20]).len(), 8);
        let long = "b-".repeat(100);
        assert_eq!(words(&[&long])[0].matches('b').count(), MAX_WORDS);
    }
}
