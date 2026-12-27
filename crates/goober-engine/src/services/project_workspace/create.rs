//! Making the worktree of a new project.
//!
//! The order of things, and what is left when the engine or the machine stops
//! in between:
//!
//! | Step | On the disk | In the database |
//! |---|---|---|
//! | `plan` looks at everything | Nothing new | Nothing new |
//! | The rows are stored | Nothing new | The workspace is `creating` |
//! | The directory, the branch, the worktree | Some of it | The same |
//! | The setup begins | The whole worktree | `setup_running`, or `ready` |
//!
//! The next engine finds a workspace that is `creating`, and looks at what there
//! is: see `check`.
//!
//! When a step fails, what was made is taken back, and then the rows are. If
//! something cannot be taken back, the rows stay as well: they are what tells
//! the user where it is.

use std::path::{Path, PathBuf};

use goober_protocol::workspace::{NewWorktree, WorkspaceState};
use goober_store::{Actor, Id};
use goober_worktree::{self as tree, Place, Start, find_record, folder_name};
use tokio::sync::OwnedMutexGuard;

use crate::services::workspace::{
    NewProject, Pending, PlannedWorktree, Provisioner, Rows, WorkspaceError, Worktree, words,
};

use super::repositories::Known;
use super::setup::Slot;
use super::state::{self, CREATE_FAILED, Why};
use super::{ProjectWorkspaces, blocking, refused};

/// Branches that Goober makes are named `goober/<project>`.
const PREFIX: &str = "goober/";

/// The most that is read of the name of a branch that is there.
const REF_BYTES: usize = 1000;

impl Provisioner for ProjectWorkspaces {
    fn root(&self) -> Pending<'_, PathBuf> {
        Box::pin(self.root_to_avoid())
    }

    fn plan(&self, new: NewProject) -> Pending<'_, Box<dyn PlannedWorktree>> {
        Box::pin(async move {
            let planned = self.settle(new).await?;
            Ok(Box::new(planned) as Box<dyn PlannedWorktree>)
        })
    }

    fn let_go(&self, workspace: Id) -> Pending<'_, ()> {
        Box::pin(self.let_go_of(workspace))
    }
}

/// Everything is settled, and nobody else can change the repository through
/// Goober until this is gone.
struct Planned {
    service: ProjectWorkspaces,
    actor: Actor,
    request: NewWorktree,
    repository: Known,
    new: tree::NewWorktree,
    worktree: Worktree,
    slot: Slot,
    held: OwnedMutexGuard<()>,
}

/// A name for something called `name`, with a part of its id in case that has
/// no letter that can be used.
fn folder(name: &str, kind: &str, id: &Id) -> Result<String, WorkspaceError> {
    let end = id.as_str()[20..].to_ascii_lowercase();
    Ok(folder_name(name, &format!("{kind}-{end}"))?)
}

impl ProjectWorkspaces {
    async fn settle(&self, new: NewProject) -> Result<Planned, WorkspaceError> {
        let request = new.worktree;
        let name = folder(&new.name, "project", &new.project)?;
        let existing = match &request.existing_branch {
            Some(_) if request.branch.is_some() || request.base_ref.is_some() => {
                return Err(refused(
                    "branch_invalid",
                    "existing_branch: a branch that is there has a name and a place to start \
                     from already, so leave out branch and base_ref",
                ));
            }
            Some(branch) => words::short("existing_branch", branch, REF_BYTES)?,
            None => None,
        };
        let branch = match &request.branch {
            Some(branch) => {
                let most = tree::BRANCH_BYTES;
                words::short("branch", branch, most)?.unwrap_or_default()
            }
            None => format!("{PREFIX}{name}"),
        };

        let known = self.known(request.repository_id.clone()).await?;
        let common_dir = known.common_dir.clone().unwrap_or_default();
        let patience = self.limits().repository;
        let held = self.inner.locks.hold(&common_dir, patience).await?;
        // It can have been removed or changed while this waited.
        let known = self.known(request.repository_id.clone()).await?;
        let found = self.at_hand(&known).await?;
        let git = self.git();
        let usual = known.default_base_ref();
        let (start, branch, base) = if request.existing_branch.is_some() {
            let name = existing.unwrap_or_default();
            let it = git.existing(&found, &name).await?;
            let start = if it.is_fetched {
                Start::Fetched
            } else {
                Start::Existing
            };
            (start, it.branch, it.from)
        } else {
            let base = request.base_ref.as_deref().or(usual);
            let base = git.base(&found, base).await?;
            git.check_branch(&found, &branch).await?;
            (Start::New, branch, base)
        };
        // What has changed on it began where it left the others, and not where
        // it is now.
        let base_commit = match start {
            Start::New => base.commit.clone(),
            _ => git.left_at(&found, &base.commit, usual).await?,
        };

        let root = self.root_to_use().await?;
        let group = folder(known.name(), "repository", &known.id)?;
        let (claimed, checkouts) = self
            .read(|r| {
                let claimed = r.rows("SELECT path FROM path_claim", [], |row| row.get(0))?;
                let sql = "SELECT main_path FROM repository WHERE main_path IS NOT NULL";
                let checkouts = r.rows(sql, [], |row| row.get(0))?;
                Ok::<(Vec<String>, Vec<String>), _>((claimed, checkouts))
            })
            .await?;
        let top = name.clone();
        let place = blocking(move || {
            let place = Place::find(&root, &group, &top)?;
            let path = place.path();
            check_free(&path, &common_dir, &claimed, &checkouts)?;
            Ok(place)
        });
        let place = place.await?;

        let text = |path: &Path| path.to_str().map(str::to_owned);
        let path = text(&place.path()).ok_or_else(|| {
            refused(
                "workspace_root_invalid",
                "the folder for workspaces has a path that is not text",
            )
        })?;
        let slot = self.inner.busy.take(&new.workspace)?;
        Ok(Planned {
            service: self.clone(),
            actor: new.actor,
            worktree: Worktree {
                repository: known.id.clone(),
                name,
                path,
                branch: branch.clone(),
                base_ref: base.name.clone(),
                base_commit,
            },
            new: tree::NewWorktree {
                repository: found,
                place,
                branch,
                base,
                start,
            },
            request,
            repository: known,
            // Its id was made for this.
            slot: slot.ok_or_else(|| refused("workspace_busy", "try again"))?,
            held,
        })
    }
}

/// Whether nobody has this path, not even somebody whose folder is gone for the
/// moment.
fn check_free(
    path: &Path,
    common_dir: &Path,
    claimed: &[String],
    checkouts: &[String],
) -> Result<(), WorkspaceError> {
    // Git would call it an untracked folder of that checkout.
    if checkouts.iter().any(|checkout| path.starts_with(checkout)) {
        return Err(refused(
            "workspace_root_in_repository",
            "the folder for workspaces is inside the main checkout of a repository; choose \
             another one",
        ));
    }
    if claimed.iter().any(|it| Path::new(it) == path) {
        return Err(refused(
            "path_exists",
            "name: another project, which may be closed, has a workspace with this name",
        ));
    }
    if find_record(common_dir, path)?.is_some() {
        return Err(refused(
            "path_exists",
            "name: git still has a record of a worktree with this name; `git worktree list` \
             shows it",
        ));
    }
    Ok(())
}

impl PlannedWorktree for Planned {
    fn worktree(&self) -> &Worktree {
        &self.worktree
    }

    fn create(self: Box<Self>) -> Pending<'static, ()> {
        Box::pin(async move {
            // In a task of its own: when the engine ends, it gives up waiting
            // for requests sooner than git may need to clean up.
            let made = tokio::spawn(self.make()).await;
            made.unwrap_or_else(|_| {
                // The rows stay, and the next engine looks at what there is.
                tracing::error!("making a workspace failed in the middle");
                Ok(())
            })
        })
    }
}

impl Planned {
    async fn make(self: Box<Self>) -> Result<(), WorkspaceError> {
        let Planned {
            service,
            actor,
            request,
            repository,
            new,
            slot,
            held,
            ..
        } = *self;
        let workspace = slot.workspace().clone();
        let made = match service.git().make_worktree(&new).await {
            Ok(made) => made,
            Err(failure) if failure.left.nothing() => return Err(failure.why.into()),
            Err(failure) => {
                service.keep_rest(&workspace, &failure).await;
                return Ok(());
            }
        };
        // The repository has changed as far as it will.
        drop(held);
        let from = &[WorkspaceState::Creating];
        let setup = request.setup;
        let begun = service.begin_setup(slot, actor, made.path(), repository, setup, from);
        if let Err(err) = begun.await {
            // The worktree is there, so its rows have to stay. The next engine
            // looks at what is still `creating`.
            tracing::error!(%err, "could not store that a workspace was made");
        }
        Ok(())
    }
}

impl ProjectWorkspaces {
    /// Something is left of a worktree that was not made, and nobody can be sure
    /// that it is safe to remove. Say so.
    pub(in crate::services) async fn keep_rest(&self, workspace: &Id, failure: &tree::Failure) {
        let (left, id) = (failure.left, workspace.clone());
        let why = Why::from(failure.why.code);
        tracing::warn!(%workspace, why = why.code, "a workspace was not made, and some is left");
        let done = self.write(move |tx| {
            let event = why.add_to(state::event(Actor::System, CREATE_FAILED, &id));
            let event = event
                .data("directory_left", left.directory)
                .data("branch_left", left.branch);
            // Without its folder, it is like one whose folder went away: the
            // branch is there to make it again from.
            let to = if left.directory {
                WorkspaceState::SetupFailed
            } else {
                WorkspaceState::Missing
            };
            state::step(tx, &id, &[WorkspaceState::Creating], to, event)
        });
        if let Err(err) = done.await {
            tracing::error!(%err, "could not store what is left of a workspace");
        }
    }
}
