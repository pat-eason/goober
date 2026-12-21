//! Why something was not done.

use std::{error, fmt};

/// A code for programs and a sentence for people. Both are written in this
/// source, so neither can hold a name, a path or what git printed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Refused {
    pub code: &'static str,
    pub message: &'static str,
}

impl Refused {
    pub const fn new(code: &'static str, message: &'static str) -> Self {
        Self { code, message }
    }
}

impl fmt::Display for Refused {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}: {}", self.code, self.message)
    }
}

impl error::Error for Refused {}

impl From<goober_files::Refused> for Refused {
    fn from(why: goober_files::Refused) -> Self {
        Self::new(why.code(), why.message())
    }
}

/// What the system said when a file or directory could not be made.
pub(crate) fn cannot_write(err: rustix::io::Errno) -> Refused {
    use rustix::io::Errno;
    match err {
        Errno::NOSPC | Errno::DQUOT => DISK_FULL,
        Errno::ACCESS | Errno::PERM | Errno::ROFS => Refused::new(
            "workspace_root_not_writable",
            "the folder for workspaces cannot be written to",
        ),
        _ => Refused::new(
            "workspace_folder_failed",
            "the folder of the workspace could not be made",
        ),
    }
}

pub(crate) const DISK_FULL: Refused = Refused::new(
    "disk_full",
    "there is no room left on the disk, or it cannot be written to",
);
