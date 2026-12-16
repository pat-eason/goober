//! The folder that worktrees are made in.
//!
//! It is a setting with a path in it, so the path is content and what it was
//! before is deleted when the user chooses another.

use std::path::{Path, PathBuf};

use goober_protocol::project_workspace::{SetWorkspacesRoot, WorkspacesRoot};
use goober_store::{Actor, ContentKind, Id, NewEvent, RowChange, StoreError, Value};
use goober_worktree::real_path;

use crate::connection::AppOrigin;
use crate::services::workspace::folders::{Folder, Relation};
use crate::services::workspace::{Rows, WorkspaceError, purge, rows};

use super::{ProjectWorkspaces, blocking, lock, refused};

const SETTING: &str = "workspaces_root";

impl ProjectWorkspaces {
    /// Where worktrees go, if they can go there.
    pub(super) fn root_to_use(&self) -> Result<PathBuf, WorkspaceError> {
        let chosen = lock(&self.inner.chosen_root).clone();
        check(chosen.as_deref(), &self.inner.data_dir)
    }

    /// The same for somebody who wants to stay out of it. A folder that cannot
    /// be used is nobody's obstacle.
    pub(super) fn root_to_avoid(&self) -> PathBuf {
        let root = self.root_to_use();
        root.unwrap_or_else(|_| self.inner.data_dir.join("workspaces"))
    }

    pub fn workspaces_root(&self) -> Result<WorkspacesRoot, WorkspaceError> {
        let root = self.root_to_use()?;
        Ok(WorkspacesRoot {
            path: root.to_string_lossy().into_owned(),
            chosen: lock(&self.inner.chosen_root).is_some(),
        })
    }

    /// Only for the user: a program that could move it could choose where the
    /// next workspace goes.
    pub async fn set_workspaces_root(
        &self,
        _origin: &AppOrigin,
        params: SetWorkspacesRoot,
    ) -> Result<WorkspacesRoot, WorkspaceError> {
        let chosen = params.path.map(PathBuf::from);
        let root = check(chosen.as_deref(), &self.inner.data_dir)?;
        let taken = self.read(|r| {
            let sql = "SELECT c.path FROM path_claim AS c
                       WHERE c.owner_id IN (SELECT id FROM workspace WHERE kind = 'folder')";
            Ok(r.rows(sql, [], |row| row.get::<_, String>(0))?)
        });
        let taken = taken.await?;
        blocking(move || check_folders(&root, &taken)).await?;

        let stored = chosen.clone();
        let done = self.write(move |tx| {
            let old = rows::content_id(
                tx,
                "SELECT value_content_id FROM setting WHERE key = ?1",
                [SETTING],
            )?;
            let path = stored.as_deref().and_then(Path::to_str);
            let new = path.map(|path| tx.text(ContentKind::SETTING, path));
            let change = RowChange::insert(
                "setting_change",
                [("id", (&Id::new()).into())],
                [
                    ("key", SETTING.into()),
                    ("old_content_id", old.as_ref().into()),
                    ("new_content_id", new.as_ref().into()),
                    ("actor", Actor::User.as_str().into()),
                    ("seq", Value::SEQ),
                ],
            );
            let setting = RowChange::upsert(
                "setting",
                [("key", SETTING.into())],
                [
                    ("value_content_id", new.as_ref().into()),
                    ("updated_seq", Value::SEQ),
                ],
            );
            tx.append(
                NewEvent::new(Actor::User, "setting.changed", "setting", SETTING)
                    .row(setting)
                    .row(change),
            )?;
            if let Some(old) = old {
                tx.purge(Actor::User, [&old])?;
            }
            Ok(())
        });
        purge::report(done.await?.purge);
        *lock(&self.inner.chosen_root) = chosen;
        self.workspaces_root()
    }

    /// Read the setting. Once, when the engine starts.
    pub(super) async fn load_root(&self) -> Result<(), StoreError> {
        let chosen = self.inner.database.run(|store| {
            store.read(|r| {
                r.one(
                    "SELECT c.body FROM setting AS s JOIN content AS c ON c.id = s.value_content_id
                     WHERE s.key = ?1",
                    [SETTING],
                    |row| row.get::<_, String>(0),
                )
            })
        });
        *lock(&self.inner.chosen_root) = chosen.await?.map(PathBuf::from);
        Ok(())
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
