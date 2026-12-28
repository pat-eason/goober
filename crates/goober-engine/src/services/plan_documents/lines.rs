//! Who wrote which line.
//!
//! A line has the line break that ends it, and nothing else ends one. So a text
//! is exactly its lines one after another, and an empty text has none.
//!
//! For each line there is the number of the version that it was written in, and
//! whoever wrote that version wrote the line. A change says which lines it
//! touches, and all others keep their number and move with the text. Nothing here
//! compares two versions to find out who wrote something. The one comparison is
//! in [`Lines::after_save`], where the user sends a whole text: it can only say
//! that a line is as it was, and what it isn't sure of is the user's.

use std::collections::HashMap;

/// The lines of a text, each with its line break.
pub(super) fn lines(text: &str) -> impl Iterator<Item = &str> {
    text.split_inclusive('\n')
}

/// What a line says. The last one of a text can be without a line break, and
/// getting one because another line comes after it doesn't change what it says.
pub(super) fn says(line: &str) -> &str {
    line.strip_suffix('\n').unwrap_or(line)
}

/// Lines beside each other that were written in the same version.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) struct Run {
    /// Counted from 1.
    pub from_line: u32,
    pub lines: u32,
    pub written_in: u32,
}

/// For each line of a text, the version that it was written in.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct Lines(pub Vec<u32>);

impl Lines {
    /// A text that was written all at once.
    pub(super) fn all_of(text: &str, version: u32) -> Self {
        Self(lines(text).map(|_| version).collect())
    }

    pub(super) fn runs(&self) -> Vec<Run> {
        let mut runs: Vec<Run> = Vec::new();
        for (at, written_in) in (1..).zip(&self.0) {
            match runs.last_mut() {
                Some(run) if run.written_in == *written_in => run.lines += 1,
                _ => runs.push(Run {
                    from_line: at,
                    lines: 1,
                    written_in: *written_in,
                }),
            }
        }
        runs
    }

    pub(super) fn from_runs(runs: &[Run]) -> Self {
        let lines = runs
            .iter()
            .flat_map(|run| std::iter::repeat_n(run.written_in, run.lines as usize));
        Self(lines.collect())
    }

    /// The lines of `new`, which the user made out of `old` in some way that
    /// nobody has seen. It becomes `version`.
    ///
    /// A line stays with whoever wrote it in two cases:
    ///
    /// - It is in both texts exactly once, and in the same order as the others
    ///   that are. Of lines that changed places, some are taken for moved.
    /// - It is between two such lines, or before the first or after the last, and
    ///   there everything is as it was.
    ///
    /// So a blank line next to a change becomes the user's, and so does a line
    /// that is there twice. What somebody else wrote can become the user's by
    /// mistake, and never the other way round: a line that stays with an agent is
    /// word for word one that the agent wrote.
    pub(super) fn after_save(&self, old: &str, new: &str, version: u32) -> Self {
        let before: Vec<&str> = lines(old).map(says).collect();
        let after: Vec<&str> = lines(new).map(says).collect();
        let mut written = vec![version; after.len()];
        let end = (before.len(), after.len());
        let mut from = (0, 0);
        for (was, is) in in_both(&before, &after).into_iter().chain([end]) {
            if before[from.0..was] == after[from.1..is] {
                written[from.1..is].copy_from_slice(&self.0[from.0..was]);
            }
            if (was, is) != end {
                written[is] = self.0[was];
            }
            from = (was + 1, is + 1);
        }
        Self(written)
    }
}

/// Where the lines are that both texts have exactly once: as many as there can
/// be that are in the same order in both.
pub(super) fn in_both(before: &[&str], after: &[&str]) -> Vec<(usize, usize)> {
    /// Where a line is, as long as that is one place.
    #[derive(Default)]
    struct Places {
        before: Option<usize>,
        after: Option<usize>,
        twice: bool,
    }
    let mut places: HashMap<&str, Places> = HashMap::with_capacity(before.len());
    for (at, line) in before.iter().enumerate() {
        let place = places.entry(line).or_default();
        place.twice |= place.before.replace(at).is_some();
    }
    for (at, line) in after.iter().enumerate() {
        let place = places.entry(line).or_default();
        place.twice |= place.after.replace(at).is_some();
    }
    let once = before.iter().enumerate().filter_map(|(was, line)| {
        let place = &places[line];
        place.after.filter(|_| !place.twice).map(|is| (was, is))
    });
    in_order(&once.collect::<Vec<_>>())
}

/// The longest part of `pairs` in which the second number goes up too. The first
/// one does already.
fn in_order(pairs: &[(usize, usize)]) -> Vec<(usize, usize)> {
    // For each length, the pair that ends such a part with the smallest number.
    let mut ends: Vec<usize> = Vec::new();
    let mut previous: Vec<Option<usize>> = Vec::with_capacity(pairs.len());
    for (at, (_, is)) in pairs.iter().enumerate() {
        let length = ends.partition_point(|end| pairs[*end].1 < *is);
        previous.push(length.checked_sub(1).map(|shorter| ends[shorter]));
        if length == ends.len() {
            ends.push(at);
        } else {
            ends[length] = at;
        }
    }
    let mut found = Vec::with_capacity(ends.len());
    let mut at = ends.last().copied();
    while let Some(pair) = at {
        found.push(pairs[pair]);
        at = previous[pair];
    }
    found.reverse();
    found
}

#[cfg(test)]
#[path = "lines_tests.rs"]
mod tests;
