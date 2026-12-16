//! Somebody who makes worktrees, without git: they are plain directories.

use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

use goober_engine::workspace::{
    NewProject, Pending, PlannedWorktree, Provisioner, WorkspaceError, Worktree,
};
use goober_engine::{Context, Database};
use goober_store::{Id, NewEvent, RowChange, StoreError, Value};

/// Environment variable with the directory they go into. Without it the engine
/// has nobody who makes worktrees.
pub const WORKTREES: &str = "GOOBER_TEST_WORKTREES";

pub fn provide(context: &Context) {
    if let Some(root) = std::env::var_os(WORKTREES) {
        context.workspace.provide_worktrees(Arc::new(Plain {
            root: root.into(),
            database: context.database.clone(),
        }));
    }
}

struct Plain {
    root: PathBuf,
    database: Database,
}

struct Planned {
    new: NewProject,
    worktree: Worktree,
    database: Database,
}

impl Provisioner for Plain {
    fn root(&self) -> Pending<'_, PathBuf> {
        let root = self.root.clone();
        Box::pin(async move { Ok(root) })
    }

    fn plan(&self, new: NewProject) -> Pending<'_, Box<dyn PlannedWorktree>> {
        Box::pin(async move {
            if new.worktree.base_ref.as_deref() == Some("gone") {
                return Err(WorkspaceError::refused("base_ref_gone", "no such ref"));
            }
            let repository = Id::parse(&new.worktree.repository_id).map_err(|_| {
                WorkspaceError::refused("repository_not_found", "there is no such repository")
            })?;
            let path = self.root.join(&new.name);
            let worktree = Worktree {
                repository,
                name: new.name.clone(),
                path: path.to_str().expect("text").to_owned(),
                branch: match &new.worktree.branch {
                    Some(branch) => branch.clone(),
                    None => format!("goober/{}", new.name),
                },
                base_ref: "main".to_owned(),
                base_commit: "0123456789".repeat(4),
            };
            let planned = Planned {
                new,
                worktree,
                database: self.database.clone(),
            };
            Ok(Box::new(planned) as Box<dyn PlannedWorktree>)
        })
    }
}

impl PlannedWorktree for Planned {
    fn worktree(&self) -> &Worktree {
        &self.worktree
    }

    fn create(self: Box<Self>) -> Pending<'static, ()> {
        Box::pin(async move {
            let branch = self.new.worktree.branch.as_deref();
            // This one takes until the test says so.
            let go = PathBuf::from(&self.worktree.path).with_file_name("go");
            while branch == Some("slow") && !go.exists() {
                tokio::time::sleep(Duration::from_millis(5)).await;
            }
            if branch == Some("taken") || branch == Some("slow") {
                return Err(WorkspaceError::refused("branch_exists", "it exists"));
            }
            std::fs::create_dir_all(&self.worktree.path).expect("create");
            let database = self.database.clone();
            let ready = move |store: &goober_store::Store| {
                store.write(move |tx| {
                    let (actor, workspace) = (self.new.actor, &self.new.workspace);
                    let row = RowChange::update(
                        "workspace",
                        [("id", workspace.into())],
                        [("state", "ready".into()), ("updated_seq", Value::SEQ)],
                    );
                    let event = NewEvent::new(actor, "workspace.ready", "workspace", workspace);
                    tx.append(event.row(row))?;
                    Ok::<_, StoreError>(())
                })
            };
            database.run(ready).await?;
            Ok(())
        })
    }
}
