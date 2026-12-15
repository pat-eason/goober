//! Typed errors.

use std::path::PathBuf;
use std::{error, fmt, io};

use rustix::io::Errno;

/// Why a terminal operation failed.
#[derive(Debug)]
pub enum PtyError {
    /// The system is out of something a terminal needs: descriptors,
    /// pseudo-terminals, processes or threads. Existing terminals keep
    /// working, and spawning may succeed again once others close.
    Unavailable(String),
    /// The argument vector was empty.
    EmptyArgv,
    /// The terminal size had a zero or an unusable dimension.
    InvalidSize,
    /// The working directory does not exist or is not a directory.
    WorkingDirectory(PathBuf),
    /// The program could not be started.
    Spawn(String),
    /// The program stopped reading its input, so the write was abandoned
    /// part way. The bytes already written cannot be taken back.
    InputStalled,
    /// Any other system error.
    Io(io::Error),
}

impl PtyError {
    /// Stable machine-readable code.
    pub fn code(&self) -> &'static str {
        match self {
            Self::Unavailable(_) => "pty_unavailable",
            Self::EmptyArgv => "empty_argv",
            Self::InvalidSize => "invalid_size",
            Self::WorkingDirectory(_) => "working_directory",
            Self::Spawn(_) => "spawn_failed",
            Self::InputStalled => "input_stalled",
            Self::Io(_) => "io",
        }
    }

    /// Classify an error from `portable-pty`, which reports through `anyhow`.
    pub(crate) fn from_spawn(err: anyhow::Error) -> Self {
        let exhausted = err
            .chain()
            .filter_map(|cause| cause.downcast_ref::<io::Error>())
            .any(is_exhaustion);
        if exhausted {
            Self::Unavailable(format!("{err:#}"))
        } else {
            Self::Spawn(format!("{err:#}"))
        }
    }
}

impl fmt::Display for PtyError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}: ", self.code())?;
        match self {
            Self::Unavailable(why) | Self::Spawn(why) => f.write_str(why),
            Self::EmptyArgv => f.write_str("no program given"),
            Self::InvalidSize => f.write_str("a terminal needs at least 2 columns and 1 row"),
            Self::WorkingDirectory(dir) => write!(f, "{} is not a directory", dir.display()),
            Self::InputStalled => f.write_str("the program is not reading its input"),
            Self::Io(err) => err.fmt(f),
        }
    }
}

impl error::Error for PtyError {
    fn source(&self) -> Option<&(dyn error::Error + 'static)> {
        match self {
            Self::Io(err) => Some(err),
            _ => None,
        }
    }
}

impl From<io::Error> for PtyError {
    fn from(err: io::Error) -> Self {
        if is_exhaustion(&err) {
            Self::Unavailable(err.to_string())
        } else {
            Self::Io(err)
        }
    }
}

impl From<Errno> for PtyError {
    fn from(err: Errno) -> Self {
        io::Error::from(err).into()
    }
}

/// Descriptor, process and memory limits.
fn is_exhaustion(err: &io::Error) -> bool {
    matches!(
        Errno::from_io_error(err),
        Some(Errno::MFILE | Errno::NFILE | Errno::AGAIN | Errno::NOMEM)
    )
}
