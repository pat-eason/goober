//! What is in a worktree that a new checkout would not bring back.
//!
//! For somebody who is about to move the worktree away. So it hides nothing:
//!
//! - Settings that make git say less do not count here.
//! - What could not be looked at is in the report as that, and never as empty.
//! - Files that git was told not to look at are in it.
//!
//! Nothing in the worktree or in the repository runs. The filters that its
//! settings name are off, also those that the user's own settings name. A file
//! that only a filter knows to be unchanged can then be in the list of changed
//! ones, which does no harm. The report says when that can be.
//!
//! What git says goes by its own record of the files, and a program that ran in
//! the worktree can have changed that record. Whoever shows a report has to say
//! so.
//!
//! A report has a [seal](Report::seal): a digest of everything that the reader
//! could have seen in it, and of the size, time and number of every file that is
//! named. When somebody agrees to a report, the seal is how to tell whether
//! things still are as they were. An ignored folder is one line and stands for
//! all that is in it. What programs change inside of it meanwhile is not noticed
//! there, because some never stop, and then nobody could ever agree.

use std::collections::HashSet;
use std::ffi::OsStr;
use std::os::fd::OwnedFd;
use std::os::unix::ffi::OsStrExt;
use std::path::{Path, PathBuf};

use goober_files::Root;
use goober_files::open::open_git_file;
use rustix::fs::{AtFlags, Dir, FileType, Mode, OFlags, fstat, openat, statat};
use sha2::{Digest, Sha256};

use crate::error::Refused;
use crate::git::{About, Git, Question, Takes};
use crate::leave::{check_shared, early_head, has_barely_begun};
use crate::linked::{Linked, is_missing};
use crate::look::HONEST;
use crate::place::{NO_LINKS, path_of};
use crate::record::{clean, line_of};
use crate::repository::{Repository, UNREADABLE, is_id, part};

/// How many of one kind are named. All are counted.
const NAMED: usize = 200;

/// How much text all of it has together, in bytes.
const TEXT: usize = 256 * 1024;

/// The longest name of a commit, in letters.
const SUBJECT: usize = 200;

/// How many files and folders are looked at to find repositories. More than any
/// project has.
const ENTRIES: usize = 3_000_000;

/// A file that was copied from the main checkout is no larger.
const COPIED: u64 = 10 * 1024 * 1024;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Kind {
    /// Files that git knows and that are not as in the last commit.
    Changed,
    /// Files that git does not know.
    Untracked,
    /// Files and folders that git ignores.
    Ignored,
    /// Repositories inside of it. They go with it.
    NestedRepository,
    /// Worktrees of any repository inside of it, and repositories that have
    /// worktrees elsewhere. Moving them breaks them.
    NestedWorktree,
    /// Files that git was told not to look at (`skip-worktree`,
    /// `assume-unchanged`).
    Hidden,
    /// Commits that nothing but the HEAD of this worktree leads to.
    DetachedCommit,
    /// Commits that are only on the branch of this worktree.
    BranchCommit,
    /// Something that git is in the middle of.
    Operation,
    Submodule,
}

/// All of one kind. There is none without anything in it, except one that could
/// not be looked at.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Group {
    pub kind: Kind,
    /// False when this is not all, or when nobody could look.
    pub checked: bool,
    /// How many there are, as far as is known.
    pub count: usize,
    /// The first of them.
    pub items: Vec<Item>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Item {
    /// A path inside the worktree, or the id of a commit and its subject, or the
    /// name of an operation. Somebody else can have chosen it.
    pub text: String,
    /// The main checkout has the same file with the same contents, and the user
    /// wants it copied into every worktree.
    pub copied: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Report {
    pub groups: Vec<Group>,
    pub head: Option<Head>,
    /// Some settings name filters, and those were off. A file that only a filter
    /// knows to be unchanged can be among the changed ones. The seal leaves this
    /// out: a yes is for what is in the lists, and they are in it.
    pub filters_off: bool,
    digest: [u8; 32],
}

/// What is checked out.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Head {
    /// Without `refs/heads/`. None on a detached HEAD.
    pub branch: Option<String>,
    /// None on a branch without commits.
    pub commit: Option<String>,
}

impl Report {
    pub fn group(&self, kind: Kind) -> Option<&Group> {
        self.groups.iter().find(|it| it.kind == kind)
    }

    /// The same for the same state of the same worktree, and for nothing else.
    /// `more` is what the caller tells the user beside the report.
    pub fn seal(&self, more: &[&str]) -> String {
        let mut seal = Seal(Sha256::new());
        seal.add(&self.digest);
        for text in more {
            seal.add(text.as_bytes());
        }
        let digest = seal.0.finalize();
        digest.iter().map(|byte| format!("{byte:02x}")).collect()
    }
}

struct Seal(Sha256);

impl Seal {
    /// With its length, so that no two lists look the same.
    fn add(&mut self, bytes: &[u8]) {
        self.0.update((bytes.len() as u64).to_le_bytes());
        self.0.update(bytes);
    }

    /// What a file is, and not what is in it. A folder stands for all that is
    /// inside of it, so its time does not count.
    fn add_file(&mut self, folder: &OwnedFd, path: &[u8]) {
        self.add(path);
        let path = path.strip_suffix(b"/").unwrap_or(path);
        let Ok(stat) = statat(folder, OsStr::from_bytes(path), AtFlags::SYMLINK_NOFOLLOW) else {
            return self.add(b"gone");
        };
        self.add(&stat.st_ino.to_le_bytes());
        self.add(&stat.st_mode.to_le_bytes());
        if FileType::from_raw_mode(stat.st_mode) != FileType::Directory {
            self.add(&stat.st_size.to_le_bytes());
            self.add(&stat.st_mtime.to_le_bytes());
            self.add(&stat.st_mtime_nsec.to_le_bytes());
        }
    }
}

/// The paths of one kind. False when these are not all.
type Found = (Vec<Vec<u8>>, bool);

/// The entries of `git status`, by what they are.
#[derive(Default)]
struct Status {
    changed: Vec<Vec<u8>>,
    untracked: Vec<Vec<u8>>,
    ignored: Vec<Vec<u8>>,
    /// Submodules that are not as in the last commit.
    submodules: Vec<Vec<u8>>,
}

/// What `git ls-files` says.
#[derive(Default)]
struct Listed {
    hidden: Vec<Vec<u8>>,
    submodules: Vec<Vec<u8>>,
}

/// What git says about a worktree. None is what it could not say.
struct Said {
    filters_off: bool,
    status: Option<Status>,
    listed: Option<Listed>,
    head: Option<Head>,
    commits: (Kind, Texts),
}

impl Said {
    /// For a record that git [cannot be asked about](has_barely_begun). Nobody
    /// knows anything then, except that nothing is in an empty folder.
    fn without_git(folder: &OwnedFd, git_dir: &Path) -> Self {
        let empty = is_empty(folder);
        let no_commit = empty && early_head(git_dir).is_none();
        Self {
            filters_off: false,
            status: empty.then(Status::default),
            listed: empty.then(Listed::default),
            head: None,
            commits: (Kind::DetachedCommit, (Vec::new(), 0, no_commit)),
        }
    }
}

impl Git {
    /// Say what is in the worktree `tree` of `repository`. `copied` are the
    /// files that the user wants copied from the main checkout.
    pub async fn report(
        &self,
        repository: &Repository,
        tree: &Linked,
        copied: &[String],
    ) -> Result<Report, Refused> {
        // Otherwise git would speak of another repository.
        check_shared(&repository.common_dir, &tree.git_dir)?;
        // The folder that was opened, whatever the path leads to by now.
        let folder = tree.folder.try_clone().map_err(|_| UNREADABLE)?;
        let (git_dir, main, copied) = (
            tree.git_dir.clone(),
            repository.top.clone(),
            copied.to_owned(),
        );
        let said = if has_barely_begun(&git_dir) {
            let folder = folder.try_clone().map_err(|_| UNREADABLE)?;
            let git_dir = git_dir.clone();
            let looked = tokio::task::spawn_blocking(move || Said::without_git(&folder, &git_dir));
            looked.await.map_err(|_| UNREADABLE)?
        } else {
            self.said(tree).await?
        };
        let Said {
            filters_off,
            status,
            listed,
            head,
            commits,
        } = said;
        let status_known = status.is_some();
        let status = status.unwrap_or_default();
        let listed_known = listed.is_some();
        let listed = listed.unwrap_or_default();
        let of_head = head.clone();
        let made = tokio::task::spawn_blocking(move || {
            let mut nested = Nested::default();
            let nested_known = nested.look_in(&folder);
            let mut submodules = listed.submodules;
            submodules.extend(status.submodules);
            submodules.sort();
            submodules.dedup();
            let no_submodule = |path: &Vec<u8>| !submodules.contains(path);
            nested.repositories.retain(no_submodule);
            nested.worktrees.retain(no_submodule);
            // Git calls a repository of somebody's an untracked folder.
            let is_nested = |path: &Vec<u8>| {
                let path = path.strip_suffix(b"/");
                path.is_some_and(|path| nested.repositories.iter().any(|it| it == path))
            };
            let mut untracked = status.untracked;
            untracked.retain(|path| !is_nested(path));
            let mut hidden = listed.hidden;
            // A file that is not there cannot be lost. In a sparse checkout that
            // is most of them.
            hidden.retain(|path| exists(&folder, path));

            let (kind, commits) = commits;
            let mut writer = Writer::new(&folder);
            writer.seal.add(head_text(of_head.as_ref()).as_bytes());
            writer.files(Kind::Changed, (status.changed, status_known));
            writer.files(Kind::Untracked, (untracked, status_known));
            writer.copied = copied_files(&main, &folder, &copied);
            writer.files(Kind::Ignored, (status.ignored, status_known));
            writer.copied.clear();
            writer.files(Kind::NestedRepository, (nested.repositories, nested_known));
            if !nested.worktrees.is_empty() {
                writer.files(Kind::NestedWorktree, (nested.worktrees, nested_known));
            }
            writer.files(Kind::Hidden, (hidden, listed_known));
            writer.texts(kind, commits);
            writer.texts(Kind::Operation, operations(&git_dir));
            writer.files(Kind::Submodule, (submodules, listed_known));
            writer.done()
        });
        let (groups, digest) = made.await.map_err(|_| UNREADABLE)?;
        Ok(Report {
            groups,
            head,
            filters_off,
            digest,
        })
    }

    /// Ask git everything that only it can say about `tree`.
    async fn said(&self, tree: &Linked) -> Result<Said, Refused> {
        let about = About::Pinned {
            git_dir: &tree.git_dir,
            work_tree: tree.path(),
        };
        let quiet = quiet(&self.settings(about).await?);
        let head = self.head(about).await.ok();
        let status = match &quiet {
            Some(quiet) => self.status(quiet, about).await,
            None => None,
        };
        Ok(Said {
            filters_off: quiet.as_deref().is_some_and(has_filters),
            status,
            listed: self.listed(about).await,
            commits: self.only_here(about, head.as_ref()).await,
            head,
        })
    }

    /// What is checked out. An error when git cannot say.
    pub(crate) async fn head(&self, about: About<'_>) -> Result<Head, Refused> {
        let question = ["symbolic-ref", "--quiet", "HEAD"];
        let answer = self.ask(about, Takes::Look, &question, Vec::new()).await?;
        let branch = match answer.code {
            Some(0) => {
                let name = answer.lines().and_then(|it| it.first().copied());
                let name = name.and_then(|it| it.strip_prefix("refs/heads/"));
                Some(name.ok_or(UNREADABLE)?.to_owned())
            }
            Some(1) => None,
            _ => return Err(UNREADABLE),
        };
        let question = ["rev-parse", "--verify", "--quiet", "HEAD^{commit}"];
        let answer = self.ask(about, Takes::Look, &question, Vec::new()).await?;
        let commit = answer.lines().and_then(|it| match it[..] {
            [commit] if answer.worked() && is_id(commit) => Some(commit.to_owned()),
            _ => None,
        });
        if commit.is_none() && branch.is_none() {
            return Err(UNREADABLE);
        }
        Ok(Head { branch, commit })
    }

    /// None when git could not say it all.
    async fn status(&self, quiet: &[String], about: About<'_>) -> Option<Status> {
        let question = [
            "status",
            "--porcelain=v2",
            "-z",
            "--untracked-files=all",
            // Not what is inside of an ignored folder.
            "--ignored=matching",
            "--no-renames",
            // Looking into them would start git there, with their settings.
            "--ignore-submodules=dirty",
        ];
        let command = Question {
            args: &question,
            settings: quiet,
            ..Question::default()
        };
        let asked = self.ask_with(about, Takes::Work, command);
        let answer = asked.await.ok().filter(|it| it.worked())?;
        let mut status = Status::default();
        for line in answer.output.split(|byte| *byte == 0) {
            let Some(kind) = line.first() else { continue };
            // What is before the path has this many parts, and no spaces in it.
            let parts = match kind {
                b'1' => 9,
                b'u' => 11,
                b'?' | b'!' => 2,
                b'#' => continue,
                _ => return None,
            };
            let parts: Vec<_> = line.splitn(parts, |byte| *byte == b' ').collect();
            let path = parts.last()?.to_vec();
            match kind {
                b'?' => status.untracked.push(path),
                b'!' => status.ignored.push(path),
                _ if parts.get(2)?.starts_with(b"S") => status.submodules.push(path),
                _ => status.changed.push(path),
            }
        }
        Some(status)
    }

    /// None when git could not say it all.
    async fn listed(&self, about: About<'_>) -> Option<Listed> {
        let question = ["ls-files", "-z", "-v", "-s"];
        let asked = self.ask(about, Takes::Work, &question, Vec::new());
        let answer = asked.await.ok().filter(|it| it.worked())?;
        let mut listed = Listed::default();
        for line in answer.output.split(|byte| *byte == 0) {
            let Some(tab) = line.iter().position(|byte| *byte == b'\t') else {
                continue;
            };
            let (about, path) = (&line[..tab], line[tab + 1..].to_vec());
            // A small letter is `assume-unchanged`, an S is `skip-worktree`.
            let tag = about.first()?;
            if tag.is_ascii_lowercase() || *tag == b'S' {
                listed.hidden.push(path.clone());
            }
            if about[1..].starts_with(b" 160000 ") {
                listed.submodules.push(path);
            }
        }
        Some(listed)
    }

    /// The commits that no other branch, remote branch or tag leads to.
    async fn only_here(&self, about: About<'_>, head: Option<&Head>) -> (Kind, Texts) {
        let unknown = (Vec::new(), 0, false);
        let Some(head) = head else {
            return (Kind::DetachedCommit, unknown);
        };
        let kind = match head.branch {
            Some(_) => Kind::BranchCommit,
            None => Kind::DetachedCommit,
        };
        let Some(commit) = &head.commit else {
            return (kind, (Vec::new(), 0, true));
        };
        let branch = head.branch.as_deref();
        let Ok(count) = self.count_only(about, commit, branch).await else {
            return (kind, unknown);
        };
        if count == 0 {
            return (kind, (Vec::new(), 0, true));
        }
        let most = format!("--max-count={NAMED}");
        let except = branch.map(|branch| format!("--exclude={branch}"));
        let mut question = vec!["rev-list", "--no-commit-header", "--format=%H %s", &most];
        question.extend([commit.as_str(), "--not"]);
        question.extend(except.as_deref());
        question.extend(["--branches", "--tags", "--remotes"]);
        let asked = self.ask(about, Takes::Work, &question, Vec::new()).await;
        let lines = asked.ok().filter(|it| it.worked()).map(|answer| {
            let text = String::from_utf8_lossy(&answer.output).into_owned();
            let lines = text
                .lines()
                .map(|line| line.chars().take(SUBJECT).collect());
            lines.collect()
        });
        match lines {
            Some(lines) => (kind, (lines, count, true)),
            None => (kind, (Vec::new(), count, false)),
        }
    }

    /// How many commits only `commit` leads to, and no branch but `except`, no
    /// remote branch and no tag.
    pub(crate) async fn count_only(
        &self,
        about: About<'_>,
        commit: &str,
        except: Option<&str>,
    ) -> Result<usize, Refused> {
        let except = except.map(|branch| format!("--exclude={branch}"));
        let mut question = vec!["rev-list", "--count", commit, "--not"];
        question.extend(except.as_deref());
        question.extend(["--branches", "--tags", "--remotes"]);
        let answer = self.ask(about, Takes::Work, &question, Vec::new()).await?;
        let count = answer.lines().and_then(|it| it.first()?.parse().ok());
        count.filter(|_| answer.worked()).ok_or(UNREADABLE)
    }
}

/// Settings that turn every filter off, and those that could hide something.
/// None when one has a name that cannot be given to git in this way.
fn quiet(names: &[String]) -> Option<Vec<String>> {
    let mut settings: Vec<_> = HONEST.map(str::to_owned).to_vec();
    let mut filters = HashSet::new();
    for name in names {
        let variables = [".clean", ".smudge", ".process", ".required"];
        let filter = variables.iter().find_map(|it| part(name, "filter.", it));
        let Some(filter) = filter.filter(|it| filters.insert(*it)) else {
            continue;
        };
        // Git takes what is before the first one for the name.
        if filter.contains(['=', '\n', char::REPLACEMENT_CHARACTER]) {
            return None;
        }
        settings.extend([
            format!("filter.{filter}.clean="),
            format!("filter.{filter}.smudge="),
            format!("filter.{filter}.process="),
            format!("filter.{filter}.required=false"),
        ]);
    }
    Some(settings)
}

/// Whether [`quiet`] had a filter to turn off.
fn has_filters(quiet: &[String]) -> bool {
    quiet.iter().any(|it| it.starts_with("filter."))
}

fn head_text(head: Option<&Head>) -> String {
    let Some(head) = head else {
        return "unknown".to_owned();
    };
    let branch = head.branch.as_deref().unwrap_or("-");
    format!("{} {branch}", head.commit.as_deref().unwrap_or("-"))
}

fn exists(folder: &OwnedFd, path: &[u8]) -> bool {
    statat(folder, OsStr::from_bytes(path), AtFlags::SYMLINK_NOFOLLOW).is_ok()
}

/// Lines, how many there are in all, and whether that is known.
type Texts = (Vec<String>, usize, bool);

/// What git is in the middle of, by the files that it keeps about it in the
/// record of a worktree.
pub(crate) fn operations(git_dir: &Path) -> Texts {
    const FILES: [(&str, &str); 7] = [
        ("rebase-merge", "a rebase"),
        ("rebase-apply", "a rebase"),
        ("MERGE_HEAD", "a merge"),
        ("CHERRY_PICK_HEAD", "a cherry-pick"),
        ("REVERT_HEAD", "a revert"),
        ("sequencer", "several cherry-picks or reverts"),
        ("BISECT_LOG", "a bisect"),
    ];
    let (mut found, mut known) = (Vec::new(), true);
    for (file, name) in FILES {
        match git_dir.join(file).symlink_metadata() {
            Ok(_) => found.push(name.to_owned()),
            Err(err) if is_missing(&err) => {}
            Err(_) => known = false,
        }
    }
    let count = found.len();
    (found, count, known)
}

/// Repositories and worktrees that are somewhere inside, by their paths.
#[derive(Default)]
struct Nested {
    repositories: Vec<Vec<u8>>,
    worktrees: Vec<Vec<u8>>,
}

const FOLDER: OFlags = NO_LINKS;

impl Nested {
    /// Look at every folder. No link is followed. Returns whether all could be
    /// looked at.
    fn look_in(&mut self, top: &OwnedFd) -> bool {
        let Ok(drive) = fstat(top).map(|it| it.st_dev) else {
            return false;
        };
        let mut all = true;
        let mut seen = 0;
        let mut next = vec![PathBuf::new()];
        while let Some(path) = next.pop() {
            let name = if path.as_os_str().is_empty() {
                Path::new(".")
            } else {
                &path
            };
            let folder = openat(top, name, FOLDER, Mode::empty());
            // Another drive, or one that cannot be opened.
            let Some(folder) = folder
                .ok()
                .filter(|it| fstat(it).is_ok_and(|stat| stat.st_dev == drive))
            else {
                all = false;
                continue;
            };
            let Ok(entries) = Dir::read_from(&folder) else {
                all = false;
                continue;
            };
            let mut inside = Inside::default();
            for entry in entries {
                let Ok(entry) = entry else {
                    all = false;
                    break;
                };
                let name = entry.file_name().to_bytes();
                if name == b"." || name == b".." {
                    continue;
                }
                seen += 1;
                if seen > ENTRIES {
                    return false;
                }
                let kind = match entry.file_type() {
                    FileType::Unknown => {
                        let stat = statat(&folder, entry.file_name(), AtFlags::SYMLINK_NOFOLLOW);
                        stat.map_or(FileType::Unknown, |it| FileType::from_raw_mode(it.st_mode))
                    }
                    kind => kind,
                };
                let path = path.join(OsStr::from_bytes(name));
                if inside.note(name, kind) && kind == FileType::Directory {
                    next.push(path);
                }
            }
            if path.as_os_str().is_empty() {
                // Its own `.git` file.
                continue;
            }
            let bytes = path.as_os_str().as_bytes().to_vec();
            match inside.what(&folder) {
                What::Nothing => {}
                What::Repository => self.repositories.push(bytes),
                What::Worktree => self.worktrees.push(bytes),
            }
            if inside.is_bare() {
                // Git's own files.
                next.retain(|it| it.parent() != Some(&path));
            }
        }
        self.repositories.sort();
        self.worktrees.sort();
        all
    }
}

enum What {
    Nothing,
    Repository,
    Worktree,
}

/// What tells a repository, of the things in one folder.
#[derive(Default)]
struct Inside {
    git: Option<FileType>,
    head: bool,
    objects: bool,
    refs: bool,
}

impl Inside {
    /// Returns whether to look into it if it is a folder.
    fn note(&mut self, name: &[u8], kind: FileType) -> bool {
        if name.eq_ignore_ascii_case(b".git") {
            self.git = Some(kind);
            return false;
        }
        self.head |= name == b"HEAD" && kind == FileType::RegularFile;
        self.objects |= name == b"objects" && kind == FileType::Directory;
        self.refs |= name == b"refs" && kind == FileType::Directory;
        true
    }

    fn is_bare(&self) -> bool {
        self.head && self.objects && self.refs
    }

    fn what(&self, folder: &OwnedFd) -> What {
        let of = |worktrees: &str| {
            if has_anything(folder, worktrees) {
                What::Worktree
            } else {
                What::Repository
            }
        };
        match self.git {
            Some(FileType::Directory) => of(".git/worktrees"),
            Some(FileType::RegularFile) => {
                // Where the record is, for a worktree. Where the whole
                // repository is, for a submodule.
                if names_a_record(folder) {
                    What::Worktree
                } else {
                    What::Repository
                }
            }
            Some(_) => What::Repository,
            None if self.is_bare() => of("worktrees"),
            None => What::Nothing,
        }
    }
}

/// Whether there is nothing in a worktree but its own `.git` file.
fn is_empty(folder: &OwnedFd) -> bool {
    let entries = openat(folder, ".", FOLDER, Mode::empty()).and_then(|it| Dir::read_from(&it));
    entries.is_ok_and(|mut entries| {
        entries.all(|it| {
            it.is_ok_and(|it| matches!(it.file_name().to_bytes(), b"." | b".." | b".git"))
        })
    })
}

fn has_anything(folder: &OwnedFd, path: &str) -> bool {
    let folder = openat(folder, path, FOLDER, Mode::empty());
    let entries = folder.and_then(|it| Dir::read_from(&it));
    entries.is_ok_and(|entries| {
        let mut names = entries.filter_map(Result::ok);
        names.any(|it| !matches!(it.file_name().to_bytes(), b"." | b".."))
    })
}

fn names_a_record(folder: &OwnedFd) -> bool {
    let file = open_git_file(folder).ok();
    let line = file.and_then(|it| line_of(it.into()));
    let Some(target) = line.as_deref().and_then(|it| it.strip_prefix("gitdir: ")) else {
        return false;
    };
    let here = path_of(folder).unwrap_or_default();
    // Only the record of a worktree has this file.
    let file = clean(&here.join(target)).join("gitdir");
    file.symlink_metadata().is_ok()
}

/// Those of `files` that are the same in both checkouts.
fn copied_files(main: &Path, folder: &OwnedFd, files: &[String]) -> HashSet<Vec<u8>> {
    let (Ok(main), Ok(folder)) = (Root::open(main), Root::of(folder)) else {
        return HashSet::new();
    };
    let read = |from: &Root, name: &str| from.open_file(name).ok()?.bytes(COPIED).ok()?;
    let same = files.iter().filter(|name| {
        let there = read(&folder, name);
        there.is_some() && there == read(&main, name)
    });
    same.map(|name| name.as_bytes().to_vec()).collect()
}

/// Puts a report together, and its digest at the same time.
struct Writer<'a> {
    folder: &'a OwnedFd,
    groups: Vec<Group>,
    seal: Seal,
    copied: HashSet<Vec<u8>>,
    /// How much text may still be added.
    room: usize,
}

impl<'a> Writer<'a> {
    fn new(folder: &'a OwnedFd) -> Self {
        Self {
            folder,
            groups: Vec::new(),
            seal: Seal(Sha256::new()),
            copied: HashSet::new(),
            room: TEXT,
        }
    }

    fn begin(&mut self, kind: Kind, count: usize, checked: bool) {
        self.seal
            .add(format!("{kind:?} {count} {checked}").as_bytes());
    }

    fn files(&mut self, kind: Kind, (paths, checked): Found) {
        self.begin(kind, paths.len(), checked);
        let mut items = Vec::new();
        for path in &paths {
            self.seal.add_file(self.folder, path);
            let copied = self.copied.contains(path);
            self.seal.add(&[u8::from(copied)]);
            let text = String::from_utf8_lossy(path).into_owned();
            self.name(&mut items, text, copied);
        }
        self.push(kind, checked, paths.len(), items);
    }

    fn texts(&mut self, kind: Kind, (texts, count, checked): Texts) {
        self.begin(kind, count, checked);
        let mut items = Vec::new();
        for text in texts {
            self.seal.add(text.as_bytes());
            self.name(&mut items, text, false);
        }
        self.push(kind, checked, count, items);
    }

    fn name(&mut self, items: &mut Vec<Item>, text: String, copied: bool) {
        if items.len() < NAMED && text.len() <= self.room {
            self.room -= text.len();
            items.push(Item { text, copied });
        }
    }

    fn push(&mut self, kind: Kind, checked: bool, count: usize, items: Vec<Item>) {
        if count > 0 || !checked {
            self.groups.push(Group {
                kind,
                checked,
                count,
                items,
            });
        }
    }

    fn done(self) -> (Vec<Group>, [u8; 32]) {
        (self.groups, self.seal.0.finalize().into())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn filters_are_turned_off_and_told() {
        let off = |names: &[&str]| {
            let names: Vec<_> = names.iter().map(|it| (*it).to_owned()).collect();
            quiet(&names)
        };
        let none = off(&["core.bare", "filter.odd", "user.name"]).expect("all have names");
        assert_eq!(none, HONEST);
        assert!(!has_filters(&none));
        let some = off(&["core.bare", "filter.lfs.required", "filter.lfs.clean"]);
        let some = some.expect("all have names");
        assert!(has_filters(&some));
        assert_eq!(some.len(), HONEST.len() + 4, "each once: {some:?}");
        assert_eq!(off(&["filter.a=b.clean"]), None);
    }
}
