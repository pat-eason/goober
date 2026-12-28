//! Where a new worktree goes: `<root>/<folder>/<name>`.
//!
//! Git can only be given a path, and a path can start to mean something else
//! between the look at it and its use. So Goober makes the directory itself,
//! step by step from one open directory to the next, following no link. Making
//! it fails when there is anything of that name. From then on Goober has the
//! directory and not only its path: after git is done it checks that the path
//! still leads there, and what it copies goes in through the open directory.

use std::os::fd::OwnedFd;
use std::path::{Path, PathBuf};

use rustix::fs::{
    AtFlags, CWD, FileType, Mode, OFlags, RenameFlags, fstat, getpath, mkdirat, open, openat,
    renameat_with, statat, unlinkat,
};
use rustix::io::Errno;

use crate::error::{Refused, cannot_write};

pub(crate) use goober_files::open::{DIRECTORY, NO_LINKS, id};
use goober_files::open::{leads_to, open_folder};

/// Nobody else may look into what Goober makes.
pub(crate) const PRIVATE: Mode = Mode::RWXU;

/// The one path that macOS gives for a directory: without links, and spelled
/// the way the drive spells it. None when there is no such directory, or its
/// path is not text.
pub fn real_path(path: &Path) -> Option<PathBuf> {
    let flags = DIRECTORY.difference(OFlags::NOFOLLOW);
    path_of(&open(path, flags, Mode::empty()).ok()?)
}

/// Open a directory by the path that is stored for it. None when it is gone, and
/// when there is a link anywhere on the way: a stored path has none.
pub fn open_stored(path: &Path) -> Option<OwnedFd> {
    open_folder(path).ok()
}

/// Where an open directory is now.
pub(crate) fn path_of(directory: &OwnedFd) -> Option<PathBuf> {
    let path = getpath(directory).ok()?;
    path.into_string().ok().map(PathBuf::from)
}

/// A place that was free when it was looked at.
#[derive(Debug, Clone)]
pub struct Place {
    /// As the drive spells it, also when it is not there yet.
    root: PathBuf,
    folder: String,
    name: String,
}

const EXISTS: Refused = Refused::new(
    "path_exists",
    "there already is a folder with this name where the workspace would go",
);
const CHANGED: Refused = Refused::new(
    "workspace_root_changed",
    "the folder for workspaces has a link in it, or was moved or replaced",
);

impl Place {
    /// Changes nothing. `folder` and `name` come from [`crate::folder_name`].
    pub fn find(root: &Path, folder: &str, name: &str) -> Result<Self, Refused> {
        let (there, missing) = existing(root)?;
        let root = missing.iter().rev().fold(there, |path, it| path.join(it));
        if root
            .to_str()
            .is_none_or(|it| it.contains(char::is_whitespace))
        {
            return Err(Refused::new(
                "workspace_root_invalid",
                "the folder for workspaces leads to a path with a space in it, which some \
                 developer tools cannot handle",
            ));
        }
        let place = Self {
            root,
            folder: folder.to_owned(),
            name: name.to_owned(),
        };
        let parent = place.root.join(&place.folder);
        match parent.symlink_metadata() {
            Ok(found) if !found.is_dir() => return Err(CHANGED),
            // There, but with capital letters in its name.
            Ok(_) if real_path(&parent).as_ref() != Some(&parent) => return Err(CHANGED),
            _ => {}
        }
        match place.path().symlink_metadata() {
            Ok(_) => Err(EXISTS),
            Err(_) => Ok(place),
        }
    }

    pub fn path(&self) -> PathBuf {
        self.root.join(&self.folder).join(&self.name)
    }

    /// The place that a worktree was made in, now that its folder is gone.
    /// `path` is what [`Place::path`] said then.
    pub fn again(path: &Path) -> Result<Self, Refused> {
        let name = |path: &Path| path.file_name()?.to_str().map(str::to_owned);
        let parts = || {
            let parent = path.parent()?;
            Some((parent.parent()?, name(parent)?, name(path)?))
        };
        let (root, folder, name) = parts().ok_or(CHANGED)?;
        let place = Self::find(root, &folder, &name)?;
        // A link, or capital letters, anywhere above it.
        if place.path() != path {
            return Err(CHANGED);
        }
        Ok(place)
    }

    /// Remove the directory at `path` if it is one that [`Place::make`] can have
    /// made just before Goober was stopped: private to the user, with nothing in
    /// it, and through no link. The system refuses to remove one with anything in
    /// it. Returns whether nothing is there now.
    pub fn clear_unused(path: &Path) -> bool {
        let (Some(parent), Some(name)) = (path.parent(), path.file_name()) else {
            return false;
        };
        let Ok(parent) = open(parent, NO_LINKS, Mode::empty()) else {
            return false;
        };
        let itself = AtFlags::SYMLINK_NOFOLLOW;
        let is_ours = match statat(&parent, name, itself) {
            Err(err) => return err == Errno::NOENT,
            Ok(it) => {
                FileType::from_raw_mode(it.st_mode) == FileType::Directory
                    && it.st_uid == rustix::process::geteuid().as_raw()
                    && Mode::from_raw_mode(it.st_mode) == PRIVATE
            }
        };
        is_ours && unlinkat(&parent, name, AtFlags::REMOVEDIR).is_ok()
    }

    /// Make the directory, and those above it that are missing.
    pub(crate) fn make(&self) -> Result<Directory, Refused> {
        let (root, parent, made_parent) = self.parent()?;
        mkdirat(&parent, &self.name, PRIVATE).map_err(|err| match err {
            Errno::EXIST => EXISTS,
            _ => cannot_write(err),
        })?;
        let directory = openat(&parent, &self.name, DIRECTORY, Mode::empty());
        let directory = directory.map_err(|_| CHANGED)?;
        let stat = fstat(&directory).map_err(|_| CHANGED)?;
        Ok(Directory {
            path: self.path(),
            place: self.clone(),
            root: made_parent.then_some(root),
            parent,
            id: id(&stat),
        })
    }

    /// Move `item` to here, if it is the one that the drive knows by the number
    /// `wanted`. Nothing is ever replaced.
    pub(crate) fn take_in(&self, item: &Path, wanted: u64) -> Result<(), Refused> {
        let gone = Refused::new(
            "not_in_trash",
            "the folder is not in the Trash any more, or it is another one",
        );
        let failed = |err: Errno| match err {
            Errno::NOENT | Errno::NOTDIR | Errno::LOOP => gone,
            Errno::EXIST | Errno::NOTEMPTY => EXISTS,
            Errno::ACCESS | Errno::PERM => Refused::new(
                "trash_not_allowed",
                "macOS does not let Goober into the Trash; drag the folder back to where it \
                 was, and recover it then",
            ),
            _ => Refused::new(
                "not_restored",
                "the folder could not be moved back; it is still in the Trash",
            ),
        };
        let (_, parent, _) = self.parent()?;
        // Of a link, and not of what it leads to.
        let itself = AtFlags::SYMLINK_NOFOLLOW;
        if statat(CWD, item, itself).map_err(failed)?.st_ino != wanted {
            return Err(gone);
        }
        let only = RenameFlags::NOREPLACE;
        renameat_with(CWD, item, &parent, &self.name, only).map_err(failed)?;
        // Between the two, somebody can have put another one there.
        let moved = statat(&parent, &self.name, itself);
        if !moved.is_ok_and(|it| it.st_ino == wanted) {
            let _ = renameat_with(&parent, &self.name, CWD, item, only);
            return Err(gone);
        }
        Ok(())
    }

    /// Open the directory that it goes into and the one around that, make what
    /// is missing of them, and say whether the first had to be made.
    fn parent(&self) -> Result<(OwnedFd, OwnedFd, bool), Refused> {
        let (there, missing) = existing(&self.root)?;
        let mut root = open(&there, NO_LINKS, Mode::empty()).map_err(|_| CHANGED)?;
        for name in missing.iter().rev() {
            root = step(&root, name)?.0;
        }
        check_private(&root)?;
        let (parent, made_parent) = step(&root, &self.folder)?;
        check_private(&parent)?;
        // Whatever happened to the names above it, this is where it should be.
        if path_of(&parent) != Some(self.root.join(&self.folder)) {
            return Err(CHANGED);
        }
        Ok((root, parent, made_parent))
    }
}

/// How much of a path is there, and the names that are missing, the last one
/// first.
fn existing(path: &Path) -> Result<(PathBuf, Vec<String>), Refused> {
    let mut missing = Vec::new();
    for part in path.ancestors() {
        if let Some(real) = real_path(part) {
            return Ok((real, missing));
        }
        // A file or a link to nowhere. Nothing can be made below it.
        let name = part.file_name().and_then(|it| it.to_str());
        match name {
            Some(name) if part.symlink_metadata().is_err() => missing.push(name.to_owned()),
            _ => return Err(CHANGED),
        }
    }
    Err(CHANGED)
}

/// Go into the directory `name`, and say whether it had to be made.
fn step(directory: &OwnedFd, name: &str) -> Result<(OwnedFd, bool), Refused> {
    let made = match mkdirat(directory, name, PRIVATE) {
        Ok(()) => true,
        Err(Errno::EXIST) => false,
        Err(err) => return Err(cannot_write(err)),
    };
    let next = openat(directory, name, DIRECTORY, Mode::empty());
    Ok((next.map_err(|_| CHANGED)?, made))
}

/// Another user who can write to it could put a link in the place of a
/// workspace.
fn check_private(directory: &OwnedFd) -> Result<(), Refused> {
    let mine = fstat(directory).is_ok_and(|stat| {
        let others = u32::from(Mode::WGRP.union(Mode::WOTH).bits());
        stat.st_uid == rustix::process::geteuid().as_raw() && u32::from(stat.st_mode) & others == 0
    });
    if mine {
        return Ok(());
    }
    Err(Refused::new(
        "workspace_root_unsafe",
        "the folder for workspaces has to belong to you and be writable by nobody else",
    ))
}

/// A directory that was just made, with nothing in it.
#[derive(Debug)]
pub(crate) struct Directory {
    path: PathBuf,
    place: Place,
    /// The directory around the parent, if the parent was made as well.
    root: Option<OwnedFd>,
    parent: OwnedFd,
    id: (i32, u64),
}

impl Directory {
    pub(crate) fn path(&self) -> &Path {
        &self.path
    }

    /// Whether the path still leads to it, and through no link.
    pub(crate) fn is_in_place(&self) -> bool {
        leads_to(&self.path, self.id)
    }

    /// Remove it, if it is still empty. Returns whether it is gone. The system
    /// refuses to remove a directory with anything in it, so nothing of
    /// anybody's can go with it.
    pub(crate) fn take_back(self) -> bool {
        let gone = match unlinkat(&self.parent, &self.place.name, AtFlags::REMOVEDIR) {
            Ok(()) | Err(Errno::NOENT) => true,
            Err(_) => false,
        };
        if let Some(root) = self.root.filter(|_| gone) {
            // Somebody else's workspace may be in there by now. Then it stays.
            let _ = unlinkat(&root, &self.place.folder, AtFlags::REMOVEDIR);
        }
        gone
    }
}

#[cfg(test)]
mod tests {
    use std::fs;
    use std::os::unix::fs::{MetadataExt, PermissionsExt, symlink};

    use super::*;
    use crate::testing::temp_dir;

    #[test]
    fn a_place_is_made_and_taken_back() {
        let (_dir, real) = temp_dir();
        let root = real.join("a/b");
        let place = Place::find(&root, "repo", "one").expect("free");
        assert_eq!(place.path(), root.join("repo/one"));
        assert!(!real.join("a").exists(), "looking changes nothing");

        let made = place.make().expect("makes it");
        assert!(made.is_in_place());
        for path in ["a", "a/b", "a/b/repo", "a/b/repo/one"] {
            let mode = fs::metadata(real.join(path)).expect("is there").mode();
            assert_eq!(mode & 0o777, 0o700, "{path}");
        }
        // Once, however many try.
        assert_eq!(place.make().expect_err("is there").code, "path_exists");
        let found = Place::find(&root, "repo", "one");
        assert_eq!(found.expect_err("is there").code, "path_exists");

        assert!(made.take_back());
        assert!(!root.join("repo").exists() && root.exists());
    }

    #[test]
    fn only_an_unused_directory_is_cleared() {
        let (_dir, real) = temp_dir();
        let place = Place::find(&real, "repo", "one").expect("free");
        let path = place.path();
        assert!(!Place::clear_unused(&path), "nobody can say anything there");
        place.make().expect("makes it");
        assert!(Place::clear_unused(&path));
        assert!(!path.exists() && real.join("repo").exists());
        assert!(Place::clear_unused(&path), "it is gone already");

        // Something is in it.
        place.make().expect("makes it");
        fs::write(path.join(".DS_Store"), "x").expect("write");
        assert!(!Place::clear_unused(&path));
        assert!(path.join(".DS_Store").exists());
        fs::remove_file(path.join(".DS_Store")).expect("remove");

        // Others can look into it, so somebody else has made it.
        fs::set_permissions(&path, fs::Permissions::from_mode(0o755)).expect("set");
        assert!(!Place::clear_unused(&path));
        fs::remove_dir(&path).expect("is still there");

        // A file, and a link to an empty directory.
        fs::write(&path, "").expect("write");
        assert!(!Place::clear_unused(&path));
        fs::remove_file(&path).expect("is still there");
        let away = Place::find(&real, "away", "one").expect("free");
        away.make().expect("makes it");
        symlink(away.path(), &path).expect("link");
        assert!(!Place::clear_unused(&path));
        assert!(path.is_symlink() && away.path().exists());
        // Not through a link either.
        symlink(real.join("away"), real.join("link")).expect("link");
        assert!(!Place::clear_unused(&real.join("link/one")));
        assert!(away.path().exists());
    }

    #[test]
    fn taking_back_removes_nothing_that_has_something_in_it() {
        let (_dir, real) = temp_dir();
        let made = Place::find(&real, "repo", "one").expect("free").make();
        let made = made.expect("makes it");
        fs::write(real.join("repo/one/mine"), "x").expect("write");
        assert!(!made.take_back());
        assert!(real.join("repo/one/mine").exists());

        // The parent has another workspace in it by now.
        let made = Place::find(&real, "two", "one").expect("free").make();
        let made = made.expect("makes it");
        fs::create_dir(real.join("two/other")).expect("create");
        assert!(made.take_back());
        assert!(real.join("two/other").exists() && !real.join("two/one").exists());

        // Taking back goes by the directory, not by its path.
        let made = Place::find(&real, "three", "one").expect("free").make();
        let made = made.expect("makes it");
        fs::rename(real.join("three"), real.join("away")).expect("rename");
        fs::create_dir_all(real.join("three/one")).expect("create");
        assert!(!made.is_in_place());
        assert!(made.take_back());
        assert!(real.join("three/one").exists() && !real.join("away/one").exists());
    }

    #[test]
    fn taking_in_replaces_nothing() {
        let (_dir, real) = temp_dir();
        let item = real.join("trash/one");
        fs::create_dir_all(&item).expect("create");
        fs::write(item.join("mine"), "x").expect("write");
        let inode = fs::metadata(&item).expect("is there").ino();
        let path = real.join("repo/one");
        let place = Place::again(&path).expect("free");
        assert_eq!(place.path(), path);
        // Somebody is faster. A plain move replaces an empty directory.
        fs::create_dir_all(&path).expect("create");
        let refused = place.take_in(&item, inode).expect_err("is there");
        assert_eq!(refused.code, "path_exists");
        assert!(item.join("mine").exists() && !path.join("mine").exists());
        assert_eq!(
            Place::again(&path).expect_err("is there").code,
            "path_exists"
        );

        fs::remove_dir(&path).expect("remove");
        let other = place.take_in(&item, inode + 1).expect_err("another one");
        assert_eq!(other.code, "not_in_trash");
        place.take_in(&item, inode).expect("moves it");
        assert!(path.join("mine").exists() && !item.exists());
        let gone = Place::again(&real.join("repo/two")).expect("free");
        let gone = gone.take_in(&item, inode).expect_err("gone");
        assert_eq!(gone.code, "not_in_trash");
    }

    #[test]
    fn links_are_not_followed() {
        let (_dir, real) = temp_dir();
        let code = |root: &Path| {
            let place = Place::find(root, "repo", "one").and_then(|place| place.make());
            place.expect_err("refused").code
        };
        fs::create_dir_all(real.join("outside/one")).expect("create");
        fs::create_dir(real.join("root")).expect("create");
        // In the place of the repository's folder, also one that leads nowhere.
        symlink(real.join("outside"), real.join("root/repo")).expect("link");
        assert_eq!(code(&real.join("root")), "workspace_root_changed");
        fs::remove_file(real.join("root/repo")).expect("remove");
        symlink(real.join("nowhere"), real.join("root/repo")).expect("link");
        assert_eq!(code(&real.join("root")), "workspace_root_changed");
        fs::remove_file(real.join("root/repo")).expect("remove");
        // In the place of the workspace.
        fs::create_dir(real.join("root/repo")).expect("create");
        symlink(real.join("outside"), real.join("root/repo/one")).expect("link");
        assert_eq!(code(&real.join("root")), "path_exists");
        fs::remove_file(real.join("root/repo/one")).expect("remove");
        // A file and a dangling link further up.
        fs::write(real.join("file"), "x").expect("write");
        assert_eq!(code(&real.join("file/root")), "workspace_root_changed");
        symlink(real.join("nowhere"), real.join("dangling")).expect("link");
        assert_eq!(code(&real.join("dangling/root")), "workspace_root_changed");

        // A link in the root itself is the user's, and is what it leads to.
        symlink(real.join("root"), real.join("link")).expect("link");
        let place = Place::find(&real.join("link"), "repo", "one").expect("free");
        assert_eq!(place.path(), real.join("root/repo/one"));

        // Put there after the look.
        fs::rename(real.join("root"), real.join("moved")).expect("rename");
        symlink(real.join("moved"), real.join("root")).expect("link");
        assert_eq!(
            place.make().expect_err("refused").code,
            "workspace_root_changed"
        );
        fs::remove_file(real.join("root")).expect("remove");
        fs::rename(real.join("moved"), real.join("root")).expect("rename");
        fs::rename(real.join("root/repo"), real.join("moved")).expect("rename");
        symlink(real.join("moved"), real.join("root/repo")).expect("link");
        assert_eq!(
            place.make().expect_err("refused").code,
            "workspace_root_changed"
        );
        assert_eq!(fs::read_dir(real.join("moved")).expect("lists").count(), 0);
    }

    #[test]
    fn others_must_not_write_there() {
        let (_dir, real) = temp_dir();
        let root = real.join("root");
        fs::create_dir(&root).expect("create");
        fs::set_permissions(&root, fs::Permissions::from_mode(0o777)).expect("chmod");
        let place = Place::find(&root, "repo", "one").expect("free");
        assert_eq!(
            place.make().expect_err("refused").code,
            "workspace_root_unsafe"
        );
        assert!(!root.join("repo").exists());
    }

    #[test]
    fn a_root_that_leads_to_a_space() {
        let (_dir, real) = temp_dir();
        fs::create_dir(real.join("two words")).expect("create");
        symlink(real.join("two words"), real.join("link")).expect("link");
        let found = Place::find(&real.join("link"), "repo", "one");
        assert_eq!(found.expect_err("refused").code, "workspace_root_invalid");
    }
}
