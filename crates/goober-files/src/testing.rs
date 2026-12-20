//! What the tests of this crate share.

use std::fs;
use std::path::{Path, PathBuf};

use nix::sys::stat::Mode;

/// A directory that goes when the first of the two does, and its path as the
/// system spells it.
pub(crate) fn temp_dir() -> (tempfile::TempDir, PathBuf) {
    let dir = tempfile::Builder::new()
        .prefix("gb-")
        .tempdir_in("/tmp")
        .expect("temporary directory");
    let real = dir.path().canonicalize().expect("exists");
    (dir, real)
}

pub(crate) fn write(path: &Path, text: impl AsRef<[u8]>) {
    fs::create_dir_all(path.parent().expect("a parent")).expect("create");
    fs::write(path, text).expect("write");
}

pub(crate) fn pipe(path: &Path) {
    nix::unistd::mkfifo(path, Mode::S_IRWXU).expect("a pipe");
}
