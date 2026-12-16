//! Why the engine did not start.

use std::path::PathBuf;
use std::{error, fmt, io};

use goober_paths::PathsError;
use goober_secrets::SecretError;
use goober_store::StoreError;

#[derive(Debug)]
pub enum StartError {
    /// Another engine holds the lock of this data directory.
    AlreadyRunning,
    DataDir(PathsError),
    /// The database could not be opened.
    Store(StoreError),
    /// The place where API keys are kept could not be opened.
    Secrets(SecretError),
    /// The directory belongs to another user, or other users can write to it.
    UnsafeDir(PathBuf),
    /// The socket would not fit where macOS keeps socket paths.
    SocketPathTooLong {
        path: PathBuf,
        length: usize,
        limit: usize,
    },
    Io(PathBuf, io::Error),
    /// Something with no path to blame.
    System(io::Error),
    /// The detached engine ended before it was ready, with this exit code.
    Detached(Option<i32>),
}

impl StartError {
    /// Stable machine-readable code.
    pub fn code(&self) -> &'static str {
        match self {
            Self::AlreadyRunning => "already_running",
            Self::DataDir(err) => err.code(),
            Self::Store(err) => err.code(),
            Self::Secrets(err) => err.code(),
            Self::UnsafeDir(_) => "unsafe_dir",
            Self::SocketPathTooLong { .. } => "socket_path_too_long",
            Self::Io(..) | Self::System(_) => "io",
            Self::Detached(_) => "detached_start_failed",
        }
    }

    /// 75 (`EX_TEMPFAIL`) when another engine is running, so the app can tell
    /// "connect to that one" from "broken".
    pub fn exit_code(&self) -> u8 {
        match self {
            Self::AlreadyRunning => 75,
            Self::Detached(Some(code)) => u8::try_from(*code).unwrap_or(1),
            _ => 1,
        }
    }
}

impl fmt::Display for StartError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        // These print their own code.
        match self {
            Self::DataDir(err) => return err.fmt(f),
            Self::Store(err) => return err.fmt(f),
            Self::Secrets(err) => return err.fmt(f),
            _ => write!(f, "{}: ", self.code())?,
        }
        match self {
            Self::AlreadyRunning => f.write_str("another engine is using this data directory"),
            Self::DataDir(_) | Self::Store(_) | Self::Secrets(_) => Ok(()),
            Self::UnsafeDir(dir) => write!(
                f,
                "{} must belong to you and be writable by nobody else",
                dir.display()
            ),
            Self::SocketPathTooLong {
                path,
                length,
                limit,
            } => write!(
                f,
                "{} is {length} bytes long and macOS allows {limit}; \
                 use a data directory with a shorter path",
                path.display()
            ),
            Self::Io(path, err) => write!(f, "{}: {err}", path.display()),
            Self::System(err) => err.fmt(f),
            Self::Detached(_) => f.write_str("the engine ended before it was ready"),
        }
    }
}

impl error::Error for StartError {
    fn source(&self) -> Option<&(dyn error::Error + 'static)> {
        match self {
            Self::DataDir(err) => Some(err),
            Self::Store(err) => Some(err),
            Self::Secrets(err) => Some(err),
            Self::Io(_, err) | Self::System(err) => Some(err),
            _ => None,
        }
    }
}

impl From<PathsError> for StartError {
    fn from(err: PathsError) -> Self {
        Self::DataDir(err)
    }
}

impl From<StoreError> for StartError {
    fn from(err: StoreError) -> Self {
        Self::Store(err)
    }
}

impl From<SecretError> for StartError {
    fn from(err: SecretError) -> Self {
        Self::Secrets(err)
    }
}

impl From<io::Error> for StartError {
    fn from(err: io::Error) -> Self {
        Self::System(err)
    }
}
