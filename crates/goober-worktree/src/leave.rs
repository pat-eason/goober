//! What git keeps about a worktree whose folder has gone away.
//!
//! Git's record of a worktree has its HEAD, its index and what git is in the
//! middle of. It keeps the branch from being checked out somewhere else, so it
//! has to go when the folder has gone for good. Two things are done first:
//!
//! - Commits that only this HEAD leads to get a branch. Without one, git deletes
//!   them some weeks after the record.
//! - A record with something in it that is nowhere else stays: a rebase or merge
//!   that is not finished, the repositories of submodules, or a lock that the
//!   user has put on it.
//!
//! A record says in `commondir` which repository it is a part of, and git goes by
//! that. A program that ran in the worktree can have changed it. Then git would
//! look for lost commits in the history of another repository, find none, and a
//! branch for them would be made over there. So nothing is asked and nothing is
//! cleared unless that file leads to the repository that has the record. Only a
//! record that git was stopped over before it wrote the file can go without. Git
//! is asked nothing about that one, and the repository is asked about the commit
//! that its HEAD names.
//!
//! `git worktree remove` clears one record and no other. But it goes by the
//! path, and it deletes a folder that it finds there, with the ignored files in
//! it. Somebody can put the folder back at just that moment. So the record gets
//! another path before, where nothing is and nobody would put anything.

use std::fs::File;
use std::io::{ErrorKind, Write};
use std::path::{Path, PathBuf};

use rustix::fs::{Mode, OFlags, openat, renameat};

use crate::error::{Refused, cannot_write};
use crate::git::{About, Git, Takes};
use crate::linked::is_missing;
use crate::place::open_stored;
use crate::record::{find_record, first_line, is_unfinished, shares_with};
use crate::report::operations;
use crate::repository::{Repository, UNREADABLE, is_id};

/// What became of the record of a worktree.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Cleared {
    /// It is gone, or there was none.
    Gone,
    /// Something is in it that is nowhere else.
    Kept,
}

/// A branch for commits that would have been lost.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Rescued {
    /// Without `refs/heads/`.
    pub branch: String,
    commit: String,
    /// It was not there before.
    made: bool,
}

const NOT_RESCUED: Refused = Refused::new(
    "commits_not_kept",
    "some commits are on no branch, and git could not make one for them; make a branch from the \
     HEAD of this worktree first",
);

const NOT_CLEARED: Refused = Refused::new(
    "record_not_cleared",
    "git could not clear its record of this worktree",
);

/// How many branches for one worktree are tried.
const TRIES: u32 = 100;

/// A path beside `path` that nobody puts anything at.
pub(crate) fn beside(path: &Path, what: &str) -> PathBuf {
    let name = path.file_name().unwrap_or_default().to_string_lossy();
    path.with_file_name(format!(".goober-{what}-{name}"))
}

/// Where a record says its folder is while it is being cleared.
pub(crate) fn nowhere(path: &Path) -> PathBuf {
    beside(path, "gone")
}

impl Repository {
    /// The record of a worktree, for looking at what it has. Its folder can be
    /// gone.
    pub(crate) fn about_record<'a>(&'a self, git_dir: &'a Path) -> About<'a> {
        About::Pinned {
            git_dir,
            work_tree: &self.top,
        }
    }
}

impl Git {
    /// Make a branch called `branch`, or like it, when the HEAD in `git_dir` has
    /// commits that nothing else leads to.
    pub async fn rescue(
        &self,
        repository: &Repository,
        git_dir: &Path,
        branch: &str,
    ) -> Result<Option<Rescued>, Refused> {
        check_shared(&repository.common_dir, git_dir)?;
        let (about, commit) = if has_barely_begun(git_dir) {
            // The repository knows its commits without this record.
            match early_head(git_dir) {
                Some(head) if is_id(&head) => (repository.about(), head),
                Some(head) if !head.starts_with("ref: ") => return Err(NOT_RESCUED),
                _ => return Ok(None),
            }
        } else {
            let about = repository.about_record(git_dir);
            let Ok(head) = self.head(about).await else {
                // Git was stopped before it had written the HEAD of a new
                // worktree. Nobody can have made a commit there.
                return if is_unfinished(git_dir) {
                    Ok(None)
                } else {
                    Err(NOT_RESCUED)
                };
            };
            let Some(commit) = head.commit.filter(|_| head.branch.is_none()) else {
                return Ok(None);
            };
            (about, commit)
        };
        if self.count_only(about, &commit, None).await == Ok(0) {
            return Ok(None);
        }
        for number in 1..=TRIES {
            let branch = match number {
                1 => branch.to_owned(),
                _ => format!("{branch}-{number}"),
            };
            let name = format!("refs/heads/{branch}");
            // With nothing as the old value the branch must not exist.
            let make = ["update-ref", "--no-deref", &name, &commit, ""];
            let answer = self.ask(about, Takes::Look, &make, Vec::new()).await?;
            match self.branch(repository, &branch).await? {
                Some(there) if there.commit == commit => {
                    let made = answer.worked();
                    return Ok(Some(Rescued {
                        branch,
                        commit,
                        made,
                    }));
                }
                // From an earlier time. The next name may be free.
                Some(_) => {}
                // Another one would not work either, for example because there is
                // a branch called `goober`.
                None => break,
            }
        }
        Err(NOT_RESCUED)
    }

    /// Take a branch back that [`Git::rescue`] has just made.
    pub async fn take_back_rescue(&self, repository: &Repository, rescued: &Rescued) {
        if rescued.made {
            self.delete_branch_at(repository, &rescued.branch, &rescued.commit)
                .await;
        }
    }

    /// Clear git's record of the worktree at `path`, whose folder has gone away.
    /// The records of others are not touched, also when their folders are gone.
    /// Commits that only it leads to get a branch called `rescue`.
    pub async fn clear_record(
        &self,
        repository: &Repository,
        path: &Path,
        rescue: &str,
    ) -> Result<(Cleared, Option<Rescued>), Refused> {
        let nowhere = nowhere(path);
        let mut rescued = None;
        let (common_dir, first) = (repository.common_dir.clone(), path.to_owned());
        let looked = tokio::task::spawn_blocking(move || has_record(&common_dir, &first));
        if !looked.await.unwrap_or(Err(NOT_CLEARED))? {
            return Ok((Cleared::Gone, None));
        }
        // Both, because an engine may have ended in between.
        for at in [path, &nowhere] {
            let (common_dir, there) = (repository.common_dir.clone(), at.to_owned());
            let away = nowhere.clone();
            let looked = tokio::task::spawn_blocking(move || {
                let Some(record) = find_record(&common_dir, &there)? else {
                    return Ok(None);
                };
                let is_free =
                    |path: &Path| path.symlink_metadata().is_err_and(|it| is_missing(&it));
                // The folder is there, or came back.
                let in_use = !is_free(&there.join(".git")) || !is_free(&away);
                let keep = in_use || holds_more(&record.git_dir, record.unfinished);
                Ok(Some((record, keep)))
            });
            let Some((record, keep)) = looked.await.unwrap_or(Err(NOT_CLEARED))? else {
                continue;
            };
            if keep {
                return Ok((Cleared::Kept, rescued));
            }
            let made = self.rescue(repository, &record.git_dir, rescue).await?;
            rescued = made.or(rescued);
            let (git_dir, away) = (record.git_dir.clone(), nowhere.clone());
            let pointed = tokio::task::spawn_blocking(move || point(&git_dir, &away));
            pointed.await.unwrap_or(Err(NOT_CLEARED))?;
            let nowhere = nowhere.to_str().ok_or(NOT_CLEARED)?;
            if record.unfinished {
                // Git put a lock on it while it made the worktree.
                let unlock = ["worktree", "unlock", nowhere];
                let about = repository.about();
                self.ask(about, Takes::Look, &unlock, Vec::new()).await?;
            }
            let remove = ["worktree", "remove", nowhere];
            let asked = self.ask(repository.about(), Takes::Look, &remove, Vec::new());
            if !asked.await?.worked() {
                return Err(NOT_CLEARED);
            }
        }
        Ok((Cleared::Gone, rescued))
    }

    /// The id of the last commit on a branch. None when there is no such branch.
    pub async fn commit_of(
        &self,
        repository: &Repository,
        branch: &str,
    ) -> Result<Option<String>, Refused> {
        Ok(self.branch(repository, branch).await?.map(|it| it.commit))
    }

    /// What the branch `branch` is at, and whether it is checked out.
    pub(crate) async fn branch(
        &self,
        repository: &Repository,
        branch: &str,
    ) -> Result<Option<Branch>, Refused> {
        let name = format!("refs/heads/{branch}");
        let format = "--format=%(refname) %(objectname) %(worktreepath)";
        let question = ["for-each-ref", format, &name];
        let asked = self.ask(repository.about(), Takes::Look, &question, Vec::new());
        let answer = asked.await?;
        if !answer.worked() {
            return Err(UNREADABLE);
        }
        let text = String::from_utf8_lossy(&answer.output).into_owned();
        let found = text.lines().find_map(|line| {
            let mut parts = line.splitn(3, ' ');
            if parts.next()? != name {
                return None;
            }
            let commit = parts.next().filter(|it| is_id(it))?.to_owned();
            let checked_out = parts.next().is_some_and(|it| !it.is_empty());
            Some(Branch {
                commit,
                checked_out,
            })
        });
        Ok(found)
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Branch {
    pub(crate) commit: String,
    /// Git has a record of a worktree that it is checked out in.
    pub(crate) checked_out: bool,
}

/// Whether git has a record of the worktree at `path`, also when somebody was in
/// the middle of clearing it. Refused when there is one that leads to another
/// repository, because nobody can say whose it is.
pub fn has_record(common_dir: &Path, path: &Path) -> Result<bool, Refused> {
    let mut found = false;
    for at in [path, &nowhere(path)] {
        if let Some(record) = find_record(common_dir, at)? {
            check_shared(common_dir, &record.git_dir)?;
            found = true;
        }
    }
    Ok(found)
}

/// Check that git takes the record in `git_dir` for a part of this repository,
/// or that it [has barely begun](has_barely_begun).
pub(crate) fn check_shared(common_dir: &Path, git_dir: &Path) -> Result<(), Refused> {
    if shares_with(git_dir, common_dir) || has_barely_begun(git_dir) {
        Ok(())
    } else {
        Err(UNREADABLE)
    }
}

/// Git was stopped before it had written which repository the record is a part
/// of. It comes to that before there is anything to work with. But a program can
/// make a record look like this later, and it can add what git needs to take the
/// record for a repository of its own. So git is asked nothing about it, and
/// whoever wants to know what is in the worktree has to be told that nobody
/// looked.
pub(crate) fn has_barely_begun(git_dir: &Path) -> bool {
    let shared = git_dir.join("commondir").symlink_metadata();
    is_unfinished(git_dir) && shared.is_err_and(|it| it.kind() == ErrorKind::NotFound)
}

/// What is checked out, by the HEAD of a record that has barely begun. None when
/// git had not come to that. Older versions write zeros first.
pub(crate) fn early_head(git_dir: &Path) -> Option<String> {
    let head = git_dir.join("HEAD");
    if head.symlink_metadata().is_err_and(|it| is_missing(&it)) {
        return None;
    }
    let head = first_line(&head).unwrap_or_default();
    let is_nothing = is_id(&head) && head.bytes().all(|it| it == b'0');
    (!is_nothing).then_some(head)
}

/// Whether a record has something in it that is nowhere else.
fn holds_more(git_dir: &Path, unfinished: bool) -> bool {
    let (found, _, known) = operations(git_dir);
    let has = |name: &str| match std::fs::read_dir(git_dir.join(name)) {
        Ok(mut entries) => entries.next().is_some(),
        Err(err) => !is_missing(&err),
    };
    let locked = git_dir.join("locked").symlink_metadata().is_ok() && !unfinished;
    !found.is_empty() || !known || locked || has("modules") || has("refs/worktree")
}

/// Write into a record that its folder is at `path`. `git worktree repair` does
/// the same, but only for a folder that is there.
pub(crate) fn point(git_dir: &Path, path: &Path) -> Result<(), Refused> {
    let path = path.join(".git");
    let line = format!("{}\n", path.to_str().ok_or(NOT_CLEARED)?);
    let record = open_stored(git_dir).ok_or(NOT_CLEARED)?;
    let flags = OFlags::WRONLY
        | OFlags::CREATE
        | OFlags::TRUNC
        | OFlags::NOFOLLOW
        | OFlags::NONBLOCK
        | OFlags::CLOEXEC;
    let new = "gitdir.goober";
    // As git makes it.
    let mode = Mode::RUSR | Mode::WUSR | Mode::RGRP | Mode::ROTH;
    let file = openat(&record, new, flags, mode).map_err(cannot_write)?;
    let mut file = File::from(file);
    file.write_all(line.as_bytes()).map_err(|_| NOT_CLEARED)?;
    file.sync_all().map_err(|_| NOT_CLEARED)?;
    renameat(&record, new, &record, "gitdir").map_err(cannot_write)
}
