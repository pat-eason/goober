//! The folder of a worktree, and whether it still is the one that was made.
//!
//! A path says little: anybody can have moved the folder away and put another
//! one there. What tells a worktree is that two files name each other. The
//! folder has a `.git` file with the place of git's record, and the record has
//! the place of the folder. Only a folder for which both are right is ever
//! moved.

use std::os::fd::OwnedFd;
use std::path::{Path, PathBuf};

use rustix::fs::{Mode, OFlags, fstat, open, openat};

use crate::error::Refused;
use crate::place::{NO_LINKS, id, open_stored, path_of, real_path};
use crate::record::{clean, find_record, line_of};

/// What is where a worktree was made.
#[derive(Debug)]
pub enum Seen {
    /// Nothing at all.
    Nothing,
    /// The worktree.
    Linked(Linked),
    /// A folder that was a worktree of this repository, and whose record is gone
    /// or belongs to another one now. This is what a folder is that came back
    /// from the Trash.
    Loose(Loose),
    /// Something else.
    Other,
}

/// The folder of a worktree, opened.
#[derive(Debug)]
pub struct Linked {
    path: PathBuf,
    pub(crate) folder: OwnedFd,
    id: (i32, u64),
    /// Git's record of it, with its HEAD and its index.
    pub git_dir: PathBuf,
    /// Git was still filling it, or was stopped while it did.
    pub unfinished: bool,
    /// Somebody has asked git to keep it, with `git worktree lock`.
    pub locked: bool,
}

impl Linked {
    pub fn path(&self) -> &Path {
        &self.path
    }

    /// What the drive knows the folder by, wherever it goes on that drive.
    pub fn inode(&self) -> u64 {
        self.id.1
    }

    /// Whether the path still leads to it, and through no link.
    pub fn is_in_place(&self) -> bool {
        let found = open(&self.path, NO_LINKS, Mode::empty());
        let found = found.and_then(|it| fstat(&it));
        found.is_ok_and(|stat| id(&stat) == self.id)
    }

    /// Where the folder is now. None when the system does not say.
    pub fn now_at(&self) -> Option<PathBuf> {
        path_of(&self.folder)
    }
}

/// See [`Seen::Loose`].
#[derive(Debug)]
pub struct Loose {
    pub(crate) path: PathBuf,
    pub(crate) folder: OwnedFd,
    /// The name of the record that its `.git` file asks for.
    pub(crate) record: String,
}

/// Look at the folder at `path`, which belongs to the repository that has its
/// files in `common_dir`.
pub fn look_at(common_dir: &Path, path: &Path) -> Result<Seen, Refused> {
    match path.symlink_metadata() {
        Ok(_) => {}
        Err(err) if is_missing(&err) => return Ok(Seen::Nothing),
        Err(_) => {
            return Err(Refused::new(
                "workspace_unreadable",
                "the folder of this workspace cannot be read",
            ));
        }
    }
    let Some(folder) = open_stored(path) else {
        return Ok(Seen::Other);
    };
    let Some(name) = record_named_in(&folder, common_dir, path) else {
        return Ok(Seen::Other);
    };
    let record = find_record(common_dir, path)?;
    let record = record.filter(|it| it.git_dir.file_name().is_some_and(|it| *it == *name));
    let Some(record) = record else {
        return Ok(Seen::Loose(Loose {
            path: path.to_owned(),
            folder,
            record: name,
        }));
    };
    let Ok(stat) = fstat(&folder) else {
        return Ok(Seen::Other);
    };
    let lock = record.git_dir.join("locked").symlink_metadata().is_ok();
    Ok(Seen::Linked(Linked {
        path: path.to_owned(),
        id: id(&stat),
        folder,
        git_dir: record.git_dir,
        unfinished: record.unfinished,
        locked: lock && !record.unfinished,
    }))
}

/// The name of the record that the `.git` file in `folder` asks for, if that is
/// one of this repository.
pub(crate) fn record_named_in(folder: &OwnedFd, common_dir: &Path, path: &Path) -> Option<String> {
    let flags = OFlags::RDONLY | OFlags::NOFOLLOW | OFlags::NONBLOCK | OFlags::CLOEXEC;
    let file = openat(folder, ".git", flags, Mode::empty()).ok()?;
    let line = line_of(file.into())?;
    let named = clean(&path.join(line.strip_prefix("gitdir: ")?));
    let worktrees = named.parent()?;
    // Git removes `worktrees` with the last record in it, so look at what is
    // around that.
    let belongs = worktrees.file_name()? == "worktrees"
        && real_path(worktrees.parent()?).as_deref() == Some(common_dir);
    belongs.then(|| named.file_name()?.to_str().map(str::to_owned))?
}

pub(crate) fn is_missing(err: &std::io::Error) -> bool {
    use std::io::ErrorKind::{NotADirectory, NotFound};
    matches!(err.kind(), NotFound | NotADirectory)
}

#[cfg(test)]
mod tests {
    use std::fs;
    use std::os::unix::fs::symlink;

    use super::*;
    use crate::testing::temp_dir;

    #[test]
    fn what_is_the_worktree_and_what_is_not() {
        let (_dir, real) = temp_dir();
        let common = real.join("repo/.git");
        let record = |name: &str, folder: &Path| {
            let dir = common.join("worktrees").join(name);
            fs::create_dir_all(&dir).expect("create");
            fs::write(
                dir.join("gitdir"),
                format!("{}\n", folder.join(".git").display()),
            )
            .expect("write");
            dir
        };
        let folder = |name: &str, git: &str| {
            let folder = real.join(name);
            fs::create_dir_all(&folder).expect("create");
            fs::write(folder.join(".git"), format!("gitdir: {git}\n")).expect("write");
            folder
        };
        let kind = |path: &Path| match look_at(&common, path).expect("looks") {
            Seen::Nothing => "nothing",
            Seen::Linked(it) if it.locked => "locked",
            Seen::Linked(it) if it.unfinished => "unfinished",
            Seen::Linked(it) => {
                assert!(it.is_in_place() && it.now_at().as_deref() == Some(path));
                "linked"
            }
            Seen::Loose(_) => "loose",
            Seen::Other => "other",
        };
        let at = |name: &str| common.join("worktrees").join(name);
        fs::create_dir_all(&common).expect("create");
        assert_eq!(kind(&real.join("gone")), "nothing");

        let one = folder("one", at("one").to_str().expect("text"));
        assert_eq!(kind(&one), "loose", "there is no record at all");
        let made = record("one", &one);
        assert_eq!(kind(&one), "linked");
        fs::write(made.join("locked"), "").expect("write");
        assert_eq!(kind(&one), "locked");
        fs::write(made.join("locked"), "initializing").expect("write");
        assert_eq!(kind(&one), "unfinished");

        // The record was taken over by a worktree somewhere else.
        record("one", &real.join("elsewhere"));
        assert_eq!(kind(&one), "loose");
        // There are a record and a folder, but they mean others.
        record("two", &one);
        assert_eq!(kind(&one), "loose");

        let odd = [
            folder("other-repo", "/elsewhere/.git/worktrees/one"),
            folder("other-place", common.to_str().expect("text")),
            folder("nonsense", ""),
        ];
        for path in odd {
            assert_eq!(kind(&path), "other", "{}", path.display());
        }
        fs::create_dir_all(real.join("clone/.git")).expect("create");
        assert_eq!(kind(&real.join("clone")), "other");
        fs::create_dir(real.join("plain")).expect("create");
        assert_eq!(kind(&real.join("plain")), "other");
        fs::write(real.join("file"), "").expect("write");
        assert_eq!(kind(&real.join("file")), "other");
        assert_eq!(kind(&real.join("file/below")), "nothing");

        // Only the way to it has a link in it.
        let three = folder("in/three", at("three").to_str().expect("text"));
        record("three", &three);
        assert_eq!(kind(&three), "linked");
        symlink(real.join("in"), real.join("link")).expect("link");
        record("three", &real.join("link/three"));
        assert_eq!(kind(&real.join("link/three")), "other");
        symlink(&three, real.join("last")).expect("link");
        assert_eq!(kind(&real.join("last")), "other");
    }

    #[test]
    fn a_folder_that_was_swapped_is_noticed() {
        let (_dir, real) = temp_dir();
        let common = real.join("repo/.git");
        let path = real.join("one");
        let dir = common.join("worktrees/one");
        fs::create_dir_all(&dir).expect("create");
        fs::create_dir(&path).expect("create");
        let git = format!("gitdir: {}\n", dir.display());
        fs::write(path.join(".git"), &git).expect("write");
        fs::write(dir.join("gitdir"), path.join(".git").to_str().expect("x")).expect("write");
        let Seen::Linked(linked) = look_at(&common, &path).expect("looks") else {
            panic!("it is one");
        };
        assert!(linked.is_in_place());
        fs::rename(&path, real.join("away")).expect("rename");
        assert!(!linked.is_in_place());
        assert_eq!(linked.now_at(), Some(real.join("away")));
        // Another one that looks the same.
        fs::create_dir(&path).expect("create");
        fs::write(path.join(".git"), &git).expect("write");
        assert!(!linked.is_in_place());
        fs::remove_file(path.join(".git")).expect("remove");
        fs::remove_dir(&path).expect("remove");
        symlink(real.join("away"), &path).expect("link");
        assert!(!linked.is_in_place(), "by a link is not in place");
    }
}
