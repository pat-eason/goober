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
//! After each step an engine can end. The next attempt finds the record of the
//! folder beside it and goes on from there.

use std::path::{Path, PathBuf};

use rustix::fs::{AtFlags, renameat, unlinkat};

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
            let is_its_own = record
                .git_dir
                .file_name()
                .is_some_and(|it| *it == *loose.record);
            if is_its_own && !record.unfinished {
                return finish(repository, record.git_dir, &loose.path).await;
            }
            let rescue = format!("{}-rescued", loose.record);
            self.clear_record(repository, &gone, &rescue).await?;
        }
        if record_at(repository, &loose.path).await?.is_some() {
            return Err(UNAVAILABLE);
        }

        let spare = beside(&loose.path, "attach");
        let git_dir = self.empty_worktree(repository, loose, &spare, head).await?;
        let about = About::Pinned {
            git_dir: &git_dir,
            work_tree: &loose.path,
        };
        let fill = ["read-tree", "HEAD"];
        let filled = self.ask(about, Takes::Work, &fill, Vec::new()).await?;
        if !filled.worked() {
            return Err(filled.failure(UNAVAILABLE));
        }
        let name = git_dir.file_name().and_then(|it| it.to_str());
        let name = name.ok_or(UNAVAILABLE)?.to_owned();
        swap_git_file(repository, loose, &spare, &name)?;
        finish(repository, git_dir, &loose.path).await
    }

    /// The record of a worktree at `spare` with nothing in it, from an earlier
    /// attempt or a new one.
    async fn empty_worktree(
        &self,
        repository: &Repository,
        loose: &Loose,
        spare: &Path,
        head: &Head,
    ) -> Result<PathBuf, Refused> {
        if let Some(record) = record_at(repository, spare).await? {
            let name = record.git_dir.file_name();
            let has_file = spare.join(".git").symlink_metadata().is_ok()
                || name.is_some_and(|it| *it == *loose.record);
            if has_file && !record.unfinished {
                return Ok(record.git_dir);
            }
            let rescue = format!("{}-rescued", loose.record);
            self.clear_record(repository, spare, &rescue).await?;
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
}

async fn record_at(repository: &Repository, path: &Path) -> Result<Option<Record>, Refused> {
    let (common_dir, path) = (repository.common_dir.clone(), path.to_owned());
    let found = tokio::task::spawn_blocking(move || find_record(&common_dir, &path));
    found.await.unwrap_or(Err(UNAVAILABLE))
}

/// Put the `.git` file of the empty worktree at `spare` into the folder, and
/// remove `spare`, which has nothing else in it.
fn swap_git_file(
    repository: &Repository,
    loose: &Loose,
    spare: &Path,
    record: &str,
) -> Result<(), Refused> {
    let now = || record_named_in(&loose.folder, &repository.common_dir, &loose.path);
    if now().as_deref() != Some(record) {
        let spare = open_stored(spare).ok_or(UNAVAILABLE)?;
        // Nobody has made a repository of their own there meanwhile.
        if now().as_deref() != Some(loose.record.as_str()) {
            return Err(UNAVAILABLE);
        }
        renameat(&spare, ".git", &loose.folder, ".git").map_err(|_| UNAVAILABLE)?;
    }
    if let Some(around) = spare.parent().and_then(open_stored) {
        let name = spare.file_name().unwrap_or_default();
        // The system removes it only when it is empty.
        let _ = unlinkat(&around, name, AtFlags::REMOVEDIR);
    }
    Ok(())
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
