//! Making a worktree again of a folder that has come back.
//!
//! When a worktree goes to the Trash, git's record of it goes away. A folder
//! that comes back has all its files, with a `.git` file that names a record
//! that is not there, or that belongs to another worktree by now. It gets a new
//! record, and no file in it but that one is touched:
//!
//! 1. Git makes an empty worktree on the branch in a folder beside it. That is
//!    the new record, with nothing checked out.
//! 2. The index of the record is filled from the last commit. Git then compares
//!    the files with it, so an edit shows up as one. What had been staged is not
//!    staged any more.
//! 3. The `.git` file of the empty worktree takes the place of the old one.
//! 4. The empty folder is removed, and the record is told where its folder is.
//!
//! After each step an engine can end, and git in the middle of one. Before the
//! third step the next attempt takes away what is beside the folder and begins
//! again. After it, the folder has the new file, and only the fourth is left.

use std::path::{Path, PathBuf};
use std::time::Duration;

use rustix::fs::{AtFlags, RenameFlags, renameat, renameat_with, unlinkat};
use tokio::time::sleep;

use crate::error::Refused;
use crate::git::{About, Git, Takes};
use crate::leave::{beside, nowhere, point};
use crate::linked::{Loose, Seen, look_at, record_named_in};
use crate::place::{Place, open_stored};
use crate::record::{Record, find_record};
use crate::report::Head;
use crate::repository::Repository;
use crate::worktree::check_free;

const UNAVAILABLE: Refused = Refused::new(
    "reattach_unavailable",
    "git could not make a worktree of this folder again; move it away and recover the workspace \
     from its branch",
);

/// Move a folder out of the Trash to `path`, where it was. `inode` says which
/// one it is. Nothing is ever replaced. Can wait for a drive.
pub fn put_back(item: &Path, inode: u64, path: &Path) -> Result<(), Refused> {
    Place::again(path)?.take_in(item, inode)
}

impl Git {
    /// Make a worktree of `repository` of the folder again, on the branch or
    /// commit that `head` says.
    pub async fn attach(
        &self,
        repository: &Repository,
        loose: &Loose,
        head: &Head,
    ) -> Result<(), Refused> {
        // Its own record is still there, but was about to be cleared.
        let gone = nowhere(&loose.path);
        if let Some(record) = record_at(repository, &gone).await? {
            if file_name(&record.git_dir)? == loose.record && !record.unfinished {
                return finish(repository, record.git_dir, &loose.path).await;
            }
            let rescue = format!("goober/rescued/{}", loose.record);
            self.clear_record(repository, &gone, &rescue).await?;
        }
        if record_at(repository, &loose.path).await?.is_some() {
            return Err(UNAVAILABLE);
        }

        let spare = beside(&loose.path, "attach");
        if let Some(record) = record_at(repository, &spare).await? {
            // The file is in the folder already, and it got there last. The name
            // alone does not say so: the record before can have had the same.
            let swapped = spare.join(".git").symlink_metadata().is_err();
            if swapped && file_name(&record.git_dir)? == loose.record {
                self.fill_index(&record.git_dir, &loose.path).await?;
                remove_empty(&spare);
                return finish(repository, record.git_dir, &loose.path).await;
            }
        }
        let git_dir = self.empty_worktree(repository, &spare, head).await?;
        self.fill_index(&git_dir, &loose.path).await?;
        swap_git_file(repository, loose, &spare)?;
        remove_empty(&spare);
        finish(repository, git_dir, &loose.path).await
    }

    /// Write the index anew from the last commit. The files are not looked at.
    async fn fill_index(&self, git_dir: &Path, folder: &Path) -> Result<(), Refused> {
        let about = About::Pinned {
            git_dir,
            work_tree: folder,
        };
        let fill = ["read-tree", "HEAD"];
        let filled = self.ask(about, Takes::Work, &fill, Vec::new()).await?;
        if !filled.worked() {
            return Err(filled.failure(UNAVAILABLE));
        }
        Ok(())
    }

    /// Make a worktree at `spare` with nothing in it, and return its record.
    async fn empty_worktree(
        &self,
        repository: &Repository,
        spare: &Path,
        head: &Head,
    ) -> Result<PathBuf, Refused> {
        let mut patience = PATIENCE;
        loop {
            match self.try_empty_worktree(repository, spare, head).await {
                Err(why) => {
                    // The git of an engine that was killed goes on for a moment,
                    // and it can be in the middle of just this.
                    let left = record_at(repository, spare).await?;
                    if left.is_none() || patience.is_zero() {
                        return Err(why);
                    }
                    patience = patience.saturating_sub(PAUSE);
                    sleep(PAUSE).await;
                }
                made => return made,
            }
        }
    }

    async fn try_empty_worktree(
        &self,
        repository: &Repository,
        spare: &Path,
        head: &Head,
    ) -> Result<PathBuf, Refused> {
        if let Some(record) = record_at(repository, spare).await? {
            self.discard(repository, spare, record).await?;
        }
        let path = spare.to_str().ok_or(UNAVAILABLE)?;
        let mut add = vec!["worktree", "add", "--quiet", "--no-checkout"];
        match (&head.branch, &head.commit) {
            (Some(branch), _) => {
                check_free(self.branch(repository, branch).await?)?;
                add.extend([path, branch.as_str()]);
            }
            (None, Some(commit)) => add.extend(["--detach", path, commit.as_str()]),
            (None, None) => return Err(UNAVAILABLE),
        }
        let asked = self.ask(repository.about(), Takes::Work, &add, Vec::new());
        let answer = asked.await?;
        if !answer.worked() {
            return Err(answer.failure(UNAVAILABLE));
        }
        let record = record_at(repository, spare).await?;
        Ok(record.ok_or(UNAVAILABLE)?.git_dir)
    }

    /// Take away the empty worktree of an attempt that did not get to its end.
    /// Nobody knows how much of it there is. Its folder has nothing in it but
    /// the one-line file of git's, which is moved into git's record. With that
    /// in it, git deletes the record.
    async fn discard(
        &self,
        repository: &Repository,
        spare: &Path,
        record: Record,
    ) -> Result<(), Refused> {
        if let (Some(from), Some(to)) = (open_stored(spare), open_stored(&record.git_dir)) {
            let only = RenameFlags::NOREPLACE;
            let _ = renameat_with(&from, ".git", &to, "git-file", only);
        }
        remove_empty(spare);
        // It was on a branch, or on a commit that has one.
        let rescue = format!("goober/rescued/{}", file_name(&record.git_dir)?);
        self.clear_record(repository, spare, &rescue).await?;
        Ok(())
    }
}

/// How long to wait for a git that another engine has started.
const PATIENCE: Duration = Duration::from_secs(3);

const PAUSE: Duration = Duration::from_millis(50);

fn file_name(path: &Path) -> Result<&str, Refused> {
    let name = path.file_name().and_then(|it| it.to_str());
    name.ok_or(UNAVAILABLE)
}

/// The system removes a directory only when it is empty.
fn remove_empty(directory: &Path) {
    if let Some(around) = directory.parent().and_then(open_stored) {
        let name = directory.file_name().unwrap_or_default();
        let _ = unlinkat(&around, name, AtFlags::REMOVEDIR);
    }
}

async fn record_at(repository: &Repository, path: &Path) -> Result<Option<Record>, Refused> {
    let (common_dir, path) = (repository.common_dir.clone(), path.to_owned());
    let found = tokio::task::spawn_blocking(move || find_record(&common_dir, &path));
    found.await.unwrap_or(Err(UNAVAILABLE))
}

/// Put the `.git` file of the empty worktree at `spare` into the folder.
fn swap_git_file(repository: &Repository, loose: &Loose, spare: &Path) -> Result<(), Refused> {
    let spare = open_stored(spare).ok_or(UNAVAILABLE)?;
    // Nobody has made a repository of their own there meanwhile.
    let now = record_named_in(&loose.folder, &repository.common_dir, &loose.path);
    if now.as_deref() != Some(loose.record.as_str()) {
        return Err(UNAVAILABLE);
    }
    renameat(&spare, ".git", &loose.folder, ".git").map_err(|_| UNAVAILABLE)
}

/// Tell the record where its folder is, and check that both agree.
async fn finish(repository: &Repository, git_dir: PathBuf, path: &Path) -> Result<(), Refused> {
    let (common_dir, path) = (repository.common_dir.clone(), path.to_owned());
    let done = tokio::task::spawn_blocking(move || {
        point(&git_dir, &path)?;
        match look_at(&common_dir, &path)? {
            Seen::Linked(_) => Ok(()),
            _ => Err(UNAVAILABLE),
        }
    });
    done.await.unwrap_or(Err(UNAVAILABLE))
}
