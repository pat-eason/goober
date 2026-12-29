//! Which folder a project may use.
//!
//! The client names a folder, and what is stored is the one path that macOS
//! gives for it: absolute, without links, `.`, `..` or a slash at the end, and
//! spelled the way the drive spells it. The folder is opened once, and
//! everything is asked of what was opened, so a name that starts to mean
//! something else in between changes nothing.
//!
//! Two paths are compared by what they lead to, not only by their letters.
//! That catches another spelling on a drive that ignores case, and a folder
//! that was moved and left a link behind.
//!
//! What stays open: somebody can move the folder or put a link in its place
//! after the project was made. So whoever starts something in a stored path
//! has to look again at that moment.

use std::fs::{self, File, Metadata, OpenOptions};
use std::io;
use std::os::unix::fs::{MetadataExt, OpenOptionsExt};
use std::path::{Path, PathBuf};

use goober_protocol::workspace::Limits;
use nix::fcntl::{FcntlArg, fcntl};
use nix::unistd::{Uid, User};

use super::WorkspaceError;

/// A file or directory, whatever it is called.
pub(in crate::services) type FileId = (u64, u64);

pub(in crate::services) fn file_id(found: &Metadata) -> FileId {
    (found.dev(), found.ino())
}

fn refused(code: &'static str, message: &'static str) -> WorkspaceError {
    WorkspaceError::refused(code, message)
}

fn changed() -> WorkspaceError {
    refused("folder_changed", "path: the folder was moved or replaced")
}

/// A folder as it was when it was opened.
#[derive(Debug)]
pub(in crate::services) struct Folder {
    path: String,
    id: FileId,
    /// Every directory from the root of the drive down to and including it.
    line: Vec<FileId>,
}

impl Folder {
    /// Find the folder that `path` leads to.
    pub(in crate::services) fn open(path: &str) -> Result<Self, WorkspaceError> {
        Self::open_with(path, 0)
    }

    /// Find the folder that a stored path stands for. A stored path had no link
    /// in it, so one that has now leads somewhere else.
    pub(in crate::services) fn open_stored(path: &str) -> Result<Self, WorkspaceError> {
        Self::open_with(path, libc::O_NOFOLLOW_ANY).map_err(|err| match err.code() {
            "folder_link_loop" => changed(),
            _ => err,
        })
    }

    fn open_with(path: &str, flags: i32) -> Result<Self, WorkspaceError> {
        if !path.starts_with('/') {
            return Err(refused(
                "folder_not_absolute",
                "path: has to start with a slash",
            ));
        }
        check_characters(path)?;
        let opened = open_directory(Path::new(path), flags).map_err(|err| cannot_open(&err))?;
        let id = opened.metadata().map_err(|err| cannot_open(&err))?;
        let id = file_id(&id);

        let mut real = PathBuf::new();
        fcntl(&opened, FcntlArg::F_GETPATH(&mut real))
            .map_err(|err| cannot_open(&io::Error::from(err)))?;
        let real = real.into_os_string().into_string().map_err(|_| {
            refused(
                "folder_characters",
                "path: leads to a folder whose path is not text",
            )
        })?;
        // A link can lead to a worse name than its own.
        check_characters(&real)?;
        let line = line(Path::new(&real)).map_err(|err| cannot_open(&err))?;
        Ok(Self {
            path: real,
            id,
            line,
        })
    }

    pub(in crate::services) fn path(&self) -> &str {
        &self.path
    }

    pub(in crate::services) fn id(&self) -> FileId {
        self.id
    }

    /// The name of the folder itself.
    pub(in crate::services) fn name(&self) -> &str {
        self.path.rsplit('/').next().unwrap_or_default()
    }

    /// Check that the stored path still leads to this folder, and through no
    /// link. To be done right before it is stored.
    pub(super) fn confirm(&self) -> Result<(), WorkspaceError> {
        let now = open_directory(Path::new(&self.path), libc::O_NOFOLLOW_ANY)
            .and_then(|opened| opened.metadata());
        if now.is_ok_and(|now| file_id(&now) == self.id) {
            return Ok(());
        }
        Err(changed())
    }

    /// How this folder lies to `other`, which may be gone.
    pub(in crate::services) fn relation(&self, other: &Path) -> Option<Relation> {
        if let Some(relation) = overlap(Path::new(&self.path), other) {
            return Some(relation);
        }
        let place = Place::of(other);
        if place.line.contains(&self.id) {
            // Around all that is left of it, which may be the folder itself.
            let same = place.whole && place.line.last() == Some(&self.id);
            return Some(if same {
                Relation::Same
            } else {
                Relation::Around
            });
        }
        let inside = place.whole && place.line.last().is_some_and(|it| self.line.contains(it));
        inside.then_some(Relation::Inside)
    }
}

/// How one directory lies to another.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(in crate::services) enum Relation {
    Same,
    Inside,
    Around,
}

/// How `path` lies to `other`, going by their names. Both have to be spelled in
/// full.
pub(super) fn overlap(path: &Path, other: &Path) -> Option<Relation> {
    // Compares whole names: `/a/bc` is not inside `/a/b`.
    match (path.starts_with(other), other.starts_with(path)) {
        (true, true) => Some(Relation::Same),
        (true, false) => Some(Relation::Inside),
        (false, true) => Some(Relation::Around),
        (false, false) => None,
    }
}

/// As much of a path as exists.
struct Place {
    line: Vec<FileId>,
    /// Whether that is all of it.
    whole: bool,
}

impl Place {
    fn of(path: &Path) -> Self {
        for (missing, parent) in path.ancestors().enumerate() {
            let line = parent.canonicalize().and_then(|parent| line(&parent));
            if let Ok(line) = line {
                return Self {
                    line,
                    whole: missing == 0,
                };
            }
        }
        Self {
            line: Vec::new(),
            whole: false,
        }
    }
}

/// The directories on the way to `path`, from the root down to itself.
fn line(path: &Path) -> io::Result<Vec<FileId>> {
    let mut line: Vec<FileId> = path
        .ancestors()
        .map(|it| fs::metadata(it).map(|found| file_id(&found)))
        .collect::<io::Result<_>>()?;
    line.reverse();
    Ok(line)
}

/// Never waits: opening a pipe that nobody writes to would.
fn open_directory(path: &Path, flags: i32) -> io::Result<File> {
    OpenOptions::new()
        .read(true)
        .custom_flags(libc::O_DIRECTORY | libc::O_NONBLOCK | flags)
        .open(path)
}

fn check_characters(path: &str) -> Result<(), WorkspaceError> {
    if path.len() > Limits::PATH_BYTES {
        return Err(refused(
            "folder_path_too_long",
            "path: longer than macOS allows",
        ));
    }
    // Other programs are told this path, and terminals show it.
    if path.contains(char::is_control) {
        return Err(refused(
            "folder_characters",
            "path: line breaks and control characters are not allowed",
        ));
    }
    Ok(())
}

fn cannot_open(err: &io::Error) -> WorkspaceError {
    match err.raw_os_error() {
        Some(libc::ENOENT) => refused("folder_not_found", "path: there is nothing there"),
        Some(libc::ENOTDIR) => refused("folder_not_a_folder", "path: is not a folder"),
        Some(libc::ELOOP) => refused("folder_link_loop", "path: the links in it lead in a circle"),
        Some(libc::ENAMETOOLONG) => {
            refused("folder_path_too_long", "path: longer than macOS allows")
        }
        _ => refused(
            "folder_not_readable",
            "path: cannot be opened; macOS may have to give permission first",
        ),
    }
}

/// The places that no project may take.
pub(super) struct Ground {
    data_dir: PathBuf,
    homes: Vec<PathBuf>,
}

impl Ground {
    pub(super) fn new(data_dir: &Path) -> Self {
        // Both, because either can be the one that the user means.
        let account = User::from_uid(Uid::effective()).ok().flatten();
        let homes = std::env::var_os("HOME").map(PathBuf::from).into_iter();
        Self {
            data_dir: data_dir.to_owned(),
            homes: homes.chain(account.map(|user| user.dir)).collect(),
        }
    }

    /// `root` is where Goober makes worktrees, `taken` are the paths of all
    /// workspaces there are.
    pub(super) fn check(
        &self,
        folder: &Folder,
        root: Option<&Path>,
        taken: &[String],
    ) -> Result<(), WorkspaceError> {
        let home = self.homes.iter().any(|home| {
            let relation = folder.relation(home);
            matches!(relation, Some(Relation::Same | Relation::Around))
        });
        if home
            || folder.line.len() < 2
            || Path::new(&folder.path).starts_with("/System")
            || folder.relation(&self.data_dir).is_some()
        {
            return Err(refused(
                "folder_reserved",
                "path: cannot be the whole drive, your home folder or anything around it, a part \
                 of macOS, or where Goober keeps its data",
            ));
        }
        match root.and_then(|root| folder.relation(root)) {
            None => {}
            Some(Relation::Inside) => {
                return Err(refused(
                    "folder_in_workspaces_root",
                    "path: is inside the folder where Goober makes its worktrees",
                ));
            }
            Some(Relation::Same | Relation::Around) => {
                return Err(refused(
                    "folder_contains_workspaces_root",
                    "path: contains the folder where Goober makes its worktrees",
                ));
            }
        }
        let relations = taken.iter().map(|path| folder.relation(Path::new(path)));
        clear_of(relations)
    }
}

/// Refuse a folder that lies like this to the workspaces there are.
pub(super) fn clear_of(
    relations: impl IntoIterator<Item = Option<Relation>>,
) -> Result<(), WorkspaceError> {
    match relations.into_iter().flatten().next() {
        None => Ok(()),
        Some(Relation::Same | Relation::Inside) => Err(refused(
            "folder_in_workspace",
            "path: another project, which may be closed, uses this folder or one around it",
        )),
        Some(Relation::Around) => Err(refused(
            "folder_contains_workspace",
            "path: another project, which may be closed, uses a folder inside this one",
        )),
    }
}

#[cfg(test)]
mod tests {
    use std::os::unix::fs::symlink;

    use super::*;

    fn temp_dir() -> (tempfile::TempDir, PathBuf) {
        let dir = tempfile::Builder::new()
            .prefix("gb-")
            .tempdir_in("/tmp")
            .expect("temporary directory");
        let real = dir.path().canonicalize().expect("exists");
        (dir, real)
    }

    fn open(path: &Path) -> Result<Folder, WorkspaceError> {
        Folder::open(path.to_str().expect("text"))
    }

    fn code<T: std::fmt::Debug>(refused: Result<T, WorkspaceError>) -> String {
        refused.expect_err("refused").code().to_owned()
    }

    #[test]
    fn every_spelling_gives_one_path() {
        let (_dir, real) = temp_dir();
        fs::create_dir_all(real.join("App/src")).expect("create");
        symlink(real.join("App"), real.join("link")).expect("link");
        let app = real.join("App");
        for spelling in [
            "App",
            "App/",
            "App//",
            "./App",
            "App/.",
            "App/src/..",
            "link",
            "link/",
            "link/src/..",
        ] {
            let folder = open(&real.join(spelling)).expect("opens");
            assert_eq!(Path::new(folder.path()), app, "{spelling}");
            assert_eq!(folder.name(), "App");
        }
        // Through /tmp, which is a link to /private/tmp.
        let short = Path::new("/tmp").join(real.file_name().expect("a name"));
        let folder = open(&short.join("App")).expect("opens");
        assert_eq!(Path::new(folder.path()), app);
    }

    /// Only on a drive that takes these names for the same, as the one of a
    /// Mac does unless somebody chose otherwise.
    #[test]
    fn the_drive_decides_the_spelling() {
        let (_dir, real) = temp_dir();
        let folder = real.join("Caf\u{e9}");
        fs::create_dir(&folder).expect("create");
        for other in ["caf\u{e9}", "CAF\u{c9}", "Cafe\u{301}"] {
            let Ok(other) = open(&real.join(other)) else {
                continue;
            };
            let opened = open(&folder).expect("opens");
            assert_eq!(other.path(), opened.path());
            assert_eq!(other.relation(&folder), Some(Relation::Same));
        }
    }

    #[test]
    fn what_is_not_a_folder() {
        let (_dir, real) = temp_dir();
        fs::write(real.join("file"), "x").expect("write");
        symlink(real.join("b"), real.join("a")).expect("link");
        symlink(real.join("a"), real.join("b")).expect("link");
        symlink(real.join("gone"), real.join("dangling")).expect("link");
        nix::unistd::mkfifo(&real.join("pipe"), nix::sys::stat::Mode::S_IRWXU).expect("a pipe");
        fs::create_dir(real.join("new\nline")).expect("create");
        symlink(real.join("new\nline"), real.join("to-line")).expect("link");
        for (path, why) in [
            ("missing", "folder_not_found"),
            ("missing/..", "folder_not_found"),
            ("dangling", "folder_not_found"),
            ("file", "folder_not_a_folder"),
            ("file/x", "folder_not_a_folder"),
            ("pipe", "folder_not_a_folder"),
            ("a", "folder_link_loop"),
            ("new\nline", "folder_characters"),
            ("to-line", "folder_characters"),
            ("nul\0", "folder_characters"),
            (&"x".repeat(300), "folder_path_too_long"),
            (&"x/".repeat(600), "folder_path_too_long"),
        ] {
            assert_eq!(code(open(&real.join(path))), why, "{path:?}");
        }
        for relative in ["", "x", "./x", "~", "~/x"] {
            assert_eq!(code(Folder::open(relative)), "folder_not_absolute");
        }
    }

    #[test]
    fn a_folder_that_was_replaced_is_noticed() {
        let (_dir, real) = temp_dir();
        let (chosen, other) = (real.join("chosen"), real.join("other"));
        fs::create_dir_all(chosen.join("sub")).expect("create");
        fs::create_dir_all(other.join("sub")).expect("create");
        let folder = open(&chosen).expect("opens");
        let sub = open(&chosen.join("sub")).expect("opens");
        folder.confirm().expect("nothing changed");

        // A link to somewhere else in its place, and then one to itself.
        fs::rename(&chosen, real.join("moved")).expect("rename");
        symlink(&other, &chosen).expect("link");
        assert_eq!(code(folder.confirm()), "folder_changed");
        assert_eq!(code(sub.confirm()), "folder_changed");
        fs::remove_file(&chosen).expect("remove the link");
        symlink(real.join("moved"), &chosen).expect("link");
        assert_eq!(code(folder.confirm()), "folder_changed");
        assert_eq!(code(sub.confirm()), "folder_changed");
        // Another folder, and nothing at all.
        fs::remove_file(&chosen).expect("remove the link");
        assert_eq!(code(folder.confirm()), "folder_changed");
        fs::create_dir(&chosen).expect("create");
        assert_eq!(code(folder.confirm()), "folder_changed");
    }

    #[test]
    fn relations_go_by_folder_and_not_by_name() {
        let (_dir, real) = temp_dir();
        fs::create_dir_all(real.join("a/b/c")).expect("create");
        fs::create_dir_all(real.join("a/bc")).expect("create");
        let folder = open(&real.join("a/b")).expect("opens");
        for (other, relation) in [
            ("a/b", Some(Relation::Same)),
            ("a", Some(Relation::Inside)),
            ("a/b/c", Some(Relation::Around)),
            ("a/bc", None),
            // Gone, or on a drive that is not there now.
            ("a/b/gone/x", Some(Relation::Around)),
            ("a/gone", None),
            ("gone/b", None),
        ] {
            assert_eq!(folder.relation(&real.join(other)), relation, "{other}");
        }

        // A workspace was moved, and a link left where it had been.
        fs::create_dir(real.join("elsewhere")).expect("create");
        fs::rename(real.join("a/b"), real.join("elsewhere/b")).expect("rename");
        symlink(real.join("elsewhere/b"), real.join("a/b")).expect("link");
        let stored = real.join("a/b");
        for (path, relation) in [
            ("elsewhere/b", Relation::Same),
            ("elsewhere/b/c", Relation::Inside),
            ("elsewhere", Relation::Around),
        ] {
            let folder = open(&real.join(path)).expect("opens");
            assert_eq!(folder.relation(&stored), Some(relation), "{path}");
        }
    }

    #[test]
    fn places_that_are_nobodys_project() {
        let (_dir, real) = temp_dir();
        for made in ["home/code", "data/workspaces/x", "root/repo", "plain"] {
            fs::create_dir_all(real.join(made)).expect("create");
        }
        let mut ground = Ground::new(&real.join("data"));
        assert!(!ground.homes.is_empty());
        ground.homes.push(real.join("home"));
        let root = real.join("root");
        let check = |path: &Path| {
            let folder = Folder::open(path.to_str().expect("text"))?;
            ground.check(&folder, Some(&root), &[])
        };
        for allowed in ["plain", "home/code"] {
            check(&real.join(allowed)).expect("allowed");
        }
        for (path, why) in [
            ("home", "folder_reserved"),
            ("data", "folder_reserved"),
            ("data/workspaces", "folder_reserved"),
            ("data/workspaces/x", "folder_reserved"),
            // Around the home and the data directory.
            ("", "folder_reserved"),
            ("root", "folder_contains_workspaces_root"),
            ("root/repo", "folder_in_workspaces_root"),
        ] {
            assert_eq!(code(check(&real.join(path))), why, "{path}");
        }
        for path in ["/", "/System", "/System/Volumes/Data", "/System/Library"] {
            assert_eq!(code(check(Path::new(path))), "folder_reserved", "{path}");
        }
        // What is around every home.
        let above = ground.homes[0].parent().expect("a parent").to_owned();
        assert_eq!(code(check(&above)), "folder_reserved");
    }
}
