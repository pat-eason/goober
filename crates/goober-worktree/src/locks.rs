//! One change to a repository at a time.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

use tokio::sync::OwnedMutexGuard;
use tokio::time::timeout;

use crate::error::Refused;

/// A lock for each repository, by its common directory: that is the same for
/// the main checkout and all worktrees. One slow repository keeps nobody
/// waiting who wants another.
///
/// Only for what changes a repository. Reading needs none.
#[derive(Debug, Default)]
pub struct Locks(Mutex<HashMap<PathBuf, Arc<tokio::sync::Mutex<()>>>>);

impl Locks {
    /// Wait for at most `patience`.
    pub async fn hold(
        &self,
        common_dir: &Path,
        patience: Duration,
    ) -> Result<OwnedMutexGuard<()>, Refused> {
        let lock = {
            let mut all = self.0.lock().unwrap_or_else(PoisonError::into_inner);
            // Those that nobody holds or waits for are made again when needed.
            all.retain(|_, lock| Arc::strong_count(lock) > 1);
            Arc::clone(all.entry(common_dir.to_owned()).or_default())
        };
        timeout(patience, lock.lock_owned()).await.map_err(|_| {
            Refused::new(
                "repository_busy",
                "another workspace is being made from this repository; try again in a moment",
            )
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SHORT: Duration = Duration::from_millis(20);

    #[tokio::test]
    async fn one_holder_for_each_repository() {
        let locks = Locks::default();
        let (a, b) = (Path::new("/a/.git"), Path::new("/b/.git"));
        let held = locks.hold(a, SHORT).await.expect("free");
        let refused = locks.hold(a, SHORT).await.expect_err("held");
        assert_eq!(refused.code, "repository_busy");
        locks.hold(b, SHORT).await.expect("another one");
        drop(held);
        locks.hold(a, SHORT).await.expect("free again");
    }
}
