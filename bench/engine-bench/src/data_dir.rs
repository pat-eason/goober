//! Where a run keeps its files.

use std::path::{Path, PathBuf};

use goober_paths::{ENV_DATA_DIR, resolve};
use tempfile::TempDir;

use crate::Result;

/// A data directory that is never the user's real one.
pub struct DataDir {
    path: PathBuf,
    /// Removes the directory when the run ends, if this run created it.
    _temporary: Option<TempDir>,
}

impl DataDir {
    /// Use `GOOBER_DATA_DIR` when set, and a new temporary directory when not.
    ///
    /// Benchmarks run as release builds, where `goober-paths` would fall back
    /// to the live directory. So the strict rules are asked for explicitly.
    pub fn open() -> Result<Self> {
        match std::env::var_os(ENV_DATA_DIR).filter(|value| !value.is_empty()) {
            Some(value) => {
                let home = std::env::var_os("HOME").map(PathBuf::from);
                let path = resolve(Some(&value), home.as_deref(), true)?;
                std::fs::create_dir_all(&path)?;
                Ok(Self {
                    path,
                    _temporary: None,
                })
            }
            None => {
                // Socket paths are limited to 104 bytes, so keep it short.
                let dir = tempfile::Builder::new().prefix("gb-").tempdir()?;
                Ok(Self {
                    path: dir.path().to_owned(),
                    _temporary: Some(dir),
                })
            }
        }
    }

    pub fn path(&self) -> &Path {
        &self.path
    }
}
