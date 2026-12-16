//! What the unit tests share.

use std::path::{Path, PathBuf};

/// A pipe that nobody writes to.
pub(crate) fn pipe(path: &Path) {
    nix::unistd::mkfifo(path, nix::sys::stat::Mode::S_IRWXU).expect("a pipe");
}

/// A fresh directory, and its path as the drive spells it.
pub(crate) fn temp_dir() -> (tempfile::TempDir, PathBuf) {
    let dir = tempfile::Builder::new()
        .prefix("gb-")
        .tempdir_in("/tmp")
        .expect("temporary directory");
    let real = dir.path().canonicalize().expect("exists");
    (dir, real)
}
