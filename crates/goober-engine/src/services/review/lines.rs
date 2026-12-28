//! How it stands with the lines of a comment: whether they still say what they said
//! when it was written.
//!
//! Only the lines themselves count, in the place where they were. A change anywhere
//! else in the file says nothing about them, unless it moves them. Nobody looks for
//! where they have gone, because a comment that moves by itself can end up at lines
//! that nobody has meant.
//!
//! Files change without telling anybody, so this is looked up each time that
//! somebody wants to see it. What was read goes nowhere.

use std::collections::BTreeMap;
use std::time::Duration;

use goober_files::Refused;
use goober_protocol::changes::{CompareWith, DiffPartKind, DiffState, FileDiff, GetDiff};
use goober_protocol::files::{FileState, ReadFile};
use goober_protocol::review::{ReviewComment, ReviewLines, ReviewPlace, ReviewSide};
use tokio::time::{Instant, timeout_at};

use crate::services::workspace::WorkspaceError;

use super::rows::has_lines;
use super::{Reviews, cut};

/// For all files together. Somebody waits for their comments, and these are worth
/// more than whether a line has changed.
const PATIENCE: Duration = Duration::from_secs(5);

/// What there is to compare with, for all comments on the same side of a file.
enum Side {
    /// By their numbers, from 1 on. The rest of a very long file is not in it.
    Lines {
        lines: BTreeMap<u32, String>,
        is_all: bool,
    },
    Missing,
    Unknown,
}

/// Everything that has to be asked for once.
#[derive(PartialEq, Eq, PartialOrd, Ord)]
enum Asked {
    File(String),
    /// The lines that were removed from it.
    Removed {
        path: String,
        old_path: Option<String>,
        since_base: bool,
    },
}

impl Asked {
    fn of(place: &ReviewPlace) -> Self {
        match place.side {
            ReviewSide::New => Self::File(place.path.clone()),
            ReviewSide::Old => Self::Removed {
                path: place.path.clone(),
                old_path: place.old_path.clone(),
                since_base: place.compare == Some(CompareWith::SinceBase),
            },
        }
    }
}

impl Reviews {
    /// Say of each of these comments how it stands with its lines. Those that are
    /// done are left out: nobody goes back to their lines.
    pub(super) async fn look_at_lines(&self, folder: &str, comments: &mut [ReviewComment]) {
        let until = Instant::now() + PATIENCE;
        let mut sides: BTreeMap<Asked, Side> = BTreeMap::new();
        for comment in comments.iter_mut().filter(|it| has_lines(it)) {
            let asked = Asked::of(&comment.place);
            if !sides.contains_key(&asked) {
                let side = timeout_at(until, self.side(folder, &asked)).await;
                sides.insert(Asked::of(&comment.place), side.unwrap_or(Side::Unknown));
            }
            comment.lines = match sides.get(&asked) {
                Some(side) => compare(side, &comment.place, comment.quote.as_deref()),
                None => ReviewLines::Unknown,
            };
        }
    }

    async fn side(&self, folder: &str, asked: &Asked) -> Side {
        match asked {
            Asked::File(path) => self.file(folder, path).await,
            Asked::Removed {
                path,
                old_path,
                since_base,
            } => {
                let compare = match since_base {
                    true => CompareWith::SinceBase,
                    false => CompareWith::Uncommitted,
                };
                let diff = GetDiff {
                    workspace_id: folder.to_owned(),
                    path: path.clone(),
                    old_path: old_path.clone(),
                    compare,
                    as_text: false,
                    show_anyway: true,
                    all_lines: false,
                };
                let diff = self.inner.changes.diff(diff).await;
                diff.map_or(Side::Unknown, |diff| removed(&diff))
            }
        }
    }

    async fn file(&self, folder: &str, path: &str) -> Side {
        let read = ReadFile {
            workspace_id: folder.to_owned(),
            path: path.to_owned(),
        };
        let found = match self.inner.files.read(read).await {
            Ok(found) => found,
            Err(err) if is_missing(&err) => return Side::Missing,
            Err(_) => return Side::Unknown,
        };
        match (found.state, found.text) {
            (FileState::Ok, Some(text)) => Side::Lines {
                lines: numbered(1, &text.text).collect(),
                is_all: !text.truncated,
            },
            _ => Side::Unknown,
        }
    }
}

/// A folder in the place of a file, or a link, is not that file either.
fn is_missing(err: &WorkspaceError) -> bool {
    [
        Refused::NotFound,
        Refused::NotAFolder,
        Refused::NotAFile,
        Refused::Link,
    ]
    .iter()
    .any(|it| it.code() == err.code())
}

fn numbered(from: u32, text: &str) -> impl Iterator<Item = (u32, String)> {
    // What comes after the last line break is no line.
    let text = text.strip_suffix('\n').unwrap_or(text);
    let lines = text.split('\n').map(|line| cut(line).to_owned());
    (from..).zip(lines)
}

/// The lines that a diff says were removed, by the numbers that they had.
fn removed(diff: &FileDiff) -> Side {
    match diff.state {
        DiffState::Ok => {}
        // Nothing is removed any more.
        DiffState::Same => {
            return Side::Lines {
                lines: BTreeMap::new(),
                is_all: true,
            };
        }
        _ => return Side::Unknown,
    }
    let mut lines = BTreeMap::new();
    for hunk in &diff.hunks {
        let mut at = hunk.old_start;
        for part in hunk
            .parts
            .iter()
            .filter(|it| it.kind != DiffPartKind::Added)
        {
            let count = u32::try_from(numbered(1, &part.text).count()).unwrap_or(u32::MAX);
            if part.kind == DiffPartKind::Removed {
                lines.extend(numbered(at, &part.text));
            }
            at = at.saturating_add(count);
        }
    }
    Side::Lines {
        lines,
        is_all: true,
    }
}

fn compare(side: &Side, place: &ReviewPlace, quote: Option<&str>) -> ReviewLines {
    let (lines, is_all) = match side {
        Side::Missing => return ReviewLines::FileMissing,
        Side::Unknown => return ReviewLines::Unknown,
        Side::Lines { lines, is_all } => (lines, *is_all),
    };
    let Some(quote) = quote else {
        return ReviewLines::Unknown;
    };
    let same = (place.start_line..=place.end_line)
        .zip(quote.split('\n'))
        .all(|(number, said)| lines.get(&number).is_some_and(|now| now == said));
    if same {
        return ReviewLines::Current;
    }
    let is_past = lines.last_key_value().map_or(0, |(last, _)| *last) < place.end_line;
    match is_past && !is_all {
        true => ReviewLines::Unknown,
        false => ReviewLines::Changed,
    }
}

#[cfg(test)]
mod tests {
    use goober_protocol::changes::{DiffHunk, DiffPart};

    use super::*;

    fn place(side: ReviewSide, start_line: u32, end_line: u32) -> ReviewPlace {
        ReviewPlace {
            path: "a.ts".to_owned(),
            old_path: None,
            side,
            compare: None,
            start_line,
            end_line,
        }
    }

    fn whole(text: &str, is_all: bool) -> Side {
        Side::Lines {
            lines: numbered(1, text).collect(),
            is_all,
        }
    }

    #[test]
    fn only_the_lines_themselves_count() {
        let about = |start, end| place(ReviewSide::New, start, end);
        let told = |now: &str, place, quote| compare(&whole(now, true), &place, Some(quote));
        assert_eq!(told("a\nb\nc\n", about(2, 2), "b"), ReviewLines::Current);
        assert_eq!(told("X\nb\nY\n", about(2, 2), "b"), ReviewLines::Current);
        assert_eq!(told("a\nb\nc", about(2, 3), "b\nc"), ReviewLines::Current);
        // An empty line at the end is a line.
        assert_eq!(told("a\n\n", about(2, 2), ""), ReviewLines::Current);
        assert_eq!(told("a\n", about(2, 2), ""), ReviewLines::Changed);
        // It has moved. Nobody goes after it.
        assert_eq!(told("a\nnew\nb\n", about(2, 2), "b"), ReviewLines::Changed);
        assert_eq!(told("a\nb\nX\n", about(2, 3), "b\nc"), ReviewLines::Changed);
        assert_eq!(told("a\n", about(2, 2), "b"), ReviewLines::Changed);
        assert_eq!(told("", about(1, 1), "a"), ReviewLines::Changed);
        // A line end that nobody sees is one as well.
        assert_eq!(told("a\r\n", about(1, 1), "a"), ReviewLines::Changed);
    }

    #[test]
    fn what_nobody_could_look_at_is_not_changed() {
        let place = place(ReviewSide::New, 3, 3);
        let told = |side: &Side, quote| compare(side, &place, quote);
        assert_eq!(told(&Side::Unknown, Some("c")), ReviewLines::Unknown);
        assert_eq!(told(&Side::Missing, Some("c")), ReviewLines::FileMissing);
        assert_eq!(told(&Side::Missing, None), ReviewLines::FileMissing);
        assert_eq!(
            told(&whole("a\nb\n", false), Some("c")),
            ReviewLines::Unknown
        );
        assert_eq!(
            told(&whole("a\nb\n", true), Some("c")),
            ReviewLines::Changed
        );
        assert_eq!(told(&whole("a\nb\nc\n", true), None), ReviewLines::Unknown);
    }

    #[test]
    fn only_the_start_of_a_long_line_is_compared() {
        let long = |end: &str| format!("{}{end}\n", "é".repeat(1_000));
        let place = place(ReviewSide::New, 1, 1);
        let quote = cut(&long("x")).to_owned();
        assert_eq!(quote.chars().count(), 1_000);
        let told = compare(&whole(&long("y"), true), &place, Some(&quote));
        assert_eq!(told, ReviewLines::Current);
    }

    #[test]
    fn a_line_that_was_removed_has_the_number_that_it_had() {
        let part = |kind, text: &str| DiffPart {
            kind,
            text: text.to_owned(),
        };
        let diff = |state, hunks| FileDiff {
            compared_with: None,
            state,
            old: None,
            new: None,
            hunks,
            lines: None,
            secrets_hint: false,
            filters_off: false,
            content_id: None,
        };
        let hunk = DiffHunk {
            old_start: 10,
            old_lines: 5,
            new_start: 20,
            new_lines: 4,
            section: String::new(),
            parts: vec![
                part(DiffPartKind::Context, "ten\neleven\n"),
                part(DiffPartKind::Removed, "twelve\nthirteen\n"),
                part(DiffPartKind::Added, "new\n"),
                part(DiffPartKind::Context, "fourteen\n"),
            ],
        };
        let side = removed(&diff(DiffState::Ok, vec![hunk]));
        let told =
            |start, end, quote| compare(&side, &place(ReviewSide::Old, start, end), Some(quote));
        assert_eq!(told(12, 13, "twelve\nthirteen"), ReviewLines::Current);
        assert_eq!(told(13, 13, "twelve"), ReviewLines::Changed);
        // It is there again.
        assert_eq!(told(14, 14, "fourteen"), ReviewLines::Changed);
        let place = place(ReviewSide::Old, 12, 12);
        let told = |state| compare(&removed(&diff(state, Vec::new())), &place, Some("twelve"));
        assert_eq!(told(DiffState::Same), ReviewLines::Changed);
        assert_eq!(told(DiffState::TooLarge), ReviewLines::Unknown);
    }
}
