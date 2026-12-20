//! What to show of a text, and which letters of it to mark.

use goober_protocol::search::{Mark, MarkedText};

/// A part of a text, in bytes.
pub(crate) type Range = std::ops::Range<usize>;

/// How many characters of a long text are shown.
const SHOWN: usize = 160;
/// How many of them come before the first match.
const LEAD: usize = 40;
/// How many characters may be given up to begin or end between two words.
const SLACK: usize = 20;

/// In order, and one where two meet.
pub(crate) fn tidy(ranges: &mut Vec<Range>) {
    ranges.retain(|range| !range.is_empty());
    ranges.sort_by_key(|range| (range.start, range.end));
    ranges.dedup_by(|next, range| {
        let meets = next.start <= range.end;
        if meets {
            range.end = range.end.max(next.end);
        }
        meets
    });
}

/// The whole text on one line.
pub(crate) fn whole(text: &str, ranges: &[Range]) -> MarkedText {
    cut(text, 0..text.len(), ranges)
}

/// About as much as fits on two lines, from a little before the first match, or
/// from further back if there is not that much after it.
pub(crate) fn excerpt(text: &str, ranges: &[Range]) -> MarkedText {
    let first = ranges.first().map_or(0, |range| range.start);
    let mut start = back(text, first, LEAD).min(back(text, text.len(), SHOWN - 1));
    if start > 0 {
        start = word_start(text, start, first);
    }
    let start = start + (text[start..].len() - text[start..].trim_start().len());
    let mut end = ahead(text, start, SHOWN);
    if end < text.len() {
        end = word_end(text, end, start);
    }
    cut(text, start..end, ranges)
}

/// One part of a text, with the marks in it. Line breaks become spaces, each a
/// single character before and after.
fn cut(text: &str, part: Range, ranges: &[Range]) -> MarkedText {
    const MORE: &str = "\u{2026}";
    let mut shown = MarkedText::default();
    let mut length = 0u32;
    if part.start > 0 {
        shown.text.push_str(MORE);
        length += 1;
    }
    let mut ranges = ranges.iter().filter(|it| it.end > part.start).peekable();
    let mut begun = None;
    let mut place = part.start;
    for this in text[part.clone()].chars() {
        if begun.is_none() && ranges.peek().is_some_and(|it| it.start <= place) {
            begun = Some(length);
        }
        shown.text.push(if is_break(this) { ' ' } else { this });
        // At most two, so the sum is far from too large for any text in here.
        length += this.len_utf16() as u32;
        place += this.len_utf8();
        if let Some(start) = begun
            && ranges.next_if(|it| it.end <= place).is_some()
        {
            shown.marks.push(Mark { start, end: length });
            begun = None;
        }
    }
    if let Some(start) = begun {
        shown.marks.push(Mark { start, end: length });
    }
    if part.end < text.len() {
        shown.text.push_str(MORE);
    }
    shown
}

fn is_break(this: char) -> bool {
    matches!(
        this,
        '\n' | '\r' | '\u{B}' | '\u{C}' | '\u{85}' | '\u{2028}' | '\u{2029}'
    )
}

/// The place `count` characters before this one.
fn back(text: &str, place: usize, count: usize) -> usize {
    let mut before = text[..place].char_indices().rev();
    before.nth(count).map_or(0, |(at, _)| at)
}

fn ahead(text: &str, place: usize, count: usize) -> usize {
    let mut after = text[place..].char_indices();
    after.nth(count).map_or(text.len(), |(at, _)| place + at)
}

/// The beginning of a word soon after `place`, or else a place where no
/// character is torn apart. Not after `most`.
fn word_start(text: &str, place: usize, most: usize) -> usize {
    let near = ahead(text, place, SLACK).min(most);
    let space = text[place..near].find(char::is_whitespace);
    space.map_or_else(|| whole_from(text, place, most), |at| place + at)
}

fn word_end(text: &str, place: usize, least: usize) -> usize {
    let near = back(text, place, SLACK).max(least);
    let space = text[near..place].rfind(char::is_whitespace);
    space.map_or_else(|| whole_to(text, place), |at| near + at)
}

/// The next place from here on that is not inside of an emoji or before the
/// accent of a letter.
fn whole_from(text: &str, place: usize, most: usize) -> usize {
    let mut place = place;
    while place < most && !is_seam(text, place) {
        place = ahead(text, place, 1);
    }
    place
}

fn whole_to(text: &str, place: usize) -> usize {
    let mut place = place;
    // An emoji is never longer than this, and somebody's text can have any
    // number of accents on one letter.
    for _ in 0..SLACK {
        if is_seam(text, place) {
            break;
        }
        place = ahead(text, place, 1);
    }
    place
}

fn is_seam(text: &str, place: usize) -> bool {
    let after = text[place..].chars().next();
    // What nobody sees belongs to what is before it, above all the joiners, the
    // selectors and the letters of a flag's name. So do accents, skin tones and
    // the frames around a character.
    let sticks = |it: char| {
        goober_text::is_hidden(it)
            || matches!(it, '\u{300}'..='\u{36F}' | '\u{20D0}'..='\u{20FF}' | '\u{3099}'
                | '\u{309A}' | '\u{1F3FB}'..='\u{1F3FF}')
    };
    let joins = |it: char| {
        let mut joiners = goober_text::JOINERS.iter();
        joiners.any(|(first, last)| (*first..=*last).contains(&it))
    };
    // Two of these make a flag.
    let half_flags = text[..place].chars().rev();
    let half_flags = half_flags.take_while(|it| matches!(it, '\u{1F1E6}'..='\u{1F1FF}'));
    !text[..place].ends_with(joins)
        && !after.is_some_and(sticks)
        && half_flags.count().is_multiple_of(2)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The marked parts as JavaScript would cut them out.
    fn marked(shown: &MarkedText) -> Vec<String> {
        let units: Vec<u16> = shown.text.encode_utf16().collect();
        let cut = |mark: &Mark| {
            let part = &units[mark.start as usize..mark.end as usize];
            String::from_utf16(part).expect("no half characters")
        };
        shown.marks.iter().map(cut).collect()
    }

    fn places(text: &str, words: &[&str]) -> Vec<Range> {
        let mut found: Vec<_> = words
            .iter()
            .flat_map(|word| text.match_indices(word))
            .map(|(at, word)| at..at + word.len())
            .collect();
        tidy(&mut found);
        found
    }

    #[test]
    fn ranges_that_meet_become_one() {
        let mut ranges = vec![8..9, 0..2, 2..3, 1..2, 5..5, 8..12];
        tidy(&mut ranges);
        assert_eq!(ranges, [0..3, 8..12]);
    }

    #[test]
    fn marks_are_counted_as_javascript_counts() {
        let text = "\u{1F600}\u{1F468}\u{200D}\u{1F469} caf\u{e9}\ncafe\u{301} 付款";
        let found = places(text, &["caf\u{e9}", "cafe\u{301}", "付款"]);
        let shown = whole(text, &found);
        assert_eq!(shown.text, text.replace('\n', " "));
        assert_eq!(marked(&shown), ["caf\u{e9}", "cafe\u{301}", "付款"]);
        // Two for each of the emoji, and one for the joiner and the space.
        assert_eq!(shown.marks[0], Mark { start: 8, end: 12 });
    }

    #[test]
    fn an_excerpt_begins_a_little_before_the_match() {
        let text = format!(
            "{} needle {}",
            "first words ".repeat(30),
            "then more ".repeat(60)
        );
        let shown = excerpt(&text, &places(&text, &["needle"]));
        assert!(shown.text.starts_with("\u{2026}"), "{}", shown.text);
        assert!(shown.text.ends_with("\u{2026}"), "{}", shown.text);
        assert!(!shown.text.contains("\u{2026} "), "{}", shown.text);
        assert!(shown.text.chars().count() <= SHOWN + 2);
        assert_eq!(marked(&shown), ["needle"]);
        let text = format!("{} needle", "first words ".repeat(30));
        let shown = excerpt(&text, &places(&text, &["needle"]));
        assert!(shown.text.chars().count() > SHOWN - SLACK, "{}", shown.text);
        let short = "just a needle";
        assert_eq!(excerpt(short, &places(short, &["needle"])).text, short);
        assert_eq!(excerpt(short, &[]).text, short);
        assert_eq!(excerpt("", &[]), MarkedText::default());
    }

    /// Without any space to cut at.
    #[test]
    fn an_excerpt_tears_no_character_apart() {
        let family = "\u{1F468}\u{200D}\u{1F469}\u{200D}\u{1F467}";
        for (unit, size) in [
            (family, 5),
            ("e\u{301}", 2),
            ("\u{1F1E9}\u{1F1EA}", 2),
            ("\u{1F44D}\u{1F3FD}", 2),
            ("付", 1),
        ] {
            for before in 35..50 {
                let text = format!("{}needle{}", unit.repeat(before), unit.repeat(200));
                let shown = excerpt(&text, &places(&text, &["needle"]));
                assert_eq!(marked(&shown), ["needle"]);
                let bare = shown.text.replace("needle", "").replace('\u{2026}', "");
                assert_eq!(bare.replace(unit, ""), "", "{before} of {unit}");
                assert!(bare.chars().count() > 100 + size);
            }
        }
    }

    #[test]
    fn a_match_longer_than_the_excerpt_is_marked_as_far_as_it_is_shown() {
        let text = "x".repeat(1_000);
        let range = 0..text.len();
        let shown = excerpt(&text, std::slice::from_ref(&range));
        assert_eq!(
            shown.marks,
            [Mark {
                start: 0,
                end: SHOWN as u32
            }]
        );
        let text = format!("{} {text}", "y ".repeat(100));
        let shown = excerpt(&text, &places(&text, &[&"x".repeat(1_000)]));
        assert_eq!(shown.marks.len(), 1);
    }
}
