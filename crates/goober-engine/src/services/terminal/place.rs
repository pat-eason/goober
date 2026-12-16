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
        }
    }

    /// Open the folder. Can take as long as the drive does.
    pub(super) fn open(&self, store: &Store, home: &Path) -> Result<Folder, WorkspaceError> {
        match self {
            Self::Home => Folder::open(home),
            Self::Folder { path, .. } => Folder::open(Path::new(path)),
            Self::Project(project) => {
                let stored = store.read(|r| stored_path(r, project))?;
                let folder = Folder::open(Path::new(&stored))?;
                // Somebody can have moved the folder since the project was made
                // and left a link, or put another folder there.
                if folder.path != stored {
                    return Err(WorkspaceError::refused(
                        "folder_changed",
                        "the project's folder was moved or replaced",
                    ));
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
