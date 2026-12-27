//! Which folder belongs to a workspace.

use std::path::{Path, PathBuf};

use goober_files::{Refused, Root};
use goober_protocol::workspace::WorkspaceState;
use goober_store::{Id, StoreError};

use super::{Files, FilesError, refused};
use crate::database::Database;
use crate::services::workspace::Rows;

/// A workspace whose files can be looked at.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(in crate::services) struct Found {
    pub(in crate::services) id: Id,
    /// As the system spells it, without links.
    pub(in crate::services) path: String,
    /// Where git keeps the repository that a worktree comes from. None also when
    /// the user has removed that repository.
    pub(in crate::services) repository: Option<PathBuf>,
    /// What a worktree was made from: the full name of a branch or tag, and the
    /// id of a commit. None for a folder.
    pub(in crate::services) base: Option<(Option<String>, String)>,
}

impl Found {
    pub(super) fn open(&self) -> Result<Root, Refused> {
        Root::open(Path::new(&self.path))
    }
}

/// The folder is there and nobody is making or removing it. While its setup runs
/// and after that failed, what is in it matters most.
pub(in crate::services) fn can_be_read(state: &str) -> bool {
    matches!(
        WorkspaceState::from_name(state),
        Some(WorkspaceState::Ready | WorkspaceState::SetupRunning | WorkspaceState::SetupFailed)
    )
}

/// None when there is no such workspace. The inner one is None when its files
/// cannot be looked at now.
pub(super) fn find(db: &impl Rows, id: &Id) -> Result<Option<Option<Found>>, StoreError> {
    let found = db.one(
        "SELECT w.state, w.path, r.git_common_dir, w.base_ref, w.base_commit FROM (
           SELECT id, state, path, repository_id, base_ref, base_commit FROM workspace
           UNION ALL
           SELECT id, state, path, repository_id, base_ref, base_commit FROM build_worktree
         ) AS w LEFT JOIN repository AS r ON r.id = w.repository_id
         WHERE w.id = ?1",
        [id.as_str()],
        |row| {
            Ok((
                row.get::<_, String>(0)?,
                row.get::<_, Option<String>>(1)?,
                row.get::<_, Option<String>>(2)?,
                row.get::<_, Option<String>>(3)?,
                row.get::<_, Option<String>>(4)?,
            ))
        },
    )?;
    Ok(found.map(|(state, path, repository, name, commit)| {
        let path = path.filter(|_| can_be_read(&state))?;
        Some(Found {
            id: id.clone(),
            path,
            repository: repository.map(PathBuf::from),
            base: commit.map(|commit| (name, commit)),
        })
    }))
}

/// The workspace with this id, if its files can be looked at now.
pub(in crate::services) async fn find_ready(
    database: &Database,
    id: &str,
) -> Result<Found, FilesError> {
    let id = Id::parse(id).map_err(|_| unknown())?;
    ready(look_up(database, id).await?)
}

fn unknown() -> FilesError {
    refused("workspace_not_found", "there is no such workspace")
}

/// What to say when [`find`] has found nothing to look at.
pub(super) fn ready(found: Option<Option<Found>>) -> Result<Found, FilesError> {
    found.ok_or_else(unknown)?.ok_or_else(|| {
        refused(
            "workspace_not_ready",
            "the workspace is being made, removed or repaired, or it is gone",
        )
    })
}

async fn look_up(database: &Database, id: Id) -> Result<Option<Option<Found>>, StoreError> {
    database
        .run(move |store| store.read(|r| find(r, &id)))
        .await
}

impl Files {
    pub(super) async fn find(&self, id: &str) -> Result<Found, FilesError> {
        find_ready(&self.inner.database, id).await
    }

    /// Whether a workspace has such a file, and it is one that may be read.
    pub(in crate::services) async fn look_for(
        &self,
        id: &str,
        path: String,
    ) -> Result<(), FilesError> {
        let found = self.find(id).await?;
        self.on_drive(move || found.open()?.open_file(&path).map(drop))
            .await
    }

    /// Whether the files of a workspace are still the ones in this folder.
    pub(super) async fn is_still(&self, found: &Found) -> Result<bool, StoreError> {
        let now = look_up(&self.inner.database, found.id.clone()).await?;
        Ok(now.flatten().is_some_and(|now| now.path == found.path))
    }
}
