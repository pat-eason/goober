//! The folder a terminal starts in.
//!
//! The folder is opened once. What is asked about it is asked of what was
//! opened, and the program starts in just that, so a name that comes to mean
//! something else in between changes nothing.

use std::fs::{File, OpenOptions};
use std::io;
use std::os::unix::fs::OpenOptionsExt;
use std::path::{Path, PathBuf};

use goober_protocol::workspace::Limits;
use goober_store::{Id, Store};
use nix::fcntl::{FcntlArg, fcntl};

use crate::services::workspace::folders::{FileId, file_id};
use crate::services::workspace::{Rows, WorkspaceError};

/// Where a terminal should start.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Place {
    /// The user's home folder.
    Home,
    /// The folder of the project with this id.
    Project(String),
    /// A folder, and the project that the terminal belongs to, if any.
    Folder {
        path: String,
        project: Option<String>,
    },
    /// The same for one that is known: this one and no other, by the path that the drive
    /// gives for it and by what it is.
    Known {
        path: String,
        folder: FileId,
        project: String,
    },
}

/// A folder that is open.
pub(super) struct Folder {
    /// Absolute and without links, spelled the way the drive spells it.
    pub(super) path: String,
    pub(super) opened: File,
}

impl Place {
    fn project(&self) -> Option<&str> {
        match self {
            Self::Home => None,
            Self::Project(project) => Some(project),
            Self::Folder { project, .. } => project.as_deref(),
            Self::Known { project, .. } => Some(project),
        }
    }

    /// Open the folder. Can take as long as the drive does.
    pub(super) fn open(&self, store: &Store, home: &Path) -> Result<Folder, WorkspaceError> {
        match self {
            Self::Home => Folder::open(home),
            Self::Folder { path, .. } => Folder::open(Path::new(path)),
            Self::Known { path, folder, .. } => Folder::open_known(path, *folder),
            Self::Project(project) => {
                let stored = store.read(|r| stored_path(r, project))?;
                let folder = Folder::open(Path::new(&stored))?;
                // Somebody can have moved the folder since the project was made
                // and left a link, or put another folder there.
                if folder.path != stored {
                    return Err(changed());
                }
                Ok(folder)
            }
        }
    }

    /// Check that a terminal may start in `folder`, and say which project it
    /// belongs to. In the transaction that enters the terminal, so that a
    /// workspace which is about to be removed is either found to be in use or
    /// is not used.
    pub(super) fn check(&self, db: &impl Rows, folder: &str) -> Result<Option<Id>, WorkspaceError> {
        let project = match self.project() {
            None => None,
            Some(project) => {
                let (id, state) = find_project(db, project)?;
                if state != "open" {
                    return Err(WorkspaceError::refused(
                        "project_closed",
                        "this project is closed",
                    ));
                }
                Some(id)
            }
        };
        if let Self::Project(id) = self {
            stored_path(db, id)?;
        }
        // Also when somebody named the folder, and however deep in it.
        let unready = db.one(
            "SELECT state FROM (
               SELECT path, state FROM workspace
               UNION ALL SELECT path, state FROM build_worktree
             ) WHERE path IS NOT NULL AND state NOT IN ('ready', 'forgotten')
               AND (?1 = path OR substr(?1, 1, length(path) + 1) = path || '/')",
            [folder],
            |row| row.get::<_, String>(0),
        )?;
        match unready {
            None => Ok(project),
            Some(state) => Err(not_ready(&state)),
        }
    }
}

fn changed() -> WorkspaceError {
    WorkspaceError::refused(
        "folder_changed",
        "the project's folder was moved or replaced",
    )
}

/// Says what the user can do about it.
fn not_ready(state: &str) -> WorkspaceError {
    let message = match state {
        "setup_running" => "the setup of this workspace is still running; wait for it or cancel it",
        "setup_failed" => {
            "the setup of this workspace failed, so it has no terminal yet; try the setup again, \
             or go on without it"
        }
        "missing" | "trashed" => {
            "the folder of this workspace is gone or in the Trash; recover the workspace first"
        }
        "forgotten" => "this workspace was given up",
        _ => "this workspace is being made or removed; try again in a moment",
    };
    WorkspaceError::refused("workspace_not_ready", message)
}

fn find_project(db: &impl Rows, id: &str) -> Result<(Id, String), WorkspaceError> {
    let state = db.one("SELECT state FROM project WHERE id = ?1", [id], |row| {
        row.get::<_, String>(0)
    })?;
    match state {
        Some(state) => Ok((Id::parse(id)?, state)),
        None => Err(WorkspaceError::refused(
            "project_not_found",
            "there is no such project",
        )),
    }
}

/// The path of a project's workspace, if a terminal may start there.
fn stored_path(db: &impl Rows, project: &str) -> Result<String, WorkspaceError> {
    find_project(db, project)?;
    let workspace = db.one(
        "SELECT state, path FROM workspace WHERE project_id = ?1",
        [project],
        |row| Ok((row.get::<_, String>(0)?, row.get::<_, Option<String>>(1)?)),
    )?;
    match workspace {
        Some((state, Some(path))) if state == "ready" => Ok(path),
        Some((state, Some(_))) => Err(not_ready(&state)),
        // It was purged.
        _ => Err(not_ready("forgotten")),
    }
}

impl Folder {
    fn open(path: &Path) -> Result<Self, WorkspaceError> {
        if !path.is_absolute() {
            return Err(WorkspaceError::refused(
                "folder_not_absolute",
                "cwd: has to start with a slash",
            ));
        }
        let opened = OpenOptions::new()
            .read(true)
            // Opening a pipe that nobody writes to would wait for ever.
            .custom_flags(libc::O_DIRECTORY | libc::O_NONBLOCK)
            .open(path)
            .map_err(|err| cannot_open(&err))?;
        let mut real = PathBuf::new();
        fcntl(&opened, FcntlArg::F_GETPATH(&mut real))
            .map_err(|err| cannot_open(&io::Error::from(err)))?;
        let real = real.into_os_string().into_string();
        match real {
            Ok(path) if path.len() <= Limits::PATH_BYTES && !path.contains(char::is_control) => {
                Ok(Self { path, opened })
            }
            _ => Err(WorkspaceError::refused(
                "folder_characters",
                "cwd: the path is not text, or has control characters in it",
            )),
        }
    }
}

impl Folder {
    /// Open the one that is known, and none that has taken its place.
    fn open_known(path: &str, id: FileId) -> Result<Self, WorkspaceError> {
        let folder = Self::open(Path::new(path))?;
        let opened = folder.opened.metadata().map_err(|err| cannot_open(&err))?;
        match folder.path == path && file_id(&opened) == id {
            true => Ok(folder),
            false => Err(changed()),
        }
    }
}

/// The same codes as for the folder of a project.
fn cannot_open(err: &io::Error) -> WorkspaceError {
    let (code, message) = match err.raw_os_error() {
        Some(libc::ENOENT) => ("folder_not_found", "cwd: there is nothing there"),
        Some(libc::ENOTDIR) => ("folder_not_a_folder", "cwd: is not a folder"),
        Some(libc::ELOOP) => ("folder_link_loop", "cwd: the links in it lead in a circle"),
        Some(libc::ENAMETOOLONG) => ("folder_path_too_long", "cwd: longer than macOS allows"),
        Some(libc::EMFILE | libc::ENFILE) => return super::out_of_room(),
        _ => (
            "folder_not_readable",
            "cwd: cannot be opened; macOS may have to give permission first",
        ),
    };
    WorkspaceError::refused(code, message)
}

#[cfg(test)]
mod tests {
    use std::fs;
    use std::os::unix::fs::symlink;

    use super::*;

    /// Whoever has looked at it did that a moment before the start.
    #[test]
    fn a_known_folder_is_that_one() {
        let dir = tempfile::Builder::new().prefix("gb-").tempdir_in("/tmp");
        let dir = dir.expect("a directory");
        let real = dir.path().canonicalize().expect("is there");
        let [shop, away, other] = ["shop", "away", "other"].map(|name| real.join(name));
        fs::create_dir(&shop).expect("creates");
        fs::create_dir(&other).expect("creates");
        let path = shop.to_str().expect("text").to_owned();
        let id = file_id(&fs::metadata(&shop).expect("is there"));
        let code = || match Folder::open_known(&path, id) {
            Ok(_) => "is that one".to_owned(),
            Err(err) => err.code().to_owned(),
        };
        assert_eq!(code(), "is that one");

        fs::rename(&shop, &away).expect("renames");
        assert_eq!(code(), "folder_not_found");
        // Also a link to the very same one: its path is another by now.
        for to in [&other, &away] {
            symlink(to, &shop).expect("links");
            assert_eq!(code(), "folder_changed");
            fs::remove_file(&shop).expect("removes");
        }
        fs::rename(&other, &shop).expect("renames");
        assert_eq!(code(), "folder_changed");
        fs::rename(&shop, &other).expect("renames");
        fs::rename(&away, &shop).expect("renames");
        assert_eq!(code(), "is that one");
    }
}
