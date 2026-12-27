//! Getting a workspace back, and giving it up.
//!
//! What is done depends on what is at the path of the workspace:
//!
//! | There | Done |
//! |---|---|
//! | The worktree, and git knows it | Nothing |
//! | Its folder, and git does not know it any more | It gets a new record. No file is changed |
//! | Nothing | A new worktree is made from the branch |
//! | Anything else | It is refused |
//!
//! A folder in the Trash can be put back first, by hand or by
//! `restore_from_trash`. Nothing is ever replaced by it.
//!
//! When the engine ends in the middle, the folder of the user has all its files.
//! The workspace stays `trashed` or `missing` until git knows the folder again,
//! so the user asks again and it goes on. A folder that is made new is
//! `creating` until it is whole, as that of a new project.

use std::path::PathBuf;

use goober_protocol::message::Empty;
use goober_protocol::project_workspace_removal::{
    RecoverWorkspace, RecoveredLost, WorkspaceForgotten, WorkspaceRecovery,
};
use goober_protocol::workspace::{ProjectState, Setup, WorkspaceState};
use goober_store::{Actor, NewEvent, RowChange, Value};
use goober_worktree::{Cleared, Head, Loose, Place, Seen, put_back};

use crate::connection::AppOrigin;
use crate::services::project_workspace::{Slot, blocking, refused};
use crate::services::workspace::WorkspaceError;

use super::tree::{Did, Table, Tree};
use super::{Ground, Removal, finish, rescue_name};

/// The states that a workspace can be recovered from.
const GONE: [WorkspaceState; 2] = [WorkspaceState::Trashed, WorkspaceState::Missing];

impl Removal {
    /// Make a workspace usable again, from its folder if that is back, or else
    /// from its branch.
    pub async fn recover(
        &self,
        params: RecoverWorkspace,
    ) -> Result<WorkspaceRecovery, WorkspaceError> {
        let service = self.clone();
        finish(async move {
            let (slot, ground) = service.to_recover(params.id).await?;
            service.recover_now(slot, ground, params.setup).await
        })
        .await
    }

    /// Move the folder from the Trash back to where it was, and recover the
    /// workspace from it.
    pub async fn restore_from_trash(
        &self,
        id: String,
    ) -> Result<WorkspaceRecovery, WorkspaceError> {
        let service = self.clone();
        finish(async move {
            let (slot, ground) = service.to_recover(id).await?;
            if !GONE.contains(&ground.tree.state) {
                return Err(refused(
                    "workspace_not_trashed",
                    "the folder of this workspace is not in the Trash",
                ));
            }
            let in_trash = ground.tree.in_trash.clone();
            let item = in_trash.and_then(|it| Some((PathBuf::from(it.path?), it.inode)));
            let (item, inode) = item.ok_or_else(|| {
                refused(
                    "trash_place_unknown",
                    "Goober does not know where in the Trash the folder is; drag it back to where \
                     it was, and recover the workspace then",
                )
            })?;
            let path = ground.path.clone();
            blocking(move || Ok(put_back(&item, inode, &path)?)).await?;
            service.recover_now(slot, ground, None).await
        })
        .await
    }

    /// Everything that both need.
    async fn to_recover(&self, id: String) -> Result<(Slot, Ground), WorkspaceError> {
        let tree = self.find(Table::Workspace, id).await?;
        if !tree.is_worktree {
            return Err(refused(
                "workspace_is_folder",
                "this project uses a folder that Goober did not make; put the folder back \
                 yourself",
            ));
        }
        let (slot, tree) = self.take(tree).await?;
        if !tree.is_goobers {
            return Err(refused(
                "workspace_not_ours",
                "Goober did not make this folder, so it cannot make it again",
            ));
        }
        if tree.state == WorkspaceState::Forgotten {
            return Err(refused(
                "workspace_forgotten",
                "this workspace was given up; make a new project",
            ));
        }
        Ok((slot, self.ground(tree).await?))
    }

    async fn recover_now(
        &self,
        slot: Slot,
        ground: Ground,
        setup: Option<Setup>,
    ) -> Result<WorkspaceRecovery, WorkspaceError> {
        let common_dir = &ground.repository.common_dir;
        match self.seen(common_dir, &ground.path).await? {
            Seen::Linked(linked) if linked.unfinished => Err(refused(
                "workspace_incomplete",
                "git did not finish this workspace, so some of its files can be missing; remove \
                 it, and recover it then",
            )),
            Seen::Linked(_) => {
                self.is_back(&ground.tree).await?;
                Ok(WorkspaceRecovery::Returned)
            }
            Seen::Loose(loose) => self.reattach(&ground, &loose).await,
            Seen::Other => Err(refused(
                "path_exists",
                "something else is where this workspace was; move that away first",
            )),
            Seen::Nothing => self.recreate(slot, ground, setup).await,
        }
    }

    async fn reattach(
        &self,
        ground: &Ground,
        loose: &Loose,
    ) -> Result<WorkspaceRecovery, WorkspaceError> {
        let git = self.workspaces.git();
        let tree = &ground.tree;
        // What was checked out when it went. Without that, the branch that it was
        // made on.
        let then = tree.in_trash.as_ref().map(|it| it.head());
        let then = then.filter(|it| it.branch.is_some() || it.commit.is_some());
        let head = then.clone().unwrap_or_else(|| Head {
            branch: tree.branch.clone(),
            commit: None,
        });
        git.attach(&ground.repository, loose, &head).await?;
        let branch_moved = match then {
            Some(Head {
                branch: Some(branch),
                commit: Some(commit),
            }) => {
                let now = git.commit_of(&ground.repository, &branch).await?;
                Some(now.as_deref() != Some(&commit))
            }
            // A commit does not move.
            Some(Head { branch: None, .. }) => Some(false),
            _ => None,
        };
        self.is_back(tree).await?;
        Ok(WorkspaceRecovery::Reattached { branch_moved })
    }

    /// Store that the folder is there, if it was gone.
    async fn is_back(&self, tree: &Tree) -> Result<(), WorkspaceError> {
        let tree = tree.clone();
        let done = self.workspaces.write(move |tx| {
            let was = tree.before(tx)?;
            let event = tree.table.event(Actor::User, Did::Recovered, &tree.id);
            let event = event.data("recreated", false);
            let set = vec![("trash_content_id", Value::NULL)];
            tree.step(tx, &GONE, was, set, event)
        });
        done.await?;
        Ok(())
    }

    /// Make a new folder from the branch.
    async fn recreate(
        &self,
        slot: Slot,
        ground: Ground,
        setup: Option<Setup>,
    ) -> Result<WorkspaceRecovery, WorkspaceError> {
        let tree = &ground.tree;
        let git = self.workspaces.git();
        let branch = tree.branch.clone().unwrap_or_default();
        let path = ground.path.clone();
        let place = blocking(move || Ok(Place::again(&path)?)).await?;
        let rescue = rescue_name(&tree.id);
        let cleared = git.clear_record(&ground.repository, &ground.path, &rescue);
        let (cleared, rescued) = cleared.await?;
        if cleared == Cleared::Kept {
            return Err(refused(
                "workspace_unfinished_work",
                "git is in the middle of a rebase or merge in this workspace, or has its \
                 submodules; put the folder back to go on with that, or clear git's record with \
                 `git worktree remove` first",
            ));
        }

        let was = tree.state;
        let first = tree.clone();
        let begun = self.workspaces.write(move |tx| {
            let event = first.table.event(Actor::User, Did::Recovering, &first.id);
            first.step(tx, &[was], WorkspaceState::Creating, vec![], event)
        });
        if !begun.await?.value {
            return Err(refused(
                "workspace_busy",
                "the workspace has changed just now; try again",
            ));
        }
        let made = git.remake_worktree(&ground.repository, place, &branch);
        let path = match made.await {
            Ok(made) => made.path(),
            Err(failure) if failure.left.directory => {
                self.workspaces.keep_rest(&tree.id, &failure).await;
                return Err(failure.why.into());
            }
            Err(failure) => {
                let back = tree.clone();
                let done = self.workspaces.write(move |tx| {
                    let event = back.table.event(Actor::System, Did::Kept, &back.id);
                    let event = event.data("code", "not_recovered");
                    // As it was, or missing when it had just been noticed.
                    let to = if GONE.contains(&was) {
                        was
                    } else {
                        WorkspaceState::Missing
                    };
                    back.step(tx, &[WorkspaceState::Creating], to, vec![], event)
                });
                done.await?;
                return Err(failure.why.into());
            }
        };
        self.is_made(slot, &ground, path, setup).await?;
        Ok(WorkspaceRecovery::Recreated {
            recovered_lost: vec![
                RecoveredLost::UncommittedChanges,
                RecoveredLost::UntrackedFiles,
                RecoveredLost::IgnoredFiles,
            ],
            rescued: rescued.map(|it| it.branch),
        })
    }

    /// The new folder is there. Go on with the setup, if there is to be one.
    async fn is_made(
        &self,
        slot: Slot,
        ground: &Ground,
        path: PathBuf,
        setup: Option<Setup>,
    ) -> Result<(), WorkspaceError> {
        let tree = ground.tree.clone();
        let runs = setup.is_some();
        let done = self.workspaces.write(move |tx| {
            let event = tree.table.event(Actor::User, Did::Recovered, &tree.id);
            let event = event.data("recreated", true);
            // What is in the Trash is not this workspace any more.
            let set = vec![("trash_content_id", Value::NULL)];
            let to = if runs {
                WorkspaceState::Creating
            } else {
                WorkspaceState::Ready
            };
            tree.step(tx, &[WorkspaceState::Creating], to, set, event)
        });
        done.await?;
        if let Some(setup) = setup {
            let from = &[WorkspaceState::Creating];
            let known = ground.known.clone();
            let begun = self
                .workspaces
                .begin_setup(slot, Actor::User, path, known, setup, from);
            begun.await?;
        }
        Ok(())
    }

    // Giving it up ------------------------------------------------------------

    /// Forget where a workspace is, and close its project. No file is touched.
    pub async fn forget(
        &self,
        _origin: &AppOrigin,
        id: String,
    ) -> Result<WorkspaceForgotten, WorkspaceError> {
        let service = self.clone();
        finish(async move {
            let tree = service.find(Table::Workspace, id).await?;
            service.give_up(tree).await
        })
        .await
    }

    pub(super) async fn give_up(&self, tree: Tree) -> Result<WorkspaceForgotten, WorkspaceError> {
        let (_slot, tree) = self.take(tree).await?;
        // First, because it is the only thing that can fail and matters.
        self.workspaces.delete_log(&tree.id).await?;
        let rescued = self.clear_if_gone(&tree).await;
        let done = self.workspaces.write(move |tx| {
            let states = WorkspaceState::ALL.iter().copied();
            let known: Vec<_> = states
                .filter(|it| *it != WorkspaceState::Forgotten)
                .collect();
            let event = tree.table.event(Actor::User, Did::Forgotten, &tree.id);
            let set = vec![("trash_content_id", Value::NULL)];
            if !tree.step(tx, &known, WorkspaceState::Forgotten, set, event)? {
                return Ok(());
            }
            let open = tx.query(
                "SELECT 1 FROM project WHERE id = ?1 AND state = 'open'",
                [tree.project.as_str()],
                |_| Ok(()),
            )?;
            if !open.is_empty() {
                let row = RowChange::update(
                    "project",
                    [("id", (&tree.project).into())],
                    [
                        ("state", ProjectState::Closed.as_str().into()),
                        ("updated_seq", Value::SEQ),
                    ],
                );
                let event = NewEvent::new(Actor::User, "project.closed", "project", &tree.project);
                tx.append(event.row(row))?;
            }
            Ok(())
        });
        done.await?;
        Ok(WorkspaceForgotten { rescued })
    }

    /// Clear git's record of a folder that is gone, so that the branch can be
    /// checked out elsewhere. Forgetting does not depend on it.
    async fn clear_if_gone(&self, tree: &Tree) -> Option<String> {
        if !tree.is_worktree || !tree.is_goobers || !GONE.contains(&tree.state) {
            return None;
        }
        let ground = self.ground(tree.clone()).await.ok()?;
        let seen = self.seen(&ground.repository.common_dir, &ground.path).await;
        // Without the folder around it, the whole drive may be missing, and come
        // back with the workspace on it.
        let around = ground.path.parent()?.to_owned();
        if !matches!(seen, Ok(Seen::Nothing)) || !around.is_dir() {
            return None;
        }
        let git = self.workspaces.git();
        let rescue = rescue_name(&tree.id);
        let cleared = git.clear_record(&ground.repository, &ground.path, &rescue);
        match cleared.await {
            Ok((_, rescued)) => rescued.map(|it| it.branch),
            Err(why) => {
                tracing::warn!(workspace = %tree.id, why = why.code, "could not clear git's record");
                None
            }
        }
    }

    /// Delete the branch of a workspace whose folder is gone, if all its commits
    /// are in what it was made from.
    pub async fn delete_merged_branch(
        &self,
        _origin: &AppOrigin,
        id: String,
    ) -> Result<Empty, WorkspaceError> {
        let service = self.clone();
        finish(async move {
            let tree = service.find(Table::Workspace, id).await?;
            if !tree.is_worktree || !tree.is_goobers {
                return Err(refused(
                    "workspace_not_ours",
                    "Goober did not make a branch for this workspace",
                ));
            }
            let (_slot, tree) = service.take(tree).await?;
            let ground = service.ground(tree).await?;
            let tree = ground.tree.clone();
            let git = service.workspaces.git();
            let branch = tree.branch.as_deref().unwrap_or_default();
            let base = tree.base_ref.as_deref().unwrap_or_default();
            // One that was opened is what it was made from.
            if base.strip_prefix("refs/heads/") == Some(branch) {
                return Err(refused(
                    "workspace_not_ours",
                    "this branch was there before the workspace, so it stays",
                ));
            }
            git.delete_merged_branch(&ground.repository, branch, base)
                .await?;
            let done = service.workspaces.write(move |tx| {
                let event = tree.table.event(Actor::User, Did::BranchDeleted, &tree.id);
                tx.append(event)?;
                Ok(())
            });
            done.await?;
            Ok(Empty {})
        })
        .await
    }
}
