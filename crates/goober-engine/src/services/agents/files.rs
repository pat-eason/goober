//! The settings file of each run, which has the hooks in it.
//!
//! It is in a directory of Goober's own and belongs to one terminal. The tool
//! gets its path as an argument. It holds no secret and nothing that the user
//! wrote.

use std::fs::{self, DirBuilder, OpenOptions};
use std::io::{self, ErrorKind, Write};
use std::os::unix::fs::{DirBuilderExt, OpenOptionsExt};
use std::path::{Path, PathBuf};

use goober_store::Id;

/// In the run directory, which only the user can enter.
pub(super) const DIR: &str = "run/hooks";

pub(super) fn path(dir: &Path, terminal: &Id) -> PathBuf {
    dir.join(format!("{terminal}.json"))
}

pub(super) fn write(dir: &Path, terminal: &Id, text: &str) -> io::Result<PathBuf> {
    DirBuilder::new().recursive(true).mode(0o700).create(dir)?;
    let path = path(dir, terminal);
    let mut file = OpenOptions::new()
        .write(true)
        .create_new(true)
        .mode(0o600)
        .open(&path)?;
    file.write_all(text.as_bytes())?;
    Ok(path)
}

pub(super) async fn remove(dir: &Path, terminal: &Id) {
    let path = path(dir, terminal);
    let removed = tokio::task::spawn_blocking(move || fs::remove_file(path)).await;
    if let Ok(Err(err)) = removed
        && err.kind() != ErrorKind::NotFound
    {
        tracing::warn!(%terminal, kind = ?err.kind(), "the settings of a run stay");
    }
}

/// Remove what an engine left that did not get to do so. For the start, when
/// nothing runs.
pub(super) fn clear(dir: &Path) {
    let entries = fs::read_dir(dir).into_iter().flatten().flatten();
    for entry in entries {
        let is_ours = entry.path().extension().is_some_and(|it| it == "json");
        if is_ours && entry.file_type().is_ok_and(|it| it.is_file()) {
            let _ = fs::remove_file(entry.path());
        }
    }
}
