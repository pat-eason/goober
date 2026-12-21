//! What is different in one file, compared with a commit.
//!
//! Where the commit and the folder both have a file, git compares them, because
//! it knows about line ends, encodings and filters. It is told which of its own
//! objects to compare with which path, so it does not matter what the index says
//! about the file or whether git was told not to look at it. Everything else is
//! put together here: a new file is read the way every other file is that Goober
//! shows, and one that is gone comes from what git has stored.
//!
//! Git goes to the file by its path, and it follows links on the way. So the file
//! is opened here before that and after it, without following any, and has to be
//! the same one with the same contents. Whoever puts a link in the place of a
//! folder and takes it away again between the two looks can get the text of
//! another file into the answer.

use std::sync::Arc;

use goober_files::open::check_path;
use sha2::{Digest, Sha256};

use crate::changes::Compare;
use crate::checkout::{Checkout, There};
use crate::error::Refused;
use crate::git::{Answer, Git, TOO_LARGE};
use crate::look::{DIFF, Look, NONE_IGNORED};
use crate::repository::{Base, UNREADABLE, is_id};

/// A diff with more lines than this, those around a change included, is shown
/// only when somebody asks again.
pub const LINES: usize = 5_000;

/// The same for its text, in bytes.
pub const BYTES: usize = 200 * 1024;

/// No diff is shown that is larger than this, in bytes.
pub const MOST_BYTES: usize = 2 * 1024 * 1024;

/// The largest file that is compared, in bytes.
pub const FILE_BYTES: u64 = 16 * 1024 * 1024;

/// What git prints before the first change, at most: the path a few times.
const HEADER: usize = 64 * 1024;

/// Git looks for a zero byte in this much of a file. Text has none.
const BINARY_LOOK: usize = 8_000;

const NOTHING_THERE: Refused = Refused::new(
    "file_not_found",
    "neither the folder nor the commit has a file with this name",
);
const CHANGING: Refused = Refused::new(
    "file_changing",
    "this file was changed while git looked at it; try again in a moment",
);

/// What somebody wants to see.
#[derive(Debug, Clone, Default)]
pub struct Wanted {
    /// From the folder of the workspace.
    pub path: String,
    /// What the file is called in the commit, if that is something else.
    pub old_path: Option<String>,
    /// Whatever git or the bytes in it say, it is text.
    pub as_text: bool,
    /// Also when it is large.
    pub show_anyway: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Diff {
    /// The commit that the file was compared with. None when there is none yet.
    pub compared_with: Option<String>,
    pub state: State,
    /// What the commit has. None when it does not have the file.
    pub old: Option<Side>,
    /// What the folder has. None when the file is gone.
    pub new: Option<Side>,
    /// Only when `state` is [`State::Ok`].
    pub hunks: Vec<Hunk>,
    /// How many lines were added and removed. None when nobody counted.
    pub lines: Option<(usize, usize)>,
    /// The repository has filters, and they did not run. What is different may
    /// be only what a filter would have changed back.
    pub filters_off: bool,
    /// Tells what the folder has from anything else that it could have had. See
    /// [`Checkout::content_id`]. None when nobody could say, because the file is
    /// too large or did not stay the same.
    pub content_id: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum State {
    Ok,
    /// No line is different. There can still be another mode or name, or line
    /// ends that git does not mind.
    Same,
    /// Over [`LINES`] or [`BYTES`]. Somebody has to ask for it.
    Large,
    /// Over [`MOST_BYTES`], or one of the files is over [`FILE_BYTES`].
    TooLarge,
    /// One of the two is no text: it has zero bytes near its start.
    Binary,
    /// Both look like text, and `.gitattributes` says that they are not to be
    /// compared as such.
    MarkedBinary,
    /// Text in another encoding, or no text.
    NotUtf8,
    /// A repository of its own, or a file in one that this one does not have.
    /// Nobody looks into it.
    Nested,
    /// The file is only online. It was not fetched.
    NotDownloaded,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Side {
    pub kind: SideKind,
    /// In bytes. Of a repository it says nothing.
    pub size: u64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SideKind {
    File,
    /// One that can be run.
    Executable,
    /// Its text is where it leads.
    Link,
    Repository,
}

/// Lines that belong together. Their numbers start at 1.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Hunk {
    pub old_start: usize,
    pub old_lines: usize,
    pub new_start: usize,
    pub new_lines: usize,
    /// What git takes for the heading of these lines, such as the name of a
    /// function. Often empty.
    pub section: String,
    pub parts: Vec<Part>,
}

/// Lines of one kind that follow each other.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Part {
    pub kind: PartKind,
    /// Each line ends with `\n`, except one that is the last of its file and has
    /// no end there either.
    pub text: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PartKind {
    /// In both.
    Context,
    Added,
    Removed,
}

/// The same before anybody has looked whether it is text.
#[derive(Debug, Default)]
struct RawHunk {
    /// Start and count, in the old file and in the new one.
    old: (usize, usize),
    new: (usize, usize),
    section: Vec<u8>,
    parts: Vec<(PartKind, Vec<u8>)>,
}

/// What git has under a path in a commit.
struct Stored {
    side: Side,
    id: String,
}

/// What the folder has under a path.
#[derive(Debug, PartialEq, Eq)]
enum Seen {
    Nothing,
    /// The file has a number, which another file with the same name does not.
    File(Side, (i32, u64), Vec<u8>),
    Link(Vec<u8>),
    Repository,
    /// Its contents were not read.
    TooLarge(Side),
    NotDownloaded(Side),
}

impl Seen {
    fn side(&self) -> Option<Side> {
        match self {
            Self::Nothing => None,
            Self::File(side, ..) | Self::TooLarge(side) | Self::NotDownloaded(side) => Some(*side),
            Self::Link(target) => Some(Side {
                kind: SideKind::Link,
                size: target.len() as u64,
            }),
            Self::Repository => Some(Side {
                kind: SideKind::Repository,
                size: 0,
            }),
        }
    }

    fn id(&self) -> Option<String> {
        let (kind, bytes): (&[u8], &[u8]) = match self {
            Self::Nothing => (b"nothing", b""),
            Self::File(side, _, bytes) if side.kind == SideKind::Executable => (b"program", bytes),
            Self::File(_, _, bytes) => (b"file", bytes),
            Self::Link(target) => (b"link", target),
            Self::Repository | Self::TooLarge(_) | Self::NotDownloaded(_) => return None,
        };
        let digest = Sha256::new().chain_update(kind).chain_update(b"\0");
        let digest = digest.chain_update(bytes).finalize();
        Some(digest.iter().map(|byte| format!("{byte:02x}")).collect())
    }
}

impl Checkout {
    /// Tells what is there under a path from anything else that could be. The
    /// same for the same contents, whenever they were written. None for what is
    /// not compared: a large file, one that is only online, and a repository.
    pub fn content_id(&self, path: &str) -> Result<Option<String>, Refused> {
        Ok(self.see(path)?.id())
    }

    fn see(&self, path: &str) -> Result<Seen, Refused> {
        let opened = match self.find(path)? {
            There::File(opened) => opened,
            There::Link(target) => return Ok(Seen::Link(target)),
            There::Folder {
                is_repository: true,
            } => return Ok(Seen::Repository),
            // Whatever is in it now has names of its own.
            There::Nothing | There::Folder { .. } => return Ok(Seen::Nothing),
        };
        let mut side = Side {
            kind: match opened.is_executable {
                true => SideKind::Executable,
                false => SideKind::File,
            },
            size: opened.size,
        };
        if opened.is_online_only {
            return Ok(Seen::NotDownloaded(side));
        }
        let id = opened.id;
        Ok(match opened.bytes(FILE_BYTES)? {
            Some(bytes) => {
                side.size = bytes.len() as u64;
                Seen::File(side, id, bytes)
            }
            None => Seen::TooLarge(side),
        })
    }
}

impl Git {
    /// Say what is different in one file of a checkout. `base` is what the
    /// workspace was made from.
    pub async fn diff(
        &self,
        checkout: Arc<Checkout>,
        compare: Compare,
        base: Option<&Base>,
        wanted: Wanted,
    ) -> Result<Diff, Refused> {
        let look = Look::new(self, &checkout, self.limits().changes);
        let before = wanted.old_path.as_deref().unwrap_or(&wanted.path);
        check_path(before)?;
        let seen = look.see(&wanted.path).await?;
        let point = look.point(compare, base).await?;
        let stored = look.stored(&point.tree, before).await?;

        let (old, new) = (stored.as_ref().map(|it| it.side), seen.side());
        let mut diff = Diff {
            compared_with: point.commit,
            state: State::Ok,
            old,
            new,
            hunks: Vec::new(),
            lines: None,
            filters_off: false,
            content_id: seen.id(),
        };
        let kinds = [old, new].map(|side| side.map(|it| it.kind));
        if kinds == [None, None] {
            return Err(NOTHING_THERE);
        } else if kinds.contains(&Some(SideKind::Repository))
            || (old.is_none() && look.is_in_nested(&wanted.path).await?)
        {
            // Whether a file in there is new only that repository can say.
            diff.state = State::Nested;
        } else if matches!(seen, Seen::NotDownloaded(_)) {
            diff.state = State::NotDownloaded;
        } else if old.into_iter().chain(new).any(|it| it.size > FILE_BYTES) {
            diff.state = State::TooLarge;
        } else {
            look.compare(&mut diff, stored, seen, &wanted).await?;
        }
        look.check_in_place().await?;
        Ok(diff)
    }
}

impl Look<'_> {
    async fn see(&self, path: &str) -> Result<Seen, Refused> {
        let (checkout, path) = (Arc::clone(self.checkout), path.to_owned());
        self.on_drive(move || checkout.see(&path)).await
    }

    async fn is_in_nested(&self, path: &str) -> Result<bool, Refused> {
        let (checkout, path) = (Arc::clone(self.checkout), path.to_owned());
        self.on_drive(move || Ok(checkout.is_in_nested(&path)))
            .await
    }

    /// What a commit has under a path. None for a folder: what is in it has names
    /// of its own.
    async fn stored(&self, tree: &str, path: &str) -> Result<Option<Stored>, Refused> {
        let path = self.checkout.for_git(path);
        let question = ["ls-tree", "-l", "-z", "--full-tree", tree, "--", &path];
        let answer = self.ask(&question).await?;
        if !answer.worked() {
            return Err(answer.failure(UNREADABLE));
        }
        let Some(record) = answer.output.strip_suffix(b"\0") else {
            return Ok(None);
        };
        stored(record, path.as_bytes()).ok_or(UNREADABLE)
    }

    /// The contents of something that git has stored.
    async fn contents(&self, stored: &Stored) -> Result<Vec<u8>, Refused> {
        let most = usize::try_from(stored.side.size).map_err(|_| TOO_LARGE)?;
        let question = ["cat-file", "blob", &stored.id];
        let answer = self.ask_for(self.left()?, most, &question).await?;
        match answer.worked() {
            true => Ok(answer.output),
            false => Err(answer.failure(UNREADABLE)),
        }
    }

    /// Put what is different into `diff`.
    async fn compare(
        &self,
        diff: &mut Diff,
        stored: Option<Stored>,
        seen: Seen,
        wanted: &Wanted,
    ) -> Result<(), Refused> {
        let is_file = |it: &Stored| it.side.kind != SideKind::Link;
        let compared = match (&stored, &seen) {
            (Some(stored), Seen::File(..)) if is_file(stored) => {
                self.ask_git(diff, stored, seen, wanted).await?
            }
            _ => {
                let old = match &stored {
                    Some(stored) => Some(self.contents(stored).await?),
                    None => None,
                };
                let new = match seen {
                    Seen::File(_, _, bytes) | Seen::Link(bytes) => Some(bytes),
                    _ => None,
                };
                let is_binary = [&old, &new].into_iter().flatten().any(|it| is_binary(it));
                match is_binary && !wanted.as_text {
                    true => Compared::Binary,
                    false => Compared::Hunks(replaced(old, new)),
                }
            }
        };
        let raw = match compared {
            Compared::Hunks(raw) => raw,
            Compared::Binary => {
                diff.state = State::Binary;
                return Ok(());
            }
            Compared::MarkedBinary => {
                diff.state = State::MarkedBinary;
                return Ok(());
            }
            Compared::TooLarge => {
                diff.state = State::TooLarge;
                return Ok(());
            }
        };

        let size = Size::of(&raw);
        diff.lines = Some((size.added, size.removed));
        diff.state = if raw.is_empty() {
            State::Same
        } else if size.bytes > MOST_BYTES {
            State::TooLarge
        } else if !wanted.show_anyway && (size.lines > LINES || size.bytes > BYTES) {
            State::Large
        } else {
            match raw.into_iter().map(|it| it.text(wanted.as_text)).collect() {
                Some(hunks) => {
                    diff.hunks = hunks;
                    State::Ok
                }
                None => State::NotUtf8,
            }
        };
        Ok(())
    }

    /// Let git compare what it has stored with the file.
    async fn ask_git(
        &self,
        diff: &mut Diff,
        stored: &Stored,
        mut seen: Seen,
        wanted: &Wanted,
    ) -> Result<Compared, Refused> {
        let path = self.checkout.for_git(&wanted.path);
        let mut question = vec![
            "diff",
            "--patch",
            "--unified=3",
            "--inter-hunk-context=0",
            "--indent-heuristic",
        ];
        question.extend(DIFF);
        question.extend(wanted.as_text.then_some("--text"));
        question.extend([&*stored.id, "--", &path]);
        // Git calls everything binary that is over this, and it can be set to
        // nothing.
        let settings = ["core.bigFileThreshold=512m", NONE_IGNORED];
        let most = MOST_BYTES + HEADER;
        let mut again = false;
        let answer = loop {
            let time = self.left()?;
            let asked = self.read_files(time, most, &settings, &question).await?;
            let now = self.see(&wanted.path).await?;
            let (Seen::File(_, before, _), Seen::File(side, after, _)) = (&seen, &now) else {
                return Err(CHANGING);
            };
            diff.new = Some(*side);
            if now == seen {
                break asked;
            }
            if again {
                // One that somebody writes to all the time, such as a log. It is
                // the right one, but nobody knows what exactly was seen of it.
                if before != after {
                    return Err(CHANGING);
                }
                diff.content_id = None;
                break asked;
            }
            again = true;
            diff.content_id = now.id();
            seen = now;
        };
        let (answer, filters_off) = answer;
        diff.filters_off = filters_off;
        if answer.cut {
            return Ok(Compared::TooLarge);
        }
        if !answer.worked() {
            return Err(answer.failure(UNREADABLE));
        }
        match compared(&answer).ok_or(UNREADABLE)? {
            Compared::Binary if !has_zeros(&seen) && !self.has_zeros(stored).await? => {
                Ok(Compared::MarkedBinary)
            }
            compared => Ok(compared),
        }
    }

    async fn has_zeros(&self, stored: &Stored) -> Result<bool, Refused> {
        let question = ["cat-file", "blob", &stored.id];
        let answer = self.ask_for(self.left()?, BINARY_LOOK, &question).await?;
        match answer.worked() || answer.cut {
            true => Ok(is_binary(&answer.output)),
            false => Err(answer.failure(UNREADABLE)),
        }
    }
}

enum Compared {
    Hunks(Vec<RawHunk>),
    Binary,
    MarkedBinary,
    TooLarge,
}

fn is_binary(bytes: &[u8]) -> bool {
    bytes[..bytes.len().min(BINARY_LOOK)].contains(&0)
}

fn has_zeros(seen: &Seen) -> bool {
    matches!(seen, Seen::File(_, _, bytes) if is_binary(bytes))
}

/// One record of `git ls-tree -l`. None when it is no such thing.
fn stored(record: &[u8], path: &[u8]) -> Option<Option<Stored>> {
    let tab = record.iter().position(|byte| *byte == b'\t')?;
    let about = std::str::from_utf8(&record[..tab]).ok()?;
    let parts: Vec<_> = about.split_ascii_whitespace().collect();
    let [mode, _, id, size] = parts[..] else {
        return None;
    };
    let kind = match mode {
        "040000" => return Some(None),
        "120000" => SideKind::Link,
        "160000" => SideKind::Repository,
        "100755" => SideKind::Executable,
        _ => SideKind::File,
    };
    let size = match kind {
        SideKind::Repository => 0,
        _ => size.parse().ok()?,
    };
    let is_it = is_id(id) && record[tab + 1..] == *path;
    is_it.then(|| {
        Some(Stored {
            side: Side { kind, size },
            id: id.to_owned(),
        })
    })
}

/// All of one text in the place of all of another.
fn replaced(old: Option<Vec<u8>>, new: Option<Vec<u8>>) -> Vec<RawHunk> {
    let (old, new) = (old.unwrap_or_default(), new.unwrap_or_default());
    let place = |text: &[u8]| {
        let lines = lines(text);
        (usize::from(lines > 0), lines)
    };
    let hunk = RawHunk {
        old: place(&old),
        new: place(&new),
        section: Vec::new(),
        parts: [(PartKind::Removed, old), (PartKind::Added, new)]
            .into_iter()
            .filter(|(_, text)| !text.is_empty())
            .collect(),
    };
    match hunk.parts.is_empty() {
        true => Vec::new(),
        false => vec![hunk],
    }
}

/// How many lines a text has. One without an end counts too.
fn lines(text: &[u8]) -> usize {
    text.split_inclusive(|byte| *byte == b'\n').count()
}

/// Take apart what `git diff` prints about one file. None when it is something
/// else.
fn compared(answer: &Answer) -> Option<Compared> {
    let mut lines = answer.output.split_inclusive(|byte| *byte == b'\n');
    let mut hunks: Vec<RawHunk> = Vec::new();
    // First comes what the file is called, which none of the lines with changes
    // can be taken for.
    let mut next = loop {
        match lines.next() {
            Some(line) if line.starts_with(b"@@ ") => break Some(line),
            Some(line) if line.starts_with(b"Binary files ") => return Some(Compared::Binary),
            Some(_) => {}
            None => break None,
        }
    };
    while let Some(line) = next.take() {
        let mut hunk = heading(line)?;
        let (mut old, mut new) = (hunk.old.1, hunk.new.1);
        loop {
            let line = lines.next();
            let kind = match line.and_then(|it| it.first()) {
                // `\ No newline at end of file`, about the line before.
                Some(b'\\') => {
                    let (_, text) = hunk.parts.last_mut()?;
                    text.pop_if(|byte| *byte == b'\n');
                    continue;
                }
                _ if old == 0 && new == 0 => {
                    next = line;
                    break;
                }
                Some(b' ') => PartKind::Context,
                Some(b'-') => PartKind::Removed,
                Some(b'+') => PartKind::Added,
                _ => return None,
            };
            if kind != PartKind::Added {
                old = old.checked_sub(1)?;
            }
            if kind != PartKind::Removed {
                new = new.checked_sub(1)?;
            }
            let text = &line?[1..];
            match hunk.parts.last_mut() {
                Some((last, all)) if *last == kind => all.extend(text),
                _ => hunk.parts.push((kind, text.to_vec())),
            }
        }
        hunks.push(hunk);
    }
    Some(Compared::Hunks(hunks))
}

/// `@@ -1,3 +1,4 @@ section`. A count of one is left out.
fn heading(line: &[u8]) -> Option<RawHunk> {
    let line = line.strip_prefix(b"@@ -")?;
    let line = line.strip_suffix(b"\n").unwrap_or(line);
    let end = line.windows(3).position(|it| it == b" @@")?;
    let (old, new) = std::str::from_utf8(&line[..end]).ok()?.split_once(" +")?;
    let place = |text: &str| -> Option<(usize, usize)> {
        let (start, count) = text.split_once(',').unwrap_or((text, "1"));
        Some((start.parse().ok()?, count.parse().ok()?))
    };
    let section = &line[end + 3..];
    Some(RawHunk {
        old: place(old)?,
        new: place(new)?,
        section: section.strip_prefix(b" ").unwrap_or(section).to_vec(),
        parts: Vec::new(),
    })
}

#[derive(Default)]
struct Size {
    lines: usize,
    bytes: usize,
    added: usize,
    removed: usize,
}

impl Size {
    fn of(hunks: &[RawHunk]) -> Self {
        let mut size = Self::default();
        for (kind, text) in hunks.iter().flat_map(|it| &it.parts) {
            let lines = lines(text);
            size.lines += lines;
            size.bytes += text.len();
            match kind {
                PartKind::Context => {}
                PartKind::Added => size.added += lines,
                PartKind::Removed => size.removed += lines,
            }
        }
        size
    }
}

impl RawHunk {
    /// None when it is not text. `anyway` puts a mark in the place of what is
    /// not.
    fn text(self, anyway: bool) -> Option<Hunk> {
        let text = |bytes: Vec<u8>| match String::from_utf8(bytes) {
            Ok(text) => Some(text),
            Err(err) if anyway => Some(String::from_utf8_lossy(err.as_bytes()).into_owned()),
            Err(_) => None,
        };
        let parts = self.parts.into_iter();
        let parts = parts.map(|(kind, bytes)| {
            let text = text(bytes)?;
            Some(Part { kind, text })
        });
        Some(Hunk {
            old_start: self.old.0,
            old_lines: self.old.1,
            new_start: self.new.0,
            new_lines: self.new.1,
            // Git cuts it after so many bytes, also within a character.
            section: String::from_utf8_lossy(&self.section).into_owned(),
            parts: parts.collect::<Option<_>>()?,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn answer(output: &[u8]) -> Answer {
        Answer::of(output)
    }

    /// The parts of all hunks, each with the character that git writes.
    fn parts(output: &[u8]) -> Vec<(char, String)> {
        let Some(Compared::Hunks(hunks)) = compared(&answer(output)) else {
            panic!("no hunks");
        };
        let parts = hunks.into_iter().flat_map(|it| it.parts);
        let part = |(kind, text): (PartKind, Vec<u8>)| {
            let sign = match kind {
                PartKind::Context => ' ',
                PartKind::Added => '+',
                PartKind::Removed => '-',
            };
            (sign, String::from_utf8(text).expect("text"))
        };
        parts.map(part).collect()
    }

    #[test]
    fn what_git_prints_is_taken_apart() {
        let output = b"diff --git a/x b/x\nindex 1..2 100644\n--- a/x\n+++ b/x\n\
            @@ -1,3 +1,4 @@ fn one() {\n a\n-b\n+c\r\n+d\n \n\
            @@ -9 +10 @@\n--- a/x\n+@@ -1 +1 @@\n\\ No newline at end of file\n";
        let Some(Compared::Hunks(hunks)) = compared(&answer(output)) else {
            panic!("no hunks");
        };
        assert_eq!((hunks[0].old, hunks[0].new), ((1, 3), (1, 4)));
        assert_eq!(hunks[0].section, b"fn one() {");
        assert_eq!((hunks[1].old, hunks[1].new), ((9, 1), (10, 1)));
        let wanted = [
            (' ', "a\n"),
            ('-', "b\n"),
            ('+', "c\r\nd\n"),
            (' ', "\n"),
            // Lines that look like something else are still lines.
            ('-', "-- a/x\n"),
            ('+', "@@ -1 +1 @@"),
        ];
        assert_eq!(
            parts(output),
            wanted.map(|(sign, text)| (sign, text.into()))
        );

        let output = b"@@ -1 +1 @@\n-a\n\\ No newline at end of file\n+a\n";
        assert_eq!(parts(output), [('-', "a".into()), ('+', "a\n".into())]);
        assert!(parts(b"").is_empty());
        assert!(parts(b"diff --git a/x b/x\nold mode 100644\nnew mode 100755\n").is_empty());
        let binary = b"diff --git a/x b/x\nBinary files a/x and b/x differ\n";
        assert!(matches!(compared(&answer(binary)), Some(Compared::Binary)));
        for broken in [
            &b"@@ -1,2 +1 @@\n-a\n"[..],
            b"@@ -1 +1 @@\n-a\n+b\n+c\n",
            b"@@ -1 +1 @@\n-a\n+b\ndiff --git a/y b/y\n",
            b"@@ -1 +1 @@\n?a\n",
            b"@@ -x +1 @@\n+a\n",
            b"@@ -1 +1\n+a\n",
        ] {
            assert!(compared(&answer(broken)).is_none(), "{broken:?}");
        }
    }

    #[test]
    fn one_text_in_the_place_of_another() {
        let place = |old: Option<&str>, new: Option<&str>| {
            let bytes = |it: Option<&str>| it.map(|it| it.as_bytes().to_vec());
            let hunks = replaced(bytes(old), bytes(new));
            hunks.first().map(|it| (it.old, it.new, it.parts.len()))
        };
        assert_eq!(place(None, Some("")), None);
        assert_eq!(place(None, Some("a\nb")), Some(((0, 0), (1, 2), 1)));
        assert_eq!(place(Some("a\n"), None), Some(((1, 1), (0, 0), 1)));
        assert_eq!(place(Some("a"), Some("b")), Some(((1, 1), (1, 1), 2)));
    }

    #[test]
    fn what_a_commit_has() {
        let id = "a".repeat(40);
        let read = |record: &str| {
            let found = stored(record.as_bytes(), b"a b")?;
            Some(found.map(|it| (it.side.kind, it.side.size)))
        };
        let blob = |mode: &str| read(&format!("{mode} blob {id}     12\ta b"));
        assert_eq!(blob("100644"), Some(Some((SideKind::File, 12))));
        assert_eq!(blob("100755"), Some(Some((SideKind::Executable, 12))));
        assert_eq!(blob("120000"), Some(Some((SideKind::Link, 12))));
        let commit = read(&format!("160000 commit {id}       -\ta b"));
        assert_eq!(commit, Some(Some((SideKind::Repository, 0))));
        assert_eq!(read(&format!("040000 tree {id}       -\ta b")), Some(None));
        assert_eq!(read(&format!("100644 blob {id} 12\ta c")), None);
        assert_eq!(read("100644 blob x 12\ta b"), None);
        assert_eq!(read("nonsense"), None);
    }

    #[test]
    fn contents_have_an_id() {
        let side = |kind| Side { kind, size: 1 };
        let file = |kind, bytes: &[u8]| Seen::File(side(kind), (1, 2), bytes.to_vec()).id();
        let all = [
            Seen::Nothing.id(),
            file(SideKind::File, b""),
            file(SideKind::File, b"x"),
            file(SideKind::Executable, b"x"),
            Seen::Link(b"x".to_vec()).id(),
        ];
        for (index, one) in all.iter().enumerate() {
            assert!(one.as_ref().is_some_and(|it| it.len() == 64));
            assert!(!all[..index].contains(one));
        }
        let other = Seen::File(side(SideKind::File), (3, 4), b"x".to_vec());
        assert_eq!(other.id(), all[2]);
        assert_eq!(Seen::TooLarge(side(SideKind::File)).id(), None);
        assert_eq!(Seen::Repository.id(), None);
    }
}
