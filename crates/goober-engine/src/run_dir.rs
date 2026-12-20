//! The directory a running engine is found by: lock, token and socket.
//!
//! Everything in it belongs to whoever holds the lock. So an engine that has
//! the lock may replace what a crashed one left behind, and an engine that does
//! not have it touches nothing.

use std::fs::{self, DirBuilder, File, OpenOptions, Permissions, TryLockError};
use std::io::{self, Write};
use std::os::unix::ffi::OsStrExt;
use std::os::unix::fs::{DirBuilderExt, MetadataExt, OpenOptionsExt, PermissionsExt};
use std::os::unix::net::UnixListener;
use std::path::{Path, PathBuf};

use goober_protocol::handshake::Token;
use nix::unistd::geteuid;

use crate::error::StartError;

const RUN_DIR: &str = "run";
const LOCK: &str = "lock";
const TOKEN: &str = "token";
const SOCKET: &str = "engine.sock";
/// Where hooks report to. Shorter than the other one, so it fits as well.
const HOOK_SOCKET: &str = "hook.sock";
/// Suffix of a file that is being prepared. No longer than `.sock`, so that a
/// socket path that fits also fits while it is prepared.
const NEW: &str = "new";

/// macOS keeps a socket path in 104 bytes, and the last one is a zero.
const MAX_SOCKET_PATH: usize = 103;

/// The run directory, held by this engine until it exits.
#[derive(Debug)]
pub(crate) struct RunDir {
    path: PathBuf,
    /// Locked. The kernel lets go when the process ends, however it ends.
    _lock: File,
}

impl RunDir {
    /// Create the directory if needed and take the lock. Fails with
    /// [`StartError::AlreadyRunning`] when another engine holds it.
    pub(crate) fn lock(data_dir: &Path) -> Result<Self, StartError> {
        let path = data_dir.join(RUN_DIR);
        let length = path.join(SOCKET).as_os_str().as_bytes().len();
        if length > MAX_SOCKET_PATH {
            return Err(StartError::SocketPathTooLong {
                path: path.join(SOCKET),
                length,
                limit: MAX_SOCKET_PATH,
            });
        }
        check_data_dir(data_dir)?;
        check_run_dir(&path)?;

        let lock_path = path.join(LOCK);
        let lock = OpenOptions::new()
            .write(true)
            .create(true)
            .truncate(false)
            .mode(0o600)
            .custom_flags(libc::O_NOFOLLOW)
            .open(&lock_path)
            .map_err(at(&lock_path))?;
        match lock.try_lock() {
            Ok(()) => Ok(Self { path, _lock: lock }),
            Err(TryLockError::WouldBlock) => Err(StartError::AlreadyRunning),
            Err(TryLockError::Error(err)) => Err(at(&lock_path)(err)),
        }
    }

    pub(crate) fn socket(&self) -> PathBuf {
        self.path.join(SOCKET)
    }

    /// Put this engine's token where its clients look for it.
    pub(crate) fn write_token(&self, token: &Token) -> Result<(), StartError> {
        let new = self.prepare(TOKEN)?;
        OpenOptions::new()
            .write(true)
            .create_new(true)
            .mode(0o600)
            .open(&new)
            .and_then(|mut file| file.write_all(token.expose().as_bytes()))
            .map_err(at(&new))?;
        self.publish(&new, TOKEN)
    }

    /// Make the socket, under a name that no client knows yet.
    ///
    /// `bind` gives a new socket every permission that the process's mask does
    /// not take away. So call this while the mask takes away everybody else's.
    pub(crate) fn bind(&self) -> Result<UnixListener, StartError> {
        let new = self.prepare(SOCKET)?;
        let listener = UnixListener::bind(&new).map_err(at(&new))?;
        fs::set_permissions(&new, Permissions::from_mode(0o600)).map_err(at(&new))?;
        Ok(listener)
    }

    /// Make the socket for hooks. The same holds for it as for the other one.
    /// Nobody knows of it before a program runs in a terminal of this engine, so
    /// it has its name at once.
    pub(crate) fn bind_hooks(&self) -> Result<UnixListener, StartError> {
        let path = self.path.join(HOOK_SOCKET);
        match fs::remove_file(&path) {
            Err(err) if err.kind() != io::ErrorKind::NotFound => return Err(at(&path)(err)),
            _ => {}
        }
        let listener = UnixListener::bind(&path).map_err(at(&path))?;
        fs::set_permissions(&path, Permissions::from_mode(0o600)).map_err(at(&path))?;
        Ok(listener)
    }

    /// Let clients find the socket that [`Self::bind`] made.
    pub(crate) fn publish_socket(&self) -> Result<(), StartError> {
        self.publish(&self.new_path(SOCKET), SOCKET)
    }

    /// Remove what clients look for. The lock stays: deleting it would let two
    /// engines each lock a file of that name.
    pub(crate) fn clear(&self) {
        for name in [SOCKET, HOOK_SOCKET, TOKEN] {
            let path = self.path.join(name);
            if let Err(err) = fs::remove_file(&path) {
                tracing::warn!(path = %path.display(), %err, "could not clean up");
            }
        }
    }

    fn new_path(&self, name: &str) -> PathBuf {
        self.path.join(name).with_extension(NEW)
    }

    /// The path to prepare `name` under, free of what a crash left there.
    fn prepare(&self, name: &str) -> Result<PathBuf, StartError> {
        let new = self.new_path(name);
        match fs::remove_file(&new) {
            Err(err) if err.kind() != io::ErrorKind::NotFound => Err(at(&new)(err)),
            _ => Ok(new),
        }
    }

    fn publish(&self, new: &Path, name: &str) -> Result<(), StartError> {
        fs::rename(new, self.path.join(name)).map_err(at(new))
    }
}

/// Make sure there is a data directory that only this user can change. Whoever
/// can write to it can swap the run directory for another.
fn check_data_dir(path: &Path) -> Result<(), StartError> {
    let found = create_dir(path)
        .and_then(|()| fs::metadata(path))
        .map_err(at(path))?;
    if found.uid() != geteuid().as_raw() || found.mode() & 0o022 != 0 {
        return Err(StartError::UnsafeDir(path.to_owned()));
    }
    Ok(())
}

/// Make sure there is a run directory that only this user can enter. If
/// something opened it up it is closed again, which is enough because an engine
/// trusts nothing it finds in there.
fn check_run_dir(path: &Path) -> Result<(), StartError> {
    let dir = create_dir(path)
        .and_then(|()| {
            OpenOptions::new()
                .read(true)
                .custom_flags(libc::O_DIRECTORY | libc::O_NOFOLLOW)
                .open(path)
        })
        .map_err(at(path))?;
    let found = dir.metadata().map_err(at(path))?;
    if found.uid() != geteuid().as_raw() {
        return Err(StartError::UnsafeDir(path.to_owned()));
    }
    if found.mode() & 0o7777 != 0o700 {
        dir.set_permissions(Permissions::from_mode(0o700))
            .map_err(at(path))?;
    }
    Ok(())
}

/// Create `path` for this user alone, unless it is there already.
fn create_dir(path: &Path) -> io::Result<()> {
    DirBuilder::new().recursive(true).mode(0o700).create(path)
}

/// Attach a path to an I/O error.
fn at(path: &Path) -> impl FnOnce(io::Error) -> StartError {
    let path = path.to_owned();
    move |err| StartError::Io(path, err)
}
