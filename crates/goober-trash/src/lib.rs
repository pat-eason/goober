//! Moving a folder to the Trash.
//!
//! It is a move and nothing else. When it does not work, the folder is where it
//! was and there is an error. There is no second way, least of all one that
//! deletes.
//!
//! [`SystemTrash`] is the user's own. It is named in one place outside of this
//! crate, the `main.rs` of the engine, and only for builds that people use. All
//! other builds have a [`FolderTrash`], so a test cannot put anything into the
//! Trash of whoever runs it. `scripts/check-trash.sh` makes sure of that.

mod folder;
#[cfg(target_os = "macos")]
mod system;

use std::path::{Path, PathBuf};
use std::{error, fmt};

pub use folder::FolderTrash;
#[cfg(target_os = "macos")]
pub use system::SystemTrash;

pub trait Trash: Send + Sync {
    /// Move what is at `path`, which is absolute. Can take a while. A link is
    /// moved itself, and not what it leads to.
    ///
    /// Only the path is looked at. Whether it still leads to what the caller
    /// means is for the caller to check, before and after.
    fn trash(&self, path: &Path) -> Result<TrashedItem, NotTrashed>;
}

/// Something that is in the Trash now.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TrashedItem {
    /// Where it is. The name can be another one than before. None when the
    /// system did not say.
    pub resulting_path: Option<PathBuf>,
}

/// It was not moved. The reason of the system can have a path in it, so it is
/// not passed on.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct NotTrashed;

impl fmt::Display for NotTrashed {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("it could not be moved to the Trash")
    }
}

impl error::Error for NotTrashed {}
