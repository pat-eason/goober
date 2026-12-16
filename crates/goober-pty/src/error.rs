//! Typed errors.

use std::{error, fmt, io};

use rustix::io::Errno;

/// Why a terminal operation failed.
#[derive(Debug)]
pub enum PtyError {
    /// The system is out of something a terminal needs: descriptors,
    /// pseudo-terminals or threads. Existing terminals keep working, and
    /// opening one may succeed again once others close.
    Unavailable(String),
    /// The terminal size had a zero or an unusable dimension.
    InvalidSize,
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
            Self::InvalidSize => "invalid_size",
            Self::InputStalled => "input_stalled",
            Self::Io(_) => "io",
        }
    }
}

impl fmt::Display for PtyError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}: ", self.code())?;
        match self {
            Self::Unavailable(why) => f.write_str(why),
            Self::InvalidSize => f.write_str("a terminal needs at least 2 columns and 1 row"),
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
        // Descriptor, process and memory limits.
        let exhausted = matches!(
            Errno::from_io_error(&err),
            Some(Errno::MFILE | Errno::NFILE | Errno::AGAIN | Errno::NOMEM)
        );
        if exhausted {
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
