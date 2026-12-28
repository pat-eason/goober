//! Which files of a workspace have changed.
//!
//! The answer is put together from three commands, because no single one says
//! everything:
//!
//! - `diff-index --cached` compares a commit with the index, and knows new names.
//!   It reads no file.
//! - `status` compares the index with the files, and lists those that git does
//!   not know. It reads only files whose size is what it was and whose time is
//!   not. So a pipe, a file that grows or one of a gigabyte keeps nobody waiting.
//! - `ls-files` knows the files that git was told not to look at.
//!
//! How many lines changed is counted after that, and the answer does not depend
//! on it: where counting fails or takes too long there are no numbers.
//!
//! What cannot be said is never left out in silence. [`Changes::complete`] is
//! false then, and only a complete answer without files means that nothing has
//! changed.

use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::sync::Arc;
use std::time::{Duration, Instant};

use goober_files::{Content, Root, There};

use crate::checkout::Checkout;
use crate::error::Refused;
use crate::git::{Answer, Git, TOO_LARGE, TOO_SLOW};
use crate::look::{DIFF, Look, NONE_IGNORED};
use crate::repository::{Base, UNREADABLE, is_id};

/// The most files that are listed.
pub const FILES: usize = 5_000;

/// The largest file whose lines are counted.
const COUNTED: u64 = 2 * 1024 * 1024;

/// The same as a setting: git calls larger ones binary, on both sides.
const COUNTED_SETTING: &str = "core.bigFileThreshold=2m";

/// How much is read to count the lines of files that git does not know.
const COUNTED_ALL: u64 = 64 * 1024 * 1024;

/// How long to count, at the most.
const COUNTING: Duration = Duration::from_secs(4);

/// How many bytes of names a command may get as arguments.
const NAMES: usize = 256 * 1024;

/// What to compare the files with.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Compare {
    /// The last commit.
    Uncommitted,
    /// The commit at which the branch of the workspace left the one that it was
    /// made from.
    SinceBase,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Changes {
    /// The commit that the files were compared with. None when there is no
    /// commit yet, and then everything is new.
    pub compared_with: Option<String>,
    /// Sorted by the bytes of their paths.
    pub files: Vec<Changed>,
    /// How many there are, as far as is known. Only [`FILES`] are listed, and
    /// those that git does not know are the first ones to be left out.
    pub count: usize,
    /// How many of them have a name that is not text, and are not listed.
    pub unnamed: usize,
    /// How many files the commit has and the folder has not, because git was
    /// told so (`skip-worktree`), as in a sparse checkout. They are not listed.
    pub absent: usize,
    /// Everything was looked at and everything is listed.
    pub complete: bool,
    /// Nobody could say in time which files are new to git.
    pub untracked_unknown: bool,
    /// The repository has filters, and they did not run. A file that only a
    /// filter knows to be unchanged may be listed.
    pub filters_off: bool,
    /// Every file that git knows and that is there, and every one that git
    /// neither knows nor ignores. In the order of their bytes. None when these
    /// are not all of them: of half a list nobody can say which files are gone.
    pub paths: Option<Vec<String>>,
    /// The branch that is checked out, without `refs/heads/`. None when there is
    /// none, and when its name is not text.
    pub branch: Option<String>,
    /// The last commit. None when there is none yet.
    pub commit: Option<String>,
    /// How many files are not as in the last commit, whatever the others were
    /// compared with. One with a new name counts twice.
    pub uncommitted: usize,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Changed {
    /// From the folder of the workspace.
    pub path: String,
    /// What it was called in the commit, if git takes it for the same file.
    pub old_path: Option<String>,
    pub kind: Kind,
    /// Git does not know it. It is not in the index.
    pub untracked: bool,
    /// What is staged is neither what is in the commit nor what is in the file.
    pub staged_differs: bool,
    /// Git was told not to look at it.
    pub hidden: Option<Hidden>,
    /// How many lines were added and removed. None when nobody counted.
    pub lines: Option<(usize, usize)>,
    /// It is not compared by lines.
    pub binary: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    Added,
    Modified,
    Deleted,
    Renamed,
    /// A file has become a link, or the other way round.
    TypeChanged,
    /// A merge has stopped at it.
    Conflicted,
    /// A repository inside of this one. It is one entry, whatever is in it.
    Nested,
    /// It is in the index and nowhere else.
    StagedOnly,
    /// Git was told not to look at it, so whether it has changed is not known.
    Hidden,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Hidden {
    AssumeUnchanged,
    SkipWorktree,
}

/// What is known about one path.
#[derive(Debug, Default)]
struct Entry {
    in_commit: bool,
    in_folder: bool,
    /// The index is not as the commit.
    staged: bool,
    /// The file is not as the index.
    unstaged: bool,
    untracked: bool,
    conflicted: bool,
    nested: bool,
    type_changed: bool,
    old_path: Option<Vec<u8>>,
    hidden: Option<Hidden>,
}

type Entries = BTreeMap<Vec<u8>, Entry>;

impl Entry {
    fn kind(&self) -> Kind {
        match (self.in_commit, self.in_folder) {
            _ if self.conflicted => Kind::Conflicted,
            _ if self.nested => Kind::Nested,
            _ if self.hidden.is_some() && !self.staged => Kind::Hidden,
            (false, true) => Kind::Added,
            (true, false) => Kind::Deleted,
            (false, false) => Kind::StagedOnly,
            (true, true) if self.old_path.is_some() => Kind::Renamed,
            (true, true) if self.type_changed => Kind::TypeChanged,
            (true, true) => Kind::Modified,
        }
    }
}

/// What `git status` says about the files, compared with the index.
#[derive(Debug, Default, PartialEq, Eq)]
struct Status {
    /// Each with a letter for what is different, and whether it is a repository.
    changed: Vec<(Vec<u8>, u8, bool)>,
    conflicted: Vec<Vec<u8>>,
    untracked: Vec<Vec<u8>>,
    branch: Option<String>,
    commit: Option<String>,
    /// How many files it names, also those that differ only in the index.
    count: usize,
}

impl Status {
    /// What `--branch` adds. Lines with other names can come with a later git.
    fn about_head(&mut self, record: &[u8]) {
        let Ok(line) = std::str::from_utf8(record) else {
            return;
        };
        if let Some(name) = line.strip_prefix("# branch.head ") {
            self.branch = (name != "(detached)").then(|| name.to_owned());
        } else if let Some(id) = line.strip_prefix("# branch.oid ") {
            self.commit = is_id(id).then(|| id.to_owned());
        }
    }
}

/// The parts of an answer between zeros. One that was cut off in the middle is
/// left out.
pub(crate) fn records(answer: &Answer) -> impl Iterator<Item = &[u8]> {
    let end = answer.output.iter().rposition(|byte| *byte == 0);
    let whole = &answer.output[..end.unwrap_or(0)];
    whole.split(|byte| *byte == 0).filter(|it| !it.is_empty())
}

/// None when this is not what `git status --porcelain=v2 -z` prints.
fn status(answer: &Answer) -> Option<Status> {
    let mut status = Status::default();
    for record in records(answer) {
        // What is before the path has this many parts, and no spaces in it.
        let count = match record[0] {
            b'1' => 9,
            b'u' => 11,
            b'?' | b'!' => 2,
            b'#' => {
                status.about_head(record);
                continue;
            }
            _ => return None,
        };
        status.count += usize::from(record[0] != b'!');
        let parts: Vec<_> = record.splitn(count, |byte| *byte == b' ').collect();
        let path = parts.get(count - 1)?.to_vec();
        match record[0] {
            b'1' => {
                let (letters, is_repository) = (parts[1], parts[2].starts_with(b"S"));
                let letter = *letters.get(1)?;
                if letter != b'.' {
                    status.changed.push((path, letter, is_repository));
                }
            }
            b'u' => status.conflicted.push(path),
            b'?' => status.untracked.push(path),
            _ => {}
        }
    }
    Some(status)
}

/// One line of `git diff-index --raw`.
#[derive(Debug, PartialEq, Eq)]
struct Staged {
    letter: u8,
    nested: bool,
    path: Vec<u8>,
    old_path: Option<Vec<u8>>,
}

/// None when this is not what `git diff-index --raw -z` prints.
fn staged(answer: &Answer) -> Option<Vec<Staged>> {
    let mut all = Vec::new();
    let mut records = records(answer);
    while let Some(about) = records.next() {
        let parts: Vec<_> = about
            .strip_prefix(b":")?
            .split(|byte| *byte == b' ')
            .collect();
        let [old_mode, new_mode, _, _, what] = parts[..] else {
            return None;
        };
        let letter = *what.first()?;
        let first = records.next()?.to_vec();
        let (old_path, path) = match letter {
            b'R' | b'C' => (Some(first), records.next()?.to_vec()),
            _ => (None, first),
        };
        all.push(Staged {
            letter,
            nested: [old_mode, new_mode].contains(&&b"160000"[..]),
            path,
            old_path: old_path.filter(|_| letter == b'R'),
        });
    }
    Some(all)
}

/// Put together what the commands said.
fn entries(staged: Vec<Staged>, status: Status) -> Entries {
    let mut all = Entries::new();
    for it in staged {
        let entry = Entry {
            in_commit: !matches!(it.letter, b'A' | b'C'),
            in_folder: it.letter != b'D',
            staged: true,
            nested: it.nested,
            conflicted: it.letter == b'U',
            type_changed: it.letter == b'T',
            old_path: it.old_path,
            ..Entry::default()
        };
        all.insert(it.path, entry);
    }
    // What the index has and nobody has said anything about is as in the commit.
    let known = |all: &mut Entries, path: Vec<u8>, change: &dyn Fn(&mut Entry)| {
        let entry = all.entry(path).or_insert_with(|| Entry {
            in_commit: true,
            in_folder: true,
            ..Entry::default()
        });
        change(entry);
    };
    for (path, letter, nested) in status.changed {
        known(&mut all, path, &|entry| {
            entry.unstaged = true;
            entry.nested |= nested;
            entry.type_changed |= letter == b'T';
            entry.in_folder = letter != b'D';
            // `git add --intent-to-add`: the index has the name only.
            entry.in_commit &= letter != b'A';
        });
    }
    for path in status.conflicted {
        known(&mut all, path, &|entry| entry.conflicted = true);
    }
    for mut path in status.untracked {
        // Only a repository is not taken apart.
        let nested = path.ends_with(b"/");
        if nested {
            path.pop();
        }
        let entry = all.entry(path).or_default();
        entry.in_folder = true;
        entry.untracked = true;
        entry.nested |= nested;
        entry.unstaged = true;
    }

    // Git finds new names by the index. They are none for somebody who looks at
    // the folder, when the new file is not there or the old one still is.
    let renamed = all.iter().filter_map(|(path, it)| {
        let old = it.old_path.as_ref()?;
        let still_there = all.get(old).is_some_and(|old| old.in_folder);
        (!it.in_folder || still_there).then(|| (path.clone(), old.clone()))
    });
    for (path, old) in renamed.collect::<Vec<_>>() {
        if let Some(entry) = all.get_mut(&path) {
            entry.old_path = None;
            entry.in_commit = false;
        }
        let old = all.entry(old).or_default();
        old.in_commit = true;
        old.staged = true;
    }
    all
}

/// The files that git knows, and what it was told about each.
fn known(answer: &Answer) -> Option<Vec<(Vec<u8>, Option<Hidden>)>> {
    let file = |record: &[u8]| {
        let (letter, path) = (record.first()?, record.get(2..)?);
        let hidden = match letter {
            b'S' => Some(Hidden::SkipWorktree),
            letter if letter.is_ascii_lowercase() => Some(Hidden::AssumeUnchanged),
            _ => None,
        };
        Some((path.to_vec(), hidden))
    };
    records(answer).map(file).collect()
}

/// The numbers of `git diff --numstat -z`, by the path of the file now. None in
/// place of the numbers is a file that is not compared by lines.
type Numbers = HashMap<Vec<u8>, (Option<Vec<u8>>, Option<(usize, usize)>)>;

fn numbers(answer: &Answer) -> Option<Numbers> {
    let mut all = Numbers::new();
    // The path is empty when a new name comes after it, and then the old name.
    let mut records = answer.output.split(|byte| *byte == 0);
    while let Some(record) = records.next().filter(|it| !it.is_empty()) {
        let mut parts = record.splitn(3, |byte| *byte == b'\t');
        let mut number = || std::str::from_utf8(parts.next()?).ok();
        let (added, removed) = (number()?, number()?);
        let lines = match (added, removed) {
            ("-", "-") => None,
            (added, removed) => Some((added.parse().ok()?, removed.parse().ok()?)),
        };
        let (old, path) = match parts.next()? {
            b"" => (Some(records.next()?.to_vec()), records.next()?),
            path => (None, path),
        };
        all.insert(path.to_vec(), (old, lines));
    }
    Some(all)
}

/// Those that are listed, and how many could not be.
fn chosen(mut all: Entries) -> (Vec<(Vec<u8>, Entry)>, usize, usize) {
    let (count, mut unnamed) = (all.len(), 0);
    all.retain(|path, entry| {
        let old = entry.old_path.as_deref().unwrap_or_default();
        let is_text = std::str::from_utf8(path).is_ok() && std::str::from_utf8(old).is_ok();
        unnamed += usize::from(!is_text);
        is_text
    });
    let mut all: Vec<_> = all.into_iter().collect();
    // Many new files must not push out what has changed in the others.
    all.sort_by_key(|(_, entry)| (entry.untracked, entry.hidden.is_some()));
    all.truncate(FILES);
    all.sort_by(|a, b| a.0.cmp(&b.0));
    (all, count, unnamed)
}

fn text(path: &[u8]) -> String {
    String::from_utf8_lossy(path).into_owned()
}

/// What the files are compared with.
pub(crate) struct Point {
    /// What git is told: a commit, or a tree without anything in it.
    pub(crate) tree: String,
    /// None when there is no commit yet.
    pub(crate) commit: Option<String>,
}

/// What `git status` said.
struct Looked {
    status: Status,
    whole: bool,
    untracked_unknown: bool,
    filters_off: bool,
}

/// What the commands said together, before anybody has looked at the files.
struct Said {
    entries: Entries,
    known: Vec<(Vec<u8>, Option<Hidden>)>,
    /// No file is read after this to count its lines.
    until: Instant,
}

/// The same, once somebody has.
struct Listed {
    files: Vec<Changed>,
    count: usize,
    unnamed: usize,
    absent: usize,
    paths: Vec<String>,
    /// Which files git may count the lines of. None is all.
    countable: Option<Vec<String>>,
}

fn listed(checkout: &Checkout, said: Said) -> Result<Listed, Refused> {
    let root = checkout.root()?;
    let mut entries = said.entries;
    let (mut paths, mut absent) = (BTreeSet::new(), 0);
    for (path, hidden) in said.known {
        // A sparse checkout lacks most of its files, and that is as it should
        // be, so they are only counted. One that git was told to take for
        // unchanged is not to be missing.
        if hidden == Some(Hidden::SkipWorktree) && !checkout.has(&path) {
            absent += 1;
            if let Some(entry) = entries.get_mut(&path) {
                (entry.hidden, entry.in_folder) = (hidden, false);
            }
            continue;
        }
        if hidden.is_some() {
            let entry = entries.entry(path.clone()).or_insert_with(|| Entry {
                in_commit: true,
                in_folder: true,
                ..Entry::default()
            });
            entry.hidden = hidden;
        }
        paths.insert(path);
    }
    for (path, entry) in &entries {
        if entry.nested || !entry.in_folder {
            paths.remove(path);
        } else {
            paths.insert(path.clone());
        }
    }
    let inside = |path: &[u8]| {
        let path = checkout.inside(path)?;
        std::str::from_utf8(path).ok().map(str::to_owned)
    };
    let paths = paths.iter().filter_map(|path| inside(path)).collect();

    let (chosen, count, unnamed) = chosen(entries);
    let all_are_here = chosen.len() == count;
    let mut files = Vec::new();
    let (mut to_count, mut left_out, mut read) = (Vec::new(), false, 0);
    for (for_git, entry) in chosen {
        let Some(path) = inside(&for_git) else {
            continue;
        };
        let mut file = Changed {
            kind: entry.kind(),
            old_path: entry.old_path.as_deref().and_then(inside),
            untracked: entry.untracked,
            staged_differs: entry.staged && entry.unstaged,
            hidden: entry.hidden,
            lines: None,
            binary: false,
            path,
        };
        if entry.untracked {
            // One that the commit has, but not the index, is not all new. Git
            // takes it for one that is gone, so nobody can count it.
            let is_new = !entry.nested && !entry.in_commit;
            if is_new && read < COUNTED_ALL && Instant::now() < said.until {
                read += count_new(&root, &mut file);
            }
        } else if !can_be_counted(checkout, &entry, &file) {
            left_out = true;
        } else {
            to_count.extend(entry.old_path.as_deref().map(text));
            to_count.push(text(&for_git));
        }
        files.push(file);
    }
    Ok(Listed {
        files,
        count,
        unnamed,
        absent,
        paths,
        countable: (left_out || !all_are_here).then_some(to_count),
    })
}

/// Whether git can read this one to count its lines, and soon.
fn can_be_counted(checkout: &Checkout, entry: &Entry, file: &Changed) -> bool {
    if entry.nested || entry.conflicted || entry.hidden.is_some() {
        return false;
    }
    match checkout.find(&file.path) {
        Ok(There::File(opened)) => !opened.is_online_only && opened.size <= COUNTED,
        Ok(There::Nothing | There::Link(_) | There::Folder { .. }) => true,
        Err(_) => false,
    }
}

/// Count the lines of a file that git does not know. Returns how much was read.
fn count_new(root: &Root, file: &mut Changed) -> u64 {
    let Ok(read) = root.read(&file.path) else {
        return 0;
    };
    match read.content {
        Content::Text(text) => file.lines = Some((text.lines, 0)),
        Content::Binary => file.binary = true,
        Content::TooLarge | Content::NotDownloaded => return 0,
        Content::NotUtf8 => {}
    }
    read.size
}

impl Look<'_> {
    /// The commit that a name stands for, if there is one.
    pub(crate) async fn resolve(&self, name: &str) -> Result<Option<String>, Refused> {
        let commit = format!("{name}^{{commit}}");
        let question = [
            "rev-parse",
            "--verify",
            "--quiet",
            "--end-of-options",
            &commit,
        ];
        let answer = self.ask(&question).await?;
        Ok(match answer.lines().as_deref() {
            Some([id]) if answer.worked() && is_id(id) => Some((*id).to_owned()),
            _ => None,
        })
    }

    pub(crate) async fn point(
        &self,
        compare: Compare,
        base: Option<&Base>,
    ) -> Result<Point, Refused> {
        let head = self.resolve("HEAD").await?;
        let commit = match compare {
            Compare::Uncommitted => head,
            Compare::SinceBase => {
                let base = base.ok_or(Refused::new(
                    "compare_unavailable",
                    "compare: this workspace was not made from a branch, so there is only the \
                     last commit to compare it with",
                ))?;
                Some(self.fork(base, head.as_deref()).await?)
            }
        };
        if let Some(commit) = commit {
            return Ok(Point {
                tree: commit.clone(),
                commit: Some(commit),
            });
        }
        // The id of nothing depends on how the repository makes its ids.
        let answer = self.ask(&["hash-object", "-t", "tree", "--stdin"]).await?;
        match answer.lines().as_deref() {
            Some([id]) if answer.worked() && is_id(id) => Ok(Point {
                tree: (*id).to_owned(),
                commit: None,
            }),
            _ => Err(answer.failure(UNREADABLE)),
        }
    }

    /// Where the branch of the workspace left the one that it was made from. That
    /// one can have moved since, or be gone.
    async fn fork(&self, base: &Base, head: Option<&str>) -> Result<String, Refused> {
        let recorded = self.resolve(&base.commit).await?;
        let now = self.resolve(&base.name).await?;
        if let (Some(head), Some(from)) = (head, now.or_else(|| recorded.clone())) {
            let answer = self.ask(&["merge-base", &from, head]).await?;
            match (answer.code, answer.lines().as_deref()) {
                // Several can be as good as each other. This is the first one.
                (Some(0), Some([id, ..])) if is_id(id) => return Ok((*id).to_owned()),
                // They have nothing in common.
                (Some(1), _) => {}
                _ => return Err(answer.failure(UNREADABLE)),
            }
        }
        recorded.ok_or(Refused::new(
            "base_commit_gone",
            "the commit that this workspace was made from is not in the repository any more",
        ))
    }

    /// The folder of the workspace, at the end of a command.
    fn within(&self) -> impl Iterator<Item = &str> {
        let within = self.checkout.within();
        ["--", within].into_iter().filter(|it| !it.is_empty())
    }

    /// What is staged, compared with a commit. False when that is not all.
    async fn staged(&self, tree: &str) -> Result<(Vec<Staged>, bool), Refused> {
        let ask = async |renames: &'static str, time| {
            let mut question = vec!["diff-index", "--cached", "--raw", "-z", renames];
            question.extend(DIFF);
            question.push(tree);
            question.extend(self.within());
            self.ask_for(time, self.output(), &question).await
        };
        // Comparing many files with each other can take long.
        let answer = match ask("--find-renames", self.left()? / 3).await {
            Err(why) if why.code == TOO_SLOW.code => ask("--no-renames", self.left()?).await?,
            answer => answer?,
        };
        if !answer.worked() && !answer.cut {
            return Err(answer.failure(UNREADABLE));
        }
        let staged = staged(&answer).ok_or(UNREADABLE)?;
        Ok((staged, !answer.cut))
    }

    async fn known(&self) -> Result<Vec<(Vec<u8>, Option<Hidden>)>, Refused> {
        let mut question = vec!["ls-files", "-z", "-v"];
        question.extend(self.within());
        let most = self.output().saturating_mul(8);
        let answer = self.ask_for(self.left()?, most, &question).await?;
        match known(&answer) {
            // In a repository this large nobody would know what is hidden.
            _ if answer.cut => Err(TOO_LARGE),
            Some(known) if answer.worked() => Ok(known),
            _ => Err(answer.failure(UNREADABLE)),
        }
    }

    /// What `git status` says about the files.
    async fn status(&self) -> Result<Looked, Refused> {
        let ask = async |untracked: &'static str, settings: &[&str], time| {
            let mut question = vec![
                "status",
                "--porcelain=v2",
                "-z",
                untracked,
                "--ignored=no",
                "--no-renames",
                "--ignore-submodules=dirty",
                "--branch",
                // Nobody asks for these numbers, and they can take long.
                "--no-ahead-behind",
            ];
            question.extend(self.within());
            self.read_files(time, self.output(), settings, &question)
                .await
        };
        let answer = ask("--untracked-files=all", &[], self.left()? * 2 / 3).await;
        let (untracked_unknown, (answer, filters_off)) = match answer {
            // To find new files git reads every `.gitignore`, and any of them can
            // be a pipe. What has changed in the others it can still say.
            Err(why) if why.code == TOO_SLOW.code => {
                let known = ask("--untracked-files=no", &[NONE_IGNORED], self.left()?);
                (true, known.await?)
            }
            answer => (false, answer?),
        };
        if !answer.worked() && !answer.cut {
            return Err(answer.failure(UNREADABLE));
        }
        Ok(Looked {
            status: status(&answer).ok_or(UNREADABLE)?,
            whole: !answer.cut,
            untracked_unknown,
            filters_off,
        })
    }

    /// Count the lines that were added and removed. None when that does not work.
    async fn numbers(&self, tree: &str, files: Option<&[String]>) -> Option<Numbers> {
        let mut question = vec!["diff", "--numstat", "-z", "--find-renames"];
        question.extend(DIFF);
        question.push(tree);
        match files {
            None => question.extend(self.within()),
            // Without a name git would take all of them.
            Some([]) => return None,
            Some(files) => {
                if files.iter().map(|it| it.len() + 1).sum::<usize>() > NAMES {
                    return None;
                }
                question.push("--");
                question.extend(files.iter().map(String::as_str));
            }
        }
        // Something has to be left for the last look at the folder.
        let time = COUNTING.min(self.left().ok()? / 2);
        let settings = [COUNTED_SETTING, NONE_IGNORED];
        let asked = self.read_files(time, self.output(), &settings, &question);
        let (answer, _) = asked.await.ok()?;
        numbers(&answer).filter(|_| answer.worked())
    }
}

impl Git {
    /// Say which files of a checkout are not as in a commit. `base` is what the
    /// workspace was made from.
    pub async fn changes(
        &self,
        checkout: Arc<Checkout>,
        compare: Compare,
        base: Option<&Base>,
    ) -> Result<Changes, Refused> {
        let look = Look::new(self, &checkout, self.limits().changes);
        let point = look.point(compare, base).await?;
        let (staged, staged_whole) = look.staged(&point.tree).await?;
        let known = look.known().await?;
        let mut looked = look.status().await?;
        let (branch, commit) = (looked.status.branch.take(), looked.status.commit.take());
        let uncommitted = looked.status.count;
        let whole = staged_whole && looked.whole && !looked.untracked_unknown;
        let said = Said {
            entries: entries(staged, looked.status),
            known,
            until: Instant::now() + COUNTING.min(look.left()? / 2),
        };

        let on_drive = checkout.clone();
        let mut listed = look.on_drive(move || listed(&on_drive, said)).await?;
        let countable = listed.countable.as_deref();
        if listed.files.iter().any(|it| !it.untracked)
            && let Some(numbers) = look.numbers(&point.tree, countable).await
        {
            let countable: Option<HashSet<_>> = countable.map(|it| it.iter().collect());
            for file in &mut listed.files {
                let path = checkout.for_git(&file.path);
                if countable.as_ref().is_none_or(|it| it.contains(&path)) {
                    count(&checkout, file, &numbers);
                }
            }
        }
        look.check_in_place().await?;
        Ok(Changes {
            compared_with: point.commit,
            complete: whole && listed.unnamed == 0 && listed.files.len() == listed.count,
            files: listed.files,
            count: listed.count,
            unnamed: listed.unnamed,
            absent: listed.absent,
            untracked_unknown: looked.untracked_unknown,
            filters_off: looked.filters_off,
            paths: whole.then_some(listed.paths),
            branch,
            commit,
            uncommitted,
        })
    }
}

/// Put the numbers of git beside a file.
fn count(checkout: &Checkout, file: &mut Changed, numbers: &Numbers) {
    if file.untracked || matches!(file.kind, Kind::Nested | Kind::Hidden | Kind::Conflicted) {
        return;
    }
    let path = checkout.for_git(&file.path);
    let old = file.old_path.as_ref().map(|it| checkout.for_git(it));
    match numbers.get(path.as_bytes()) {
        // Git may take it for another file than it did before.
        Some((from, _)) if from.as_deref() != old.as_ref().map(String::as_bytes) => {}
        Some((_, None)) => file.binary = true,
        Some((_, lines)) => file.lines = *lines,
        // In the end it is what it was, though the index has something else.
        None if file.kind == Kind::Modified => file.lines = Some((0, 0)),
        None => {}
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const ABOUT: &str = "N... 100644 100644 100644 1 2";

    fn answer(records: &[&str]) -> Answer {
        let records: Vec<_> = records.iter().map(|it| format!("{it}\0")).collect();
        Answer::of(records.concat().as_bytes())
    }

    /// Put together what `diff-index` and `status` say.
    fn all(index: &[&str], status_says: &[&str]) -> Entries {
        let staged = staged(&answer(index)).expect("reads");
        entries(staged, status(&answer(status_says)).expect("reads"))
    }

    fn kinds(all: &Entries) -> Vec<(&str, Kind)> {
        let name = |it| std::str::from_utf8(it).expect("text");
        all.iter()
            .map(|(path, it)| (name(path), it.kind()))
            .collect()
    }

    fn index(letter: &str) -> String {
        format!(":100644 100644 1 2 {letter}")
    }

    #[test]
    fn what_a_file_is() {
        // What the index has compared with the commit, and the file compared
        // with the index.
        for (index_says, status_says, kind) in [
            ("", ".M", Kind::Modified),
            ("", ".D", Kind::Deleted),
            ("", ".T", Kind::TypeChanged),
            ("M", "", Kind::Modified),
            ("M", ".M", Kind::Modified),
            ("M", ".D", Kind::Deleted),
            ("A", "", Kind::Added),
            ("A", "AM", Kind::Added),
            ("A", ".D", Kind::StagedOnly),
            ("D", "", Kind::Deleted),
            ("T", "", Kind::TypeChanged),
            // `git add --intent-to-add`.
            ("A", ".A", Kind::Added),
            ("", ".A", Kind::Added),
            // Taken out of the index, and still there.
            ("D", "?", Kind::Modified),
            ("", "?", Kind::Added),
        ] {
            let index = index(index_says);
            let status = match status_says {
                "?" => "? a b".to_owned(),
                letters => format!("1 {letters} {ABOUT} a b"),
            };
            let (index, status) = ([&*index, "a b"], [&*status]);
            let some = |says: &str, all| if says.is_empty() { 0 } else { all };
            let index = &index[..some(index_says, 2)];
            let found = all(index, &status[..some(status_says, 1)]);
            let found = kinds(&found);
            assert_eq!(found, [("a b", kind)], "{index_says} {status_says}");
        }
        let one = all(&[], &[&format!("u UU {ABOUT} 3 4 a b")]);
        assert_eq!(kinds(&one), [("a b", Kind::Conflicted)]);
        let nested = all(&[], &["? own/", "1 .M SC.. 1 1 1 1 2 sub"]);
        assert_eq!(
            kinds(&nested),
            [("own", Kind::Nested), ("sub", Kind::Nested)]
        );
        let nested = all(&[":000000 160000 1 2 A", "sub"], &[]);
        assert_eq!(kinds(&nested), [("sub", Kind::Nested)]);
    }

    #[test]
    fn a_new_name_is_one_only_in_the_folder() {
        let (letter, about) = (index("R090"), |it: &str| format!("1 {it} {ABOUT} new"));
        let renamed = [&*letter, "old", "new"];
        let found = all(&renamed, &[]);
        assert_eq!(kinds(&found), [("new", Kind::Renamed)]);
        assert_eq!(found[&b"new"[..]].old_path.as_deref(), Some(&b"old"[..]));
        let found = all(&renamed, &[&about(".M")]);
        assert_eq!(kinds(&found), [("new", Kind::Renamed)]);
        // The old one is there again, or still.
        let found = all(&renamed, &["? old"]);
        assert_eq!(
            kinds(&found),
            [("new", Kind::Added), ("old", Kind::Modified)]
        );
        // The new one is not.
        let found = all(&renamed, &[&about(".D")]);
        assert_eq!(
            kinds(&found),
            [("new", Kind::StagedOnly), ("old", Kind::Deleted)]
        );
        assert!(found.values().all(|it| it.old_path.is_none()));
        // Of a copy the old one was never gone.
        let found = all(&[&index("C100"), "old", "new"], &[]);
        assert_eq!(kinds(&found), [("new", Kind::Added)]);
    }

    #[test]
    fn answers_of_git() {
        let hidden = known(&answer(&["H a", "S b c", "h d", "s e", "M f"])).expect("reads");
        let hidden: Vec<_> = hidden.into_iter().map(|(_, it)| it).collect();
        let (assumed, skipped) = (Some(Hidden::AssumeUnchanged), Some(Hidden::SkipWorktree));
        assert_eq!(hidden, [None, skipped, assumed, assumed, None]);

        let found = numbers(&answer(&["1\t2\ta\tb", "-\t-\tc", "3\t0\t", "old", "new"]));
        let found = found.expect("reads");
        assert_eq!(found[&b"a\tb"[..]], (None, Some((1, 2))));
        assert_eq!(found[&b"c"[..]], (None, None));
        assert_eq!(found[&b"new"[..]], (Some(b"old".to_vec()), Some((3, 0))));

        // Cut off in the middle of a name.
        let mut cut = answer(&["? a", "? b"]);
        cut.output.extend(b"? c");
        assert_eq!(status(&cut).expect("reads").untracked, [b"a", b"b"]);
        cut.output.truncate(2);
        assert_eq!(status(&cut), Some(Status::default()));

        for broken in ["nonsense", "1 .M", "? ", "u x"] {
            let is_known = status(&answer(&[broken])).is_some_and(|it| it != Status::default());
            assert!(!is_known || broken == "? ", "{broken}");
        }
        assert_eq!(staged(&answer(&["nonsense"])), None);
        assert_eq!(staged(&answer(&[&index("M")])), None);
        assert_eq!(staged(&answer(&[&index("R100"), "old"])), None);
        assert!(numbers(&answer(&["1\t2"])).is_none());
        assert!(numbers(&answer(&["x\t2\ta"])).is_none());
    }

    #[test]
    fn many_new_files_push_out_nothing_else() {
        let mut entries = Entries::new();
        for number in 0..FILES + 10 {
            let mut entry = Entry {
                in_folder: true,
                untracked: true,
                ..Entry::default()
            };
            // The last ones are those that matter.
            entry.untracked = number < FILES + 5;
            entries.insert(format!("{number:06}").into_bytes(), entry);
        }
        entries.insert(b"\xff".to_vec(), Entry::default());
        let (files, count, unnamed) = chosen(entries);
        assert_eq!((files.len(), count, unnamed), (FILES, FILES + 11, 1));
        assert_eq!(files.iter().filter(|(_, it)| !it.untracked).count(), 5);
        assert!(files.is_sorted_by(|a, b| a.0 < b.0));
    }
}
