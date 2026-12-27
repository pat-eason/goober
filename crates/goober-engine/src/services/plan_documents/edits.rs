//! Changes that say exactly where they are.
//!
//! An edit replaces a passage that is in the text exactly once, or adds something
//! at the end. It touches each line that the passage is in, even partly, and a
//! line has the line break that ends it. When what is written instead would run
//! into the next line, that line is touched too. Everything else stays as it is
//! and keeps its writer.
//!
//! Whoever is not the user finds passages in the text as they get to read it. A
//! line that looks different to them than it is can't be changed like that: they
//! can't know what is in it.

use std::borrow::Cow;

use goober_protocol::plan_documents::{
    AppendToPlanDocument, PlanDocumentEdit, PlanDocumentLimits as Limits, ReplaceInPlanDocument,
};
use goober_store::StoreError;

use super::lines::{Lines, lines};
use super::words::{clean, for_others, with_line_feeds, written_out};
use super::{DocumentError, fault};

/// A passage that is there more often than this isn't counted to the end.
const COUNTED: usize = 100;

/// A text as somebody finds passages in it.
pub(super) struct Shown<'a> {
    text: Cow<'a, str>,
    /// For each line, whether it is something else than what is shown.
    fixed: Vec<bool>,
    to_others: bool,
}

impl<'a> Shown<'a> {
    pub(super) fn to_the_user(text: &'a str) -> Self {
        Self {
            text: Cow::Borrowed(text),
            fixed: vec![false; lines(text).count()],
            to_others: false,
        }
    }

    pub(super) fn to_others(text: &'a str) -> Self {
        let shown = for_others(text);
        let fixed = lines(text)
            .zip(lines(&shown))
            .map(|(is, shown)| is != shown);
        Self {
            fixed: fixed.collect(),
            text: shown,
            to_others: true,
        }
    }

    pub(super) fn text(&self) -> &str {
        &self.text
    }

    /// The lines that whoever sees this can't change, counted from 1.
    pub(super) fn fixed_lines(&self) -> Vec<u32> {
        let all = (1..).zip(&self.fixed);
        all.filter(|(_, fixed)| **fixed).map(|(at, _)| at).collect()
    }
}

/// The edits of one call. They are done together or not at all.
#[derive(Debug)]
pub(super) struct Edits {
    all: Vec<PlanDocumentEdit>,
    /// Something in them was a key.
    pub keys_left_out: bool,
}

/// What a text becomes.
pub(super) struct Applied {
    pub text: String,
    pub lines: Lines,
    /// The lines of the text before that are not as they were, counted from 0.
    pub touched: Vec<usize>,
    /// For each edit, the first and the last line of the text before that its
    /// passage is in. None for what is added at the end.
    pub places: Vec<Option<(usize, usize)>>,
}

/// Where a passage is, in bytes, and which edit it belongs to.
struct Place {
    edit: usize,
    from: usize,
    to: usize,
}

impl Edits {
    pub(super) fn by_the_user(edits: Vec<PlanDocumentEdit>) -> Result<Self, DocumentError> {
        check(&edits)?;
        let all = edits.into_iter().map(|edit| match edit {
            PlanDocumentEdit::Replace(it) => {
                replace(with_line_feeds(it.old), with_line_feeds(it.new))
            }
            PlanDocumentEdit::Append(it) => append(with_line_feeds(it.append)),
        });
        Ok(Self {
            all: all.collect(),
            keys_left_out: false,
        })
    }

    /// With what they write in the form in which it is stored. A passage is taken
    /// as they repeat it: in what they have read a hidden character is written
    /// out, and so it is here.
    pub(super) fn by_others(edits: Vec<PlanDocumentEdit>) -> Result<Self, DocumentError> {
        check(&edits)?;
        let mut keys_left_out = false;
        let mut cleaned = |text: String| -> Result<String, DocumentError> {
            let (text, keys) = clean(text)?;
            keys_left_out |= keys;
            Ok(text)
        };
        let mut all = Vec::with_capacity(edits.len());
        for edit in edits {
            all.push(match edit {
                PlanDocumentEdit::Replace(it) => {
                    let old = with_line_feeds(it.old);
                    replace(written_out(&old).into_owned(), cleaned(it.new)?)
                }
                PlanDocumentEdit::Append(it) => append(cleaned(it.append)?),
            });
        }
        // Again, because a character that is written out is longer than it was.
        check(&all)?;
        Ok(Self { all, keys_left_out })
    }

    /// As [`Self::to_stored`] wrote them.
    pub(super) fn from_stored(stored: &str) -> Result<Self, DocumentError> {
        let all = serde_json::from_str(stored);
        Ok(Self {
            all: all.map_err(|_| fault("the edits of a proposal can't be read"))?,
            keys_left_out: false,
        })
    }

    pub(super) fn to_stored(&self) -> Result<String, DocumentError> {
        let written = serde_json::to_string(&self.all);
        written.map_err(|err| StoreError::Invalid(err.to_string()).into())
    }

    pub(super) fn all(&self) -> &[PlanDocumentEdit] {
        &self.all
    }

    /// What `text` becomes with these edits. The lines that they touch are
    /// written in `version`, and `written` says that of all others.
    pub(super) fn apply(
        &self,
        text: &str,
        written: &Lines,
        shown: &Shown<'_>,
        version: u32,
    ) -> Result<Applied, DocumentError> {
        let is: Vec<&str> = lines(text).collect();
        let sees: Vec<&str> = lines(&shown.text).collect();
        if [sees.len(), shown.fixed.len(), written.0.len()] != [is.len(); 3] {
            return Err(fault("a text is shown with other lines than it has"));
        }
        // Where each line of what is shown begins, and where the last one ends.
        let mut starts = vec![0];
        starts.extend(sees.iter().scan(0, |at, line| {
            *at += line.len();
            Some(*at)
        }));
        let line_of = |at: usize| starts.partition_point(|start| *start <= at) - 1;

        let places = self.places(&shown.text)?;
        let mut of_edit = vec![None; self.all.len()];
        for place in &places {
            of_edit[place.edit] = Some((line_of(place.from), line_of(place.to - 1)));
        }

        let mut new = New::default();
        let mut touched = Vec::new();
        let mut next = places.iter().peekable();
        let mut at = 0;
        while at < is.len() {
            if next.peek().is_none_or(|place| line_of(place.from) != at) {
                new.push(is[at], written.0[at]);
                at += 1;
                continue;
            }
            // From the first line of a passage to the last one that goes with it.
            let (mut end, mut from) = (at, starts[at]);
            let mut block = String::new();
            loop {
                while let Some(place) = next.next_if(|place| line_of(place.from) <= end) {
                    block.push_str(&shown.text[from..place.from]);
                    block.push_str(self.written_instead(place.edit));
                    from = place.to;
                    end = end.max(line_of(place.to - 1));
                }
                block.push_str(&shown.text[from..starts[end + 1]]);
                from = starts[end + 1];
                let runs_on = !block.is_empty() && !block.ends_with('\n');
                if !runs_on || end + 1 == is.len() {
                    break;
                }
                end += 1;
            }
            if let Some(line) = (at..=end).find(|line| shown.fixed[*line]) {
                return Err(DocumentError::refused(
                    "passage_fixed",
                    format!(
                        "line {} has something in it that you can't see, so only the user can \
                         change it",
                        line + 1
                    ),
                ));
            }
            // What two halves make together can be what neither of them was.
            let clean = match shown.to_others {
                true => for_others(&block),
                false => Cow::Borrowed(block.as_str()),
            };
            for line in lines(&clean) {
                new.push(line, version);
            }
            touched.extend(at..=end);
            at = end + 1;
        }
        for edit in &self.all {
            if let PlanDocumentEdit::Append(it) = edit {
                new.end_the_line();
                for line in lines(&it.append) {
                    new.push(line, version);
                }
            }
        }
        Ok(Applied {
            text: new.text,
            lines: Lines(new.written),
            touched,
            places: of_edit,
        })
    }

    fn written_instead(&self, edit: usize) -> &str {
        match &self.all[edit] {
            PlanDocumentEdit::Replace(it) => &it.new,
            PlanDocumentEdit::Append(_) => "",
        }
    }

    /// Where the passages are, from the first to the last in the text.
    fn places(&self, text: &str) -> Result<Vec<Place>, DocumentError> {
        let mut places = Vec::new();
        for (edit, it) in self.all.iter().enumerate() {
            let PlanDocumentEdit::Replace(it) = it else {
                continue;
            };
            let refused = |code, says: String| {
                Err(DocumentError::refused(
                    code,
                    format!("edit {}: {says}; nothing was changed", edit + 1),
                ))
            };
            let from = match found(text, &it.old)[..] {
                [] => {
                    let says = "this passage is not in the text; read it again";
                    return refused("no_match", says.to_owned());
                }
                [from] => from,
                ref all if all.len() > COUNTED => {
                    let says = format!("this passage is there more than {COUNTED} times");
                    return refused("several_matches", says);
                }
                ref all => {
                    let says =
                        format!("this passage is there {} times; name more of it", all.len());
                    return refused("several_matches", says);
                }
            };
            places.push(Place {
                edit,
                from,
                to: from + it.old.len(),
            });
        }
        places.sort_by_key(|place| place.from);
        for two in places.windows(2) {
            if two[1].from < two[0].to {
                return Err(DocumentError::refused(
                    "overlapping_edits",
                    format!(
                        "edits {} and {} change the same words; nothing was changed",
                        two[0].edit.min(two[1].edit) + 1,
                        two[0].edit.max(two[1].edit) + 1
                    ),
                ));
            }
        }
        Ok(places)
    }
}

/// A text that is put together from lines.
#[derive(Default)]
struct New {
    text: String,
    written: Vec<u32>,
}

impl New {
    fn push(&mut self, line: &str, written_in: u32) {
        self.text.push_str(line);
        self.written.push(written_in);
    }

    /// So that what comes now begins on a line of its own. Whoever wrote the last
    /// line still did.
    fn end_the_line(&mut self) {
        if !self.text.is_empty() && !self.text.ends_with('\n') {
            self.text.push('\n');
        }
    }
}

fn replace(old: String, new: String) -> PlanDocumentEdit {
    PlanDocumentEdit::Replace(ReplaceInPlanDocument { old, new })
}

fn append(append: String) -> PlanDocumentEdit {
    PlanDocumentEdit::Append(AppendToPlanDocument { append })
}

/// Everywhere that `old` begins, also where two of them share letters.
fn found(text: &str, old: &str) -> Vec<usize> {
    let step = old.chars().next().map_or(1, char::len_utf8);
    let mut found = Vec::new();
    let mut from = 0;
    while let Some(at) = text[from..].find(old) {
        found.push(from + at);
        if found.len() > COUNTED {
            break;
        }
        from += at + step;
    }
    found
}

fn check(edits: &[PlanDocumentEdit]) -> Result<(), DocumentError> {
    let refused = |code, says: String| Err(DocumentError::refused(code, says));
    if edits.is_empty() {
        return refused("no_edits", "there has to be at least one edit".to_owned());
    }
    if edits.len() > Limits::EDITS {
        let says = format!("at most {} edits go into one call", Limits::EDITS);
        return refused("too_many_edits", says);
    }
    let bytes = edits.iter().map(|edit| match edit {
        PlanDocumentEdit::Replace(it) => it.old.len() + it.new.len(),
        PlanDocumentEdit::Append(it) => it.append.len(),
    });
    if bytes.sum::<usize>() > Limits::EDITS_BYTES {
        let says = format!(
            "the edits of one call have at most {} bytes",
            Limits::EDITS_BYTES
        );
        return refused("edits_too_long", says);
    }
    for (at, edit) in (1..).zip(edits) {
        match edit {
            PlanDocumentEdit::Replace(it) if it.old.is_empty() => {
                let says = format!("edit {at}: old is empty; use append to add something");
                return refused("edit_empty", says);
            }
            PlanDocumentEdit::Append(it) if it.append.is_empty() => {
                return refused("edit_empty", format!("edit {at}: append is empty"));
            }
            PlanDocumentEdit::Replace(_) | PlanDocumentEdit::Append(_) => {}
        }
    }
    Ok(())
}

#[cfg(test)]
#[path = "edits_tests.rs"]
mod tests;
