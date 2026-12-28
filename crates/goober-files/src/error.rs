//! Why something was not read.

use std::{error, fmt};

use rustix::io::Errno;

/// Nothing was read. Says what was wrong with the one thing that was asked for,
/// and never what it is called.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Refused {
    /// Not a path inside of a folder: it starts with a slash, has `..` or an
    /// empty part in it, or cannot be a path at all.
    Path,
    /// In `.git`, under whatever name.
    Git,
    /// A link, or one on the way.
    Link,
    /// A directory, a pipe, a socket or a device where a file was asked for.
    NotAFile,
    /// Something else where a directory was asked for.
    NotAFolder,
    NotFound,
    /// The system did not allow it, or the drive failed.
    Unreadable,
    /// The contents are only online. Reading would fetch them.
    NotDownloaded,
    /// The folder itself is gone, or was moved or replaced.
    Changed,
    /// The system could not say what changes in a folder.
    Unwatchable,
    /// It usually holds secrets, and an agent asked for it.
    Kept,
    /// In a repository inside of the folder, and an agent asked for it.
    Nested,
}

impl Refused {
    /// Stable machine-readable code.
    pub fn code(self) -> &'static str {
        match self {
            Self::Path => "file_path_invalid",
            Self::Git => "file_in_git",
            Self::Link => "file_is_link",
            Self::NotAFile => "file_not_regular",
            Self::NotAFolder => "file_not_a_folder",
            Self::NotFound => "file_not_found",
            Self::Unreadable => "file_not_readable",
            Self::NotDownloaded => "file_not_downloaded",
            Self::Changed => "folder_changed",
            Self::Unwatchable => "watch_failed",
            Self::Kept => "file_kept_from_agents",
            Self::Nested => "file_in_other_repository",
        }
    }

    /// For people.
    pub fn message(self) -> &'static str {
        match self {
            Self::Path => "the path has to lead to something inside of the workspace, without `..`",
            Self::Git => "what git keeps in `.git` is not shown",
            Self::Link => "this is a link, or has one in its path, and links are not followed",
            Self::NotAFile => "this is not a file that can be read, such as a folder or a pipe",
            Self::NotAFolder => "this is not a folder",
            Self::NotFound => "there is nothing with this name any more",
            Self::Unreadable => "this cannot be read; macOS may have to give permission first",
            Self::NotDownloaded => "this folder is only online; open it in the Finder to fetch it",
            Self::Changed => "the folder of the workspace is gone, or was moved or replaced",
            Self::Unwatchable => "macOS could not say what changes in this folder",
            Self::Kept => "no agent gets this file",
            Self::Nested => "this is in a repository of its own, which no agent gets",
        }
    }
}

impl fmt::Display for Refused {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}: {}", self.code(), self.message())
    }
}

impl error::Error for Refused {}

impl From<Errno> for Refused {
    fn from(err: Errno) -> Self {
        match err {
            Errno::NOENT => Self::NotFound,
            Errno::LOOP => Self::Link,
            Errno::NOTDIR => Self::NotAFolder,
            Errno::NAMETOOLONG | Errno::INVAL | Errno::ILSEQ => Self::Path,
            // A socket, and a pipe or device with nobody at the other end.
            Errno::OPNOTSUPP | Errno::NXIO => Self::NotAFile,
            _ => Self::Unreadable,
        }
    }
}
