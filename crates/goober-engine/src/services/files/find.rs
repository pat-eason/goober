//! Which folder belongs to a workspace.

use std::path::{Path, PathBuf};

use goober_files::{Refused, Root};
use goober_protocol::workspace::WorkspaceState;
use goober_store::{Id, StoreError};

use super::{Files, FilesError, refused};
use crate::services::workspace::Rows;

/// A workspace whose files can be looked at.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct Found {
    pub(super) id: Id,
    /// As the system spells it, without links.
    pub(super) path: String,
    /// Where git keeps the repository that a worktree comes from.
    pub(super) repository: Option<PathBuf>,
}

impl Found {
    pub(super) fn open(&self) -> Result<Root, Refused> {
        Root::open(Path::new(&self.path))
    }
}

/// The folder is there and nobody is making or removing it. While its setup runs
/// and after that failed, what is in it matters most.
fn can_be_read(state: &str) -> bool {
    matches!(
        WorkspaceState::from_name(state),
        Some(WorkspaceState::Ready | WorkspaceState::SetupRunning | WorkspaceState::SetupFailed)
    )
}

/// None when there is no such workspace. The inner one is None when its files
/// cannot be looked at now.
fn find(db: &impl Rows, id: &Id) -> Result<Option<Option<Found>>, StoreError> {
    let found = db.one(
        "SELECT w.state, w.path, r.git_common_dir FROM (
           SELECT id, state, path, repository_id FROM workspace
           UNION ALL SELECT id, state, path, repository_id FROM build_worktree
         ) AS w LEFT JOIN repository AS r ON r.id = w.repository_id
         WHERE w.id = ?1",
        [id.as_str()],
        |row| {
            Ok((
                row.get::<_, String>(0)?,
                row.get::<_, Option<String>>(1)?,
                row.get::<_, Option<String>>(2)?,
            ))
        },
    )?;
    Ok(found.map(|(state, path, repository)| {
        let path = path.filter(|_| can_be_read(&state))?;
        Some(Found {
            id: id.clone(),
            path,
            repository: repository.map(PathBuf::from),
        })
    }))
}

impl Files {
    pub(super) async fn find(&self, id: &str) -> Result<Found, FilesError> {
        let unknown = || refused("workspace_not_found", "there is no such workspace");
        let id = Id::parse(id).map_err(|_| unknown())?;
        let found = self.look_up(id).await?;
        found.ok_or_else(unknown)?.ok_or_else(|| {
            refused(
                "workspace_not_ready",
                "the workspace is being made, removed or repaired, or it is gone",
            )
        })
    }

    /// Whether the files of a workspace are still the ones in this folder.
    pub(super) async fn is_still(&self, found: &Found) -> Result<bool, StoreError> {
        let now = self.look_up(found.id.clone()).await?;
        Ok(now.flatten().is_some_and(|now| now.path == found.path))
    }

    async fn look_up(&self, id: Id) -> Result<Option<Option<Found>>, StoreError> {
        let database = &self.inner.database;
        database
            .run(move |store| store.read(|r| find(r, &id)))
            .await
    }
}
