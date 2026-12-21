//! A checkout that somebody looks at, and which repository it is one of.
//!
//! Whoever works in a workspace can change what git goes by: the `.git` file,
//! `core.worktree`, and the file in git's own record that says where the shared
//! part of the repository is. With any of them git would show the files or the
//! history of something else. So git never looks for these places here. It is
//! told all of them, except that it reads the last one all the same when it looks
//! for a branch, so that file has to say the right thing. The places come from
//! what Goober has stored:
//!
//! - For a worktree that Goober made, that is the place of its repository. The
//!   folder and git's record of it have to name each other, or nothing is looked
//!   at.
//! - Of the folder of a project nothing but its path is stored. Its repository is
//!   the one that has a `.git` directory in it or in a folder around it, or the
//!   one that has a record with this folder in it.

use std::ffi::OsStr;
use std::fs::Metadata;
use std::os::fd::OwnedFd;
use std::os::unix::ffi::OsStrExt;
use std::os::unix::fs::MetadataExt;
use std::path::{Path, PathBuf};

use goober_files::open::{enter, leads_to, open_git_file};
use goober_files::{Opened, Refused as Unread, Root};
use rustix::fs::{AtFlags, FileType, fstat, readlinkat, statat};
use rustix::process::geteuid;

use crate::error::Refused;
use crate::git::About;
use crate::linked::{Seen, is_missing, look_at};
use crate::place::{id, open_stored, real_path};
use crate::record::{clean, line_of, shares_with};

const GONE: Refused = Refused::new(
    "folder_changed",
    "the folder of the workspace is gone, or was moved or replaced",
);
const NOT_THE_ONE: Refused = Refused::new(
    "workspace_git_changed",
    "the `.git` file of this workspace, or git's record of it, leads to another repository than \
     its own, so nobody can say what has changed in here",
);
const NO_GIT: Refused = Refused::new("diff_unavailable", "this folder is not in a git repository");
const UNSURE: Refused = Refused::new(
    "workspace_git_unknown",
    "Goober cannot be sure which repository this folder belongs to: what is called `.git` in it, \
     or in a folder around it, belongs to somebody else or leads to a repository that does not \
     know this folder",
);

/// The folder of a workspace, opened, and the repository around it.
#[derive(Debug)]
pub struct Checkout {
    path: PathBuf,
    folder: OwnedFd,
    id: (i32, u64),
    /// The top folder of the checkout, which is that of the workspace or one
    /// around it.
    top: PathBuf,
    /// The way from the top to the folder of the workspace, with a slash at its
    /// end. Empty when they are the same.
    below: String,
    git_dir: PathBuf,
    common_dir: PathBuf,
}

/// What has a name in a workspace. No link is followed to find out.
#[derive(Debug)]
pub(crate) enum There {
    /// Nothing, or something that is only behind a link.
    Nothing,
    File(Opened),
    /// A link, with what is in it.
    Link(Vec<u8>),
    Folder {
        is_repository: bool,
    },
}

impl Checkout {
    /// The worktree that Goober has made at `path`, from the repository that has
    /// its files in `common_dir`.
    pub fn of_worktree(common_dir: &Path, path: &Path) -> Result<Self, Refused> {
        // By a path that has no link in it now either.
        open_stored(common_dir).ok_or(Refused::new(
            "repository_missing",
            "the repository of this workspace is not where it was",
        ))?;
        open_stored(path).ok_or(GONE)?;
        match look_at(common_dir, path)? {
            Seen::Linked(linked) => {
                let git_dir = linked.git_dir;
                Self::at(path, path, git_dir, common_dir.to_owned())
            }
            Seen::Nothing => Err(GONE),
            Seen::Loose(_) | Seen::Other => Err(NOT_THE_ONE),
        }
    }

    /// The checkout that a folder is in, if it is in any.
    pub fn of_folder(path: &Path) -> Result<Self, Refused> {
        let drive = path.symlink_metadata().map_err(|_| GONE)?.dev();
        for top in path.ancestors() {
            // Git does not leave the drive either.
            if top.metadata().map_or(true, |it| it.dev() != drive) {
                break;
            }
            let git = top.join(".git");
            let found = match git.symlink_metadata() {
                Ok(found) => found,
                Err(err) if is_missing(&err) => continue,
                Err(_) => return Err(UNSURE),
            };
            let (git_dir, common_dir) = match found.is_dir() {
                true if is_ours(&found) => (git.clone(), git),
                true => return Err(UNSURE),
                false => linked_from(top).ok_or(UNSURE)?,
            };
            return Self::at(path, top, git_dir, common_dir);
        }
        Err(NO_GIT)
    }

    fn at(path: &Path, top: &Path, git_dir: PathBuf, common_dir: PathBuf) -> Result<Self, Refused> {
        let folder = open_stored(path).ok_or(GONE)?;
        let stat = fstat(&folder).map_err(|_| GONE)?;
        let below = path.strip_prefix(top).ok().and_then(Path::to_str);
        let below = match below.ok_or(GONE)? {
            "" => String::new(),
            below => format!("{below}/"),
        };
        let found = Self {
            path: path.to_owned(),
            id: id(&stat),
            folder,
            top: top.to_owned(),
            below,
            git_dir,
            common_dir,
        };
        found.check_shared()?;
        Ok(found)
    }

    pub(crate) fn about(&self) -> About<'_> {
        About::Pinned {
            git_dir: &self.git_dir,
            work_tree: &self.top,
        }
    }

    pub(crate) fn common_dir(&self) -> &Path {
        &self.common_dir
    }

    /// The path that git has for something in the workspace.
    pub(crate) fn for_git(&self, path: &str) -> String {
        format!("{}{path}", self.below)
    }

    /// The path in the workspace of something that git names. None for what is
    /// outside of it.
    pub(crate) fn inside<'a>(&self, path: &'a [u8]) -> Option<&'a [u8]> {
        path.strip_prefix(self.below.as_bytes())
    }

    /// The folder of the workspace, for git. Empty for all of the checkout.
    pub(crate) fn within(&self) -> &str {
        self.below.trim_end_matches('/')
    }

    /// Whose settings are a repository's and not the user's: those of the files
    /// in these folders.
    pub(crate) fn places(&self) -> Vec<PathBuf> {
        let mut places = vec![self.top.clone(), self.common_dir.clone()];
        // The main checkout, for a worktree.
        if self.common_dir.file_name().is_some_and(|it| it == ".git") {
            places.extend(self.common_dir.parent().map(Path::to_owned));
        }
        places
    }

    /// Whether the path still leads to the folder that was opened.
    pub fn is_in_place(&self) -> bool {
        leads_to(&self.path, self.id)
    }

    /// For after an answer: whether it was about this folder and this repository.
    pub(crate) fn check_in_place(&self) -> Result<(), Refused> {
        if !self.is_in_place() {
            return Err(GONE);
        }
        self.check_shared()
    }

    fn check_shared(&self) -> Result<(), Refused> {
        let is_right = shares_with(&self.git_dir, &self.common_dir);
        is_right.then_some(()).ok_or(NOT_THE_ONE)
    }

    pub(crate) fn root(&self) -> Result<Root, Refused> {
        Ok(Root::of(&self.folder)?)
    }

    /// Whether something in the workspace has this name, which is one from git.
    pub(crate) fn has(&self, path: &[u8]) -> bool {
        let path = self.inside(path).map(OsStr::from_bytes);
        path.is_some_and(|path| statat(&self.folder, path, AtFlags::SYMLINK_NOFOLLOW).is_ok())
    }

    /// Whether a folder on the way to this path is a repository of its own.
    pub(crate) fn is_in_nested(&self, path: &str) -> bool {
        let folders = path.match_indices('/').map(|(end, _)| &path[..end]);
        folders.into_iter().any(|folder| {
            let git = format!("{folder}/.git");
            statat(&self.folder, git, AtFlags::SYMLINK_NOFOLLOW).is_ok()
        })
    }

    /// Look at what has this path in the workspace.
    pub(crate) fn find(&self, path: &str) -> Result<There, Refused> {
        match self.root()?.open_file(path) {
            Ok(opened) => Ok(There::File(opened)),
            Err(Unread::NotFound | Unread::NotAFolder) => Ok(There::Nothing),
            // The path is one, and what it leads to is no file.
            Err(Unread::Link | Unread::NotAFile) => match self.look_closer(path) {
                Err(Unread::Link | Unread::NotFound | Unread::NotAFolder) => Ok(There::Nothing),
                found => Ok(found?),
            },
            Err(err) => Err(err.into()),
        }
    }

    fn look_closer(&self, path: &str) -> Result<There, Unread> {
        let (way, name) = path.rsplit_once('/').unwrap_or(("", path));
        let mut directory = None;
        for part in way.split('/').filter(|it| !it.is_empty()) {
            let next = enter(directory.as_ref().unwrap_or(&self.folder), part)?;
            directory = Some(next);
        }
        let directory = directory.as_ref().unwrap_or(&self.folder);
        let itself = AtFlags::SYMLINK_NOFOLLOW;
        let stat = statat(directory, name, itself)?;
        match FileType::from_raw_mode(stat.st_mode) {
            FileType::Symlink => {
                let target = readlinkat(directory, name, Vec::new())?;
                Ok(There::Link(target.into_bytes()))
            }
            FileType::Directory => {
                let folder = enter(directory, name)?;
                Ok(There::Folder {
                    is_repository: statat(&folder, OsStr::new(".git"), itself).is_ok(),
                })
            }
            // It has become one just now.
            FileType::RegularFile => Err(Unread::NotFound),
            _ => Err(Unread::NotAFile),
        }
    }
}

/// Git asks for this too, before it goes by what it has found itself.
fn is_ours(found: &Metadata) -> bool {
    found.uid() == geteuid().as_raw()
}

/// Git's record of a worktree that somebody has made, and the repository it is
/// in. None unless the folder and the record name each other.
fn linked_from(top: &Path) -> Option<(PathBuf, PathBuf)> {
    let folder = open_stored(top)?;
    let line = line_of(open_git_file(&folder).ok()?.into())?;
    let record = clean(&top.join(line.strip_prefix("gitdir: ")?));
    let common_dir = real_path(record.parent()?.parent()?)?;
    if !is_ours(&common_dir.symlink_metadata().ok()?) {
        return None;
    }
    match look_at(&common_dir, top) {
        Ok(Seen::Linked(linked)) => Some((linked.git_dir, common_dir)),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use std::fs;
    use std::os::unix::fs::symlink;

    use super::*;
    use crate::testing::{pipe, temp_dir};

    fn write(path: &Path, text: &str) {
        fs::create_dir_all(path.parent().expect("a parent")).expect("create");
        fs::write(path, text).expect("write");
    }

    /// The record and the folder of a worktree, which name each other.
    fn worktree(common: &Path, folder: &Path) -> PathBuf {
        let record = common.join("worktrees/one");
        write(
            &record.join("gitdir"),
            &format!("{}/.git\n", folder.display()),
        );
        write(&record.join("commondir"), "../..\n");
        write(
            &folder.join(".git"),
            &format!("gitdir: {}\n", record.display()),
        );
        record
    }

    #[test]
    fn a_worktree_and_its_record() {
        let (_dir, real) = temp_dir();
        let (common, folder) = (real.join("shop/.git"), real.join("one"));
        let record = worktree(&common, &folder);
        let look = || Checkout::of_worktree(&common, &folder);
        let found = look().expect("it is one");
        assert_eq!((&found.git_dir, &found.top), (&record, &folder));
        assert_eq!(found.for_git("a/b"), "a/b");
        assert_eq!(
            found.places(),
            [folder.clone(), common.clone(), real.join("shop")]
        );
        assert!(found.is_in_place());

        // Another repository, which has a record of this folder too.
        let other = real.join("other/.git");
        let code = |found: Result<Checkout, Refused>| found.expect_err("refused").code;
        // The record leads to it for what is shared.
        let shared = record.join("commondir");
        let also_right = format!("{}/worktrees/..", common.display());
        write(&shared, &also_right);
        assert_eq!(found.check_in_place(), Ok(()));
        for wrong in ["../../../other/.git\n", "../..\n\n/x", "", ".", "gone"] {
            fs::create_dir_all(&other).expect("create");
            write(&shared, wrong);
            assert_eq!(code(look()), "workspace_git_changed", "{wrong:?}");
            let after = found.check_in_place().expect_err("refused");
            assert_eq!(after.code, "workspace_git_changed", "{wrong:?}");
        }
        fs::remove_file(&shared).expect("remove");
        pipe(&shared);
        assert_eq!(code(look()), "workspace_git_changed");
        fs::remove_file(&shared).expect("remove");
        assert_eq!(code(look()), "workspace_git_changed");
        write(&shared, "../..\n");
        look().expect("it is one again");

        worktree(&other, &folder);
        assert_eq!(code(look()), "workspace_git_changed");
        fs::remove_file(folder.join(".git")).expect("remove");
        assert_eq!(code(look()), "workspace_git_changed");
        fs::create_dir(folder.join(".git")).expect("create");
        assert_eq!(code(look()), "workspace_git_changed");

        fs::rename(&folder, real.join("away")).expect("rename");
        assert_eq!(code(look()), "folder_changed");
        assert!(!found.is_in_place());
        symlink(real.join("away"), &folder).expect("link");
        assert_eq!(code(look()), "folder_changed");
        fs::rename(&common, real.join("moved")).expect("rename");
        symlink(real.join("moved"), &common).expect("link");
        assert_eq!(code(look()), "repository_missing");
    }

    #[test]
    fn the_repository_of_a_folder() {
        let (_dir, real) = temp_dir();
        let code = |path: &Path| Checkout::of_folder(path).expect_err("refused").code;
        let deep = real.join("shop/apps/web");
        fs::create_dir_all(&deep).expect("create");
        assert_eq!(code(&deep), "diff_unavailable");
        assert_eq!(code(&real.join("gone")), "folder_changed");

        let git = real.join("shop/.git");
        write(&git.join("HEAD"), "ref: refs/heads/main\n");
        let found = Checkout::of_folder(&deep).expect("in a checkout");
        assert_eq!((&found.git_dir, &found.common_dir), (&git, &git));
        assert_eq!(found.top, real.join("shop"));
        assert_eq!(found.within(), "apps/web");
        assert_eq!(found.for_git("a/b"), "apps/web/a/b");
        assert_eq!(found.inside(b"apps/web/a"), Some(&b"a"[..]));
        assert_eq!(found.inside(b"apps/website"), None);
        let found = Checkout::of_folder(&real.join("shop")).expect("a checkout");
        assert_eq!(found.within(), "");
        // Git would go by this in a main checkout too.
        write(&git.join("commondir"), "../other\n");
        assert_eq!(code(&deep), "workspace_git_changed");
        fs::remove_file(git.join("commondir")).expect("remove");

        // A worktree of the user's own.
        let one = real.join("one");
        let record = worktree(&git, &one);
        let found = Checkout::of_folder(&one).expect("a worktree");
        assert_eq!((&found.git_dir, &found.common_dir), (&record, &git));
        // Now the file leads to a repository that knows nothing of the folder.
        let other = real.join("other/.git");
        write(&other.join("worktrees/one/gitdir"), "/elsewhere/.git\n");
        let line = format!("gitdir: {}\n", other.join("worktrees/one").display());
        write(&one.join(".git"), &line);
        assert_eq!(code(&one), "workspace_git_unknown");
        write(&one.join(".git"), "gitdir: /\n");
        assert_eq!(code(&one), "workspace_git_unknown");

        fs::remove_file(one.join(".git")).expect("remove");
        symlink(&git, one.join(".git")).expect("link");
        assert_eq!(code(&one), "workspace_git_unknown");
        fs::remove_file(one.join(".git")).expect("remove");
        pipe(&one.join(".git"));
        assert_eq!(code(&one), "workspace_git_unknown");
    }

    #[test]
    fn what_has_a_name() {
        let (_dir, real) = temp_dir();
        let shop = real.join("shop");
        write(&shop.join(".git/HEAD"), "x");
        write(&shop.join("a/file"), "x");
        write(&shop.join("nested/.git/HEAD"), "x");
        write(&real.join("outside/file"), "x");
        symlink("../../outside/file", shop.join("a/link")).expect("link");
        symlink("../outside", shop.join("way")).expect("link");
        pipe(&shop.join("pipe"));
        let found = Checkout::of_folder(&shop).expect("a checkout");
        let kind = |path: &str| match found.find(path) {
            Ok(There::Nothing) => "nothing".to_owned(),
            Ok(There::File(_)) => "file".to_owned(),
            Ok(There::Link(target)) => String::from_utf8(target).expect("text"),
            Ok(There::Folder { is_repository }) => format!("folder {is_repository}"),
            Err(err) => err.code.to_owned(),
        };
        for (path, what) in [
            ("a/file", "file"),
            ("a", "folder false"),
            ("nested", "folder true"),
            ("a/link", "../../outside/file"),
            ("way", "../outside"),
            // Behind a link nothing is a part of the workspace.
            ("way/file", "nothing"),
            ("a/link/x", "nothing"),
            ("gone", "nothing"),
            ("gone/x", "nothing"),
            ("a/file/x", "nothing"),
            ("pipe", "file_not_regular"),
            ("", "file_path_invalid"),
            ("../outside/file", "file_path_invalid"),
            ("a//file", "file_path_invalid"),
            (".git/HEAD", "file_in_git"),
            ("nested/.GIT", "file_in_git"),
        ] {
            assert_eq!(kind(path), what, "{path:?}");
        }
    }
}
