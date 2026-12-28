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
//! the user where it is. They also stay when the user has said or started
//! something there by then, and `workspace.recover` tries it again.

use std::io::Write;
use std::path::{Path, PathBuf};

use goober_protocol::workspace::{NewWorktree, WorkspaceState};
use goober_store::{Actor, Id};
use goober_worktree::{
    self as tree, Base, Existing, Place, Repository, Start, find_record, folder_name,
};
use tokio::sync::OwnedMutexGuard;

use crate::services::workspace::{
    NewProject, Pending, PlannedWorktree, Provisioner, Rows, WorkspaceError, Worktree, words,
};

use super::repositories::Known;
use super::setup::Slot;
use super::state::{self, CREATE_FAILED, Why};
use super::{ProjectWorkspaces, blocking, log, refused};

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
        let begins = if request.existing_branch.is_some() {
            let name = existing.unwrap_or_default();
            let it = git.existing(&found, &name).await?;
            self.on_existing(&found, usual, it).await?
        } else {
            let base = request.base_ref.as_deref().or(usual);
            let base = git.base(&found, base).await?;
            git.check_branch(&found, &branch).await?;
            Begins::anew(branch, base)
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
                branch: begins.branch.clone(),
                base_ref: begins.base.name.clone(),
                base_commit: begins.base_commit.clone(),
            },
            new: begins.at(&found, place),
            request,
            repository: known,
            // Its id was made for this.
            slot: slot.ok_or_else(|| refused("workspace_busy", "try again"))?,
            held,
        })
    }

    async fn on_existing(
        &self,
        repository: &Repository,
        usual: Option<&str>,
        it: Existing,
    ) -> Result<Begins, WorkspaceError> {
        // What has changed on it began where it left the others, and not where it
        // is now.
        let git = self.git();
        let base_commit = git.left_at(repository, &it.from.commit, usual).await?;
        Ok(Begins {
            base_commit,
            start: if it.is_fetched {
                Start::Fetched
            } else {
                Start::Existing
            },
            branch: it.branch,
            base: it.from,
        })
    }

    /// The same as was asked for once, for a worktree that is still not made.
    pub(in crate::services) async fn begins(
        &self,
        known: &Known,
        repository: &Repository,
        Asked {
            branch,
            base_ref,
            instead,
        }: Asked,
    ) -> Result<Begins, WorkspaceError> {
        let git = self.git();
        // The branch itself, or the one of a remote that it was to follow.
        let is_its_own = base_ref == format!("refs/heads/{branch}")
            || (base_ref.starts_with("refs/remotes/") && base_ref.ends_with(&format!("/{branch}")));
        if instead.is_none() && is_its_own {
            match git.existing(repository, &base_ref).await {
                Ok(it) if it.branch == branch => {
                    let usual = known.default_base_ref();
                    return self.on_existing(repository, usual, it).await;
                }
                Err(why) if base_ref.starts_with("refs/heads/") => return Err(why.into()),
                // It was a new one with such a name, and git says below what is
                // wrong with that.
                _ => {}
            }
        }
        let branch = match instead {
            Some(other) => words::short("branch", &other, tree::BRANCH_BYTES)?.unwrap_or_default(),
            None => branch,
        };
        let base = git.base(repository, Some(&base_ref)).await?;
        git.check_branch(repository, &branch).await?;
        Ok(Begins::anew(branch, base))
    }
}

/// What was asked for once.
pub(in crate::services) struct Asked {
    pub(in crate::services) branch: String,
    /// In full, as it was stored.
    pub(in crate::services) base_ref: String,
    /// The name of a new branch that the user wants in its place.
    pub(in crate::services) instead: Option<String>,
}

/// The branch that a worktree gets, and where that comes from.
#[derive(Debug, Clone)]
pub(in crate::services) struct Begins {
    pub(in crate::services) branch: String,
    /// What has changed in it is counted from here.
    pub(in crate::services) base_commit: String,
    base: Base,
    start: Start,
}

impl Begins {
    fn anew(branch: String, base: Base) -> Self {
        Self {
            branch,
            base_commit: base.commit.clone(),
            base,
            start: Start::New,
        }
    }

    pub(in crate::services) fn at(
        self,
        repository: &Repository,
        place: Place,
    ) -> tree::NewWorktree {
        tree::NewWorktree {
            repository: repository.clone(),
            place,
            branch: self.branch,
            base: self.base,
            start: self.start,
        }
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
            Err(failure) if failure.left.nothing() => {
                // Before anybody hears of it. If the project does not stay, this
                // goes with it.
                service.keep_words(&workspace, failure.said).await;
                return Err(failure.why.into());
            }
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
    /// Keep what git printed when it could not make a worktree, where the user
    /// reads what a setup has printed. It can hold as much as that can, so it is
    /// in no event and in no other log.
    async fn keep_words(&self, workspace: &Id, said: String) {
        if said.trim().is_empty() {
            return;
        }
        let home = std::env::var_os("HOME").map(PathBuf::from);
        let said = without_home(&said, home.as_deref());
        let (data_dir, id) = (self.inner.data_dir.clone(), workspace.clone());
        let write = move || {
            let log = log::begin(&data_dir, &id);
            let written = log.and_then(|mut it| it.write_all(said.as_bytes()));
            written.map_err(|_| refused("setup_log_not_written", ""))
        };
        if blocking(write).await.is_err() {
            tracing::warn!(%workspace, "could not keep what git said about a workspace");
        }
    }

    /// Something is left of a worktree that was not made, and nobody can be sure
    /// that it is safe to remove. Or the project stays without it. Say so.
    pub(in crate::services) async fn keep_rest(&self, workspace: &Id, failure: &tree::Failure) {
        self.keep_words(workspace, failure.said.clone()).await;
        let (left, id) = (failure.left, workspace.clone());
        let why = Why::from(failure.why.code);
        tracing::warn!(
            %workspace,
            why = why.code,
            directory = left.directory,
            branch = left.branch,
            "a workspace was not made"
        );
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

/// The path of the home folder has the name of the user in it and says nothing
/// here, so it is written as in a shell.
fn without_home(text: &str, home: Option<&Path>) -> String {
    let home = home.and_then(Path::to_str).unwrap_or_default();
    let home = home.trim_end_matches('/');
    if home.is_empty() {
        return text.to_owned();
    }
    // Another folder can begin or end with the same letters.
    let goes_on = |it: char| it.is_alphanumeric() || "-_.".contains(it);
    let mut all = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(at) = rest.find(home) {
        let (before, after) = (&rest[..at], &rest[at + home.len()..]);
        all.push_str(before);
        let is_part = before.ends_with(goes_on) || after.starts_with(goes_on);
        all.push_str(if is_part { home } else { "~" });
        rest = after;
    }
    all.push_str(rest);
    all
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_home_folder_is_not_named() {
        let home = Some(Path::new("/homes/ada"));
        for (text, short) in [
            ("fatal: /homes/ada/shop/.git", "fatal: ~/shop/.git"),
            ("'/homes/ada' and '/homes/ada/x'", "'~' and '~/x'"),
            ("file:///homes/ada/x", "file://~/x"),
            // Somebody else's, and none at all.
            ("/homes/adam/x", "/homes/adam/x"),
            ("/homes/ada-old/x", "/homes/ada-old/x"),
            ("/Volumes/homes/ada/x", "/Volumes/homes/ada/x"),
            ("nothing", "nothing"),
        ] {
            assert_eq!(without_home(text, home), short);
        }
        let text = "/homes/ada/x";
        assert_eq!(without_home(text, None), text);
        assert_eq!(without_home(text, Some(Path::new("/"))), text);
        assert_eq!(without_home(text, Some(Path::new("/homes/ada/"))), "~/x");
    }
}
