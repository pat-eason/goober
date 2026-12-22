//! What the unit tests share.

use std::fs;
use std::path::{Path, PathBuf};

/// A pipe that nobody writes to.
pub(crate) fn pipe(path: &Path) {
    nix::unistd::mkfifo(path, nix::sys::stat::Mode::S_IRWXU).expect("a pipe");
}

pub(crate) fn write(path: &Path, text: &str) {
    fs::create_dir_all(path.parent().expect("a parent")).expect("create");
    fs::write(path, text).expect("write");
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

/// The record and the folder of a worktree, which name each other. Returns the
/// record.
pub(crate) fn worktree(common: &Path, folder: &Path) -> PathBuf {
    let record = common.join("worktrees/one");
    write(
        &record.join("gitdir"),
        &format!("{}/.git\n", folder.display()),
    );
    write(&record.join("commondir"), "../..\n");
    write(
        &folder.join(".git"),
        &format!("gitdir: {}\n", record.display()),
    );
    record
}
