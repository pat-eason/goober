//! The folder that worktrees are made in.
//!
//! It is the setting `workspaces_root`, and the service of the settings is the
//! only one that stores it. `settings.set` refuses it, because it needs a look
//! at the folder first, which is what [`ProjectWorkspaces::set_workspaces_root`]
//! does.

use std::path::{Path, PathBuf};

use goober_protocol::project_workspace::{SetWorkspacesRoot, WorkspacesRoot};
use goober_store::Actor;
use goober_worktree::real_path;
use serde_json::json;

use crate::connection::AppOrigin;
use crate::services::settings;
use crate::services::workspace::folders::{Folder, Relation};
use crate::services::workspace::{Rows, WorkspaceError};

use super::{ProjectWorkspaces, blocking, refused};

const SETTING: &str = "workspaces_root";

impl ProjectWorkspaces {
    /// What the user chose, if anything.
    async fn chosen_root(&self) -> Result<Option<PathBuf>, WorkspaceError> {
        let chosen = self.read(|r| Ok(settings::current(r, SETTING)?));
        Ok(chosen.await?.as_str().map(PathBuf::from))
    }

    /// Where worktrees go, if they can go there.
    pub(super) async fn root_to_use(&self) -> Result<PathBuf, WorkspaceError> {
        let chosen = self.chosen_root().await?;
        check(chosen.as_deref(), &self.inner.data_dir)
    }

    /// The same for somebody who wants to stay out of it. A folder that cannot
    /// be used is nobody's obstacle.
    pub(super) async fn root_to_avoid(&self) -> Result<PathBuf, WorkspaceError> {
        let chosen = self.chosen_root().await?;
        let data_dir = &self.inner.data_dir;
        Ok(check(chosen.as_deref(), data_dir).unwrap_or_else(|_| data_dir.join("workspaces")))
    }

    pub async fn workspaces_root(&self) -> Result<WorkspacesRoot, WorkspaceError> {
        let chosen = self.chosen_root().await?;
        let root = check(chosen.as_deref(), &self.inner.data_dir)?;
        Ok(WorkspacesRoot {
            path: root.to_string_lossy().into_owned(),
            chosen: chosen.is_some(),
        })
    }

    /// Only for the user: a program that could move it could choose where the
    /// next workspace goes.
    pub async fn set_workspaces_root(
        &self,
        _origin: &AppOrigin,
        params: SetWorkspacesRoot,
    ) -> Result<WorkspacesRoot, WorkspaceError> {
        let chosen = params.path;
        let root = check(chosen.as_deref().map(Path::new), &self.inner.data_dir)?;
        let taken = self.read(|r| {
            let sql = "SELECT c.path FROM path_claim AS c
                       WHERE c.owner_id IN (SELECT id FROM workspace WHERE kind = 'folder')";
            Ok(r.rows(sql, [], |row| row.get::<_, String>(0))?)
        });
        let taken = taken.await?;
        blocking(move || check_folders(&root, &taken)).await?;
        self.write(move |tx| settings::set_own(tx, Actor::User, SETTING, &json!(chosen)))
            .await?;
        self.workspaces_root().await
    }
}

fn check(chosen: Option<&Path>, data_dir: &Path) -> Result<PathBuf, WorkspaceError> {
    goober_paths::workspaces_root(chosen, data_dir).map_err(|err| {
        // It says what is wrong and not with which path, after its code.
        let text = err.to_string();
        let message = text.split_once(": ").map_or(&*text, |(_, it)| it);
        WorkspaceError::refused(err.code(), message)
    })
}

/// Worktrees must not be made inside the folder of a project, and such a folder
/// must not be inside the place for worktrees.
fn check_folders(root: &Path, folders: &[String]) -> Result<(), WorkspaceError> {
    // It need not exist yet. What does exist above it tells where it will be.
    let there = root.ancestors().find_map(|it| Some((it, real_path(it)?)));
    let (above, real) = there.unwrap_or((root, root.to_owned()));
    let root = match root.strip_prefix(above) {
        Ok(rest) if rest != Path::new("") => real.join(rest),
        _ => real.clone(),
    };
    let real = Folder::open(&real.to_string_lossy())?;
    for folder in folders.iter().map(Path::new) {
        let inside = matches!(
            real.relation(folder),
            Some(Relation::Same | Relation::Inside)
        );
        if inside || root.starts_with(folder) || folder.starts_with(&root) {
            return Err(refused(
                "workspace_root_in_project",
                "path: is inside or around the folder of a project",
            ));
        }
    }
    Ok(())
}
