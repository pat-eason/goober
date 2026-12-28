//! What is different since the user last read a document.
//!
//! This compares two texts, line by line, and only to show something. Who wrote a
//! line is what is stored with it, on both sides. Nothing that is found here is
//! stored, and nothing is decided by it.

use std::borrow::Cow;
use std::ops::Range;

use goober_protocol::plan_documents::{
    PlanDocument, PlanDocumentChange, PlanDocumentChanges, PlanDocumentPart, PlanDocumentPassage,
};
use goober_protocol::workspace::{ById, StoredText, Versioned};

use super::lines::{in_both, lines, says};
use super::rows::{
    Stored, check_may_read, find, no_version, parse, passages, stored, title_for_others,
};
use super::who::{Caller, Who};
use super::words::{for_others, written_out};
use super::{DocumentError, PlanDocuments, fault};
use crate::services::workspace::{Rows, versioned};

/// Lines of the older text, and what is there instead. One of the two can be
/// empty, and then it says where that is.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Differs {
    was: Range<usize>,
    is: Range<usize>,
}

/// Where two texts differ, from the beginning to the end. Everything in between is
/// the same in both.
///
/// Lines that both have exactly once hold the two together, and between those it
/// begins again. What is left when there are none is taken for different, so this
/// can say too much and never too little.
fn compare(before: &[&str], after: &[&str]) -> Vec<Differs> {
    let mut found = Vec::new();
    // The next part is the last of these.
    let mut open = vec![(0..before.len(), 0..after.len())];
    while let Some((mut was, mut is)) = open.pop() {
        while !was.is_empty() && !is.is_empty() && before[was.start] == after[is.start] {
            was.start += 1;
            is.start += 1;
        }
        while !was.is_empty() && !is.is_empty() && before[was.end - 1] == after[is.end - 1] {
            was.end -= 1;
            is.end -= 1;
        }
        if was.is_empty() && is.is_empty() {
            continue;
        }
        let both = in_both(&before[was.clone()], &after[is.clone()]);
        if both.is_empty() {
            found.push(Differs { was, is });
            continue;
        }
        let mut parts = Vec::with_capacity(both.len() + 1);
        let mut from = (was.start, is.start);
        for (a, b) in both {
            let at = (was.start + a, is.start + b);
            parts.push((from.0..at.0, from.1..at.1));
            from = (at.0 + 1, at.1 + 1);
        }
        parts.push((from.0..was.end, from.1..is.end));
        open.extend(parts.into_iter().rev());
    }
    found
}

/// One of the two texts.
struct Side<'a> {
    /// What each line says.
    says: Vec<&'a str>,
    /// Each line as it is shown.
    shown: Vec<&'a str>,
    passages: Vec<PlanDocumentPassage>,
}

impl<'a> Side<'a> {
    fn new(
        text: &'a str,
        shown: &'a str,
        passages: Vec<PlanDocumentPassage>,
    ) -> Result<Self, DocumentError> {
        let side = Self {
            says: lines(text).map(says).collect(),
            shown: lines(shown).collect(),
            passages,
        };
        match side.says.len() == side.shown.len() {
            true => Ok(side),
            false => Err(fault("a text is shown with other lines than it has")),
        }
    }

    /// These lines, one part for each passage that some of them are in.
    fn parts(&self, of: &Range<usize>) -> Vec<PlanDocumentPart> {
        let parts = self.passages.iter().filter_map(|passage| {
            let begins = passage.from_line as usize - 1;
            let from = begins.max(of.start);
            let to = (begins + passage.lines as usize).min(of.end);
            (from < to).then(|| PlanDocumentPart {
                passage: PlanDocumentPassage {
                    from_line: number(from + 1),
                    lines: number(to - from),
                    ..passage.clone()
                },
                text: self.shown[from..to].concat(),
            })
        });
        parts.collect()
    }
}

/// A text as the user reads it, or everybody else.
fn shows(text: &str, for_app: bool) -> Cow<'_, str> {
    match for_app {
        true => written_out(text),
        false => for_others(text),
    }
}

/// There are never as many lines as fit into it.
fn number(it: usize) -> u32 {
    u32::try_from(it).unwrap_or(u32::MAX)
}

/// What is different in the newest version from the version `since`. Without that one
/// all of it is new.
pub(super) fn changes_since(
    db: &impl Rows,
    mut document: PlanDocument,
    newest: &Stored,
    since: Option<u32>,
    for_app: bool,
) -> Result<PlanDocumentChanges, DocumentError> {
    let id = parse(&document.id)?;
    let before = since.map(|it| stored(db, &id, it)?.ok_or_else(no_version));
    let before = before.transpose()?;
    let is = shows(&newest.text, for_app);
    let is = Side::new(&newest.text, &is, passages(db, &id, document.version)?)?;
    let text = before.as_ref().map_or("", |it| &it.text);
    let was = shows(text, for_app);
    let of_it = since.map_or(Ok(Vec::new()), |it| passages(db, &id, it))?;
    let was = Side::new(text, &was, of_it)?;
    let differs = compare(&was.says, &is.says);
    let count = |of: fn(&Differs) -> usize| number(differs.iter().map(of).sum());
    let title_before = before.as_ref().map(|it| &it.title_text);
    let mut title_before = title_before
        .filter(|it| **it != newest.title_text)
        .map(|it| StoredText::Text(it.clone()));
    if !for_app {
        title_for_others(&mut document.title);
        title_before.iter_mut().for_each(title_for_others);
    }
    Ok(PlanDocumentChanges {
        since,
        title_before,
        lines_gone: count(|it| it.was.len()),
        lines_new: count(|it| it.is.len()),
        changes: differs
            .iter()
            .map(|it| PlanDocumentChange {
                after_line: number(it.is.start),
                gone: was.parts(&it.was),
                new: is.parts(&it.is),
            })
            .collect(),
        document,
    })
}

impl PlanDocuments {
    /// What is different in the newest version from the one that the user has read.
    pub async fn changes(
        &self,
        params: ById,
    ) -> Result<Versioned<PlanDocumentChanges>, DocumentError> {
        self.changes_as(None, params).await
    }

    /// The same for somebody else than the user. What looks like a key is left
    /// out.
    pub async fn changes_for(
        &self,
        who: Caller,
        params: ById,
    ) -> Result<Versioned<PlanDocumentChanges>, DocumentError> {
        self.changes_as(Some(who.into()), params).await
    }

    async fn changes_as(
        &self,
        who: Option<Who>,
        params: ById,
    ) -> Result<Versioned<PlanDocumentChanges>, DocumentError> {
        let id = parse(&params.id)?;
        self.read(move |r| {
            let document = find(r, &id)?;
            check_may_read(r, who.as_ref(), &document)?;
            let newest = stored(r, &id, document.version)?.ok_or_else(no_version)?;
            let since = document.read;
            let for_app = who.is_none();
            let changes = changes_since(r, document, &newest, since, for_app)?;
            versioned(r, changes)
        })
        .await
    }
}

#[cfg(test)]
mod tests {
    use super::super::testing::{Chance, seed};
    use super::*;

    fn differs(before: &str, after: &str) -> Vec<(Range<usize>, Range<usize>)> {
        let [before, after] = [before, after].map(|it| lines(it).map(says).collect::<Vec<_>>());
        let found = compare(&before, &after).into_iter();
        found.map(|it| (it.was, it.is)).collect()
    }

    #[test]
    fn only_what_is_different_is() {
        type Pair = (Range<usize>, Range<usize>);
        let cases: [(&str, &str, &[Pair]); 13] = [
            ("", "", &[]),
            ("a\nb\n", "a\nb\n", &[]),
            // A line break at the end is nothing to look at.
            ("a\nb", "a\nb\n", &[]),
            ("", "a\nb\n", &[(0..0, 0..2)]),
            ("a\nb\n", "", &[(0..2, 0..0)]),
            ("a\nb\nc\n", "a\nx\nc\n", &[(1..2, 1..2)]),
            ("a\nc\n", "a\nb\nc\n", &[(1..1, 1..2)]),
            ("a\nb\nc\n", "a\nc\n", &[(1..2, 1..1)]),
            // Two places, with a blank line that is there more often.
            (
                "one\n\ntwo\n\nthree\n",
                "ONE\n\ntwo\n\nTHREE\n",
                &[(0..1, 0..1), (4..5, 4..5)],
            ),
            // A copy of what is there already.
            ("a\nb\n", "a\nb\na\nb\n", &[(2..2, 2..4)]),
            // Only the line that moved.
            (
                "a\nb\nc\nd\n",
                "b\nc\nd\na\n",
                &[(0..1, 0..0), (4..4, 3..4)],
            ),
            ("x\nx\ny\n", "y\nx\nx\n", &[(0..2, 0..0), (3..3, 1..3)]),
            // Nothing in it is there once.
            ("x\nx\ny\ny\n", "y\ny\nx\nx\n", &[(0..4, 0..4)]),
        ];
        for (before, after, expected) in cases {
            assert_eq!(differs(before, after), expected, "{before:?} {after:?}");
        }
    }

    /// Whatever the texts are, the older one becomes the newer one with it, and
    /// two places that differ have something between them.
    #[test]
    fn what_is_left_out_is_the_same() {
        let mut chance = Chance(seed("what_is_left_out_is_the_same"));
        for _ in 0..3_000 {
            let mut text = |lines: usize| -> Vec<&str> {
                let all = ["", "a", "b", "c", "d", "e", "f", "g", "h"];
                let many = chance.below(lines);
                (0..many).map(|_| chance.of(&all)).collect()
            };
            let before = text(14);
            let mut after = match text(2).is_empty() {
                true => before.clone(),
                false => text(14),
            };
            for line in text(4) {
                let at = chance.below(after.len() + 1);
                match chance.one_in(2) || at == after.len() {
                    true => after.insert(at, line),
                    false => drop(after.remove(at)),
                }
            }
            let mut made: Vec<&str> = Vec::new();
            let mut at = 0;
            let mut last = None;
            for Differs { was, is } in compare(&before, &after) {
                assert!(!was.is_empty() || !is.is_empty());
                assert!(
                    last.is_none_or(|last| last < was.start),
                    "{before:?} {after:?}"
                );
                made.extend(&before[at..was.start]);
                assert_eq!(made.len(), is.start, "{before:?} {after:?}");
                made.extend(&after[is]);
                at = was.end;
                last = Some(was.end);
            }
            made.extend(&before[at..]);
            assert_eq!(made, after, "{before:?}");
        }
    }

    /// Each line is there twice, on both sides of the one before it, so that it
    /// begins again as often as it can.
    #[test]
    fn it_ends_soon_for_any_text() {
        let nested = |end: &str| -> Vec<String> {
            let numbers = (1..2_000).flat_map(|it| [it + 1, it]);
            let lines = numbers.map(|it| format!("{it}"));
            lines.chain([end.to_owned()]).collect()
        };
        let (before, after) = (nested("a"), nested("b"));
        let [before, mut after] =
            [&before, &after].map(|it| it.iter().map(String::as_str).collect::<Vec<_>>());
        after.insert(0, "new");
        after.insert(2_000, "in between");
        let found = compare(&before, &after);
        assert_eq!(found.len(), 3, "{found:?}");
    }
}
