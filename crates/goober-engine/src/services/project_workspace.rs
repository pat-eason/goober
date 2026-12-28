//! Repositories, and the worktrees that projects get from them.
//!
//! - `repositories` keeps the list of repositories and what the user wants done
//!   in each new worktree.
//! - `create` makes the worktree of a new project. The project itself and its
//!   rows belong to the workspace service, which calls it.
//! - `setup` copies ignored files into it and runs the user's command there.
//! - `check` notices folders that are gone and that are back, and puts right
//!   what an engine left that did not get to finish.
//! - `root` is the folder that worktrees are made in.
//!
//! Removing workspaces and getting them back is another service,
//! `project_workspace_removal`.
//!
//! Git, paths and copying are in `goober-worktree`. This service knows nothing
//! about terminals, agents or the chat. Whether something runs in a workspace
//! can be read from the rows of those services.
//!
//! **What is never done.** The checkout of the user is not changed. No folder
//! with anything in it is deleted, whatever went wrong: what cannot be taken
//! back safely stays, and the workspace says so.
//!
//! **What is never told.** Names, paths, branches, the setup command, the copy
//! list and what a command printed are content. They are not in an event, a log
//! or an error. An error names the field, and an event has a code.

use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::Duration;

use goober_protocol::message::{Empty, ErrorBody};
use goober_protocol::project_workspace::{
    AddRepository, CheckCopyFiles, CheckWorkspaces, FetchRepository, FindPullRequest, GetSetupLog,
    RetrySetup, SetSetup, SetWorkspacesRoot, UpdateRepository, WorkspaceLimits,
};
use goober_protocol::workspace::{ById, ListAll};
use goober_store::{Actor, Committed, Id, Reader, WriteTx};
use goober_worktree::{CopyLimits, Git, GitLimits, Locks, Refused};
use tokio::sync::OwnedMutexGuard;

use crate::connection::AppOrigin;
use crate::database::Database;
use crate::registry::Registry;

use super::project_workspace_runner::ChildRunner;
use super::workspace::{Workspace, WorkspaceError};

mod check;
mod create;
mod log;
mod repositories;
mod root;
mod setup;
mod state;

use setup::Busy;

// For the service that removes workspaces.
pub(super) use create::{Asked, Begins};
pub(super) use repositories::Known;
pub(super) use setup::Slot;
pub(super) use state::{Unmade, unmade};

// For the decision inbox.
pub(super) use repositories::find as repository;
pub(super) use state::last_failure;

/// How long things may take.
#[derive(Debug, Clone, Copy)]
pub struct Limits {
    pub git: GitLimits,
    /// How long to wait while something else changes the repository.
    pub repository: Duration,
    /// What the setting for the time of a setup command counts in. A minute,
    /// except in tests.
    pub setup_minute: Duration,
    /// For looking at one folder.
    pub folder: Duration,
}

impl Default for Limits {
    fn default() -> Self {
        Self {
            git: GitLimits::default(),
            repository: Duration::from_secs(2 * 60),
            setup_minute: Duration::from_secs(60),
            folder: Duration::from_secs(5),
        }
    }
}

/// The commands and queries of this service. Copies are the same service.
#[derive(Clone)]
pub struct ProjectWorkspaces {
    inner: Arc<Inner>,
}

struct Inner {
    database: Database,
    data_dir: PathBuf,
    /// What may be changed for a test, together.
    tools: Mutex<(Git, Limits)>,
    locks: Locks,
    /// Held while something comes in from the remotes of a repository. Nobody who
    /// makes a workspace has to wait for that.
    fetches: Locks,
    /// The workspaces that something is being done in.
    busy: Busy,
    /// Those that the last engine was making when it ended.
    unfinished: Mutex<Vec<Id>>,
}

impl ProjectWorkspaces {
    pub(crate) fn new(database: Database, data_dir: &Path) -> Self {
        let limits = Limits::default();
        let busy = Busy::new();
        let git = Git::new(Arc::new(ChildRunner::new(busy.stopping())), limits.git);
        Self {
            inner: Arc::new(Inner {
                database,
                data_dir: data_dir.to_owned(),
                tools: Mutex::new((git, limits)),
                locks: Locks::default(),
                fetches: Locks::default(),
                busy,
                unfinished: Mutex::default(),
            }),
        }
    }

    /// Make the worktrees of new projects, unless somebody does already.
    pub(crate) fn serve(&self, workspace: &Workspace) {
        if !workspace.has_worktrees() {
            workspace.provide_worktrees(Arc::new(self.clone()));
        }
    }

    /// For tests, which cannot wait as long as a user.
    pub fn set_limits(&self, limits: Limits) {
        let runner = ChildRunner::new(self.inner.busy.stopping());
        let git = Git::new(Arc::new(runner), limits.git);
        *lock(&self.inner.tools) = (git, limits);
    }

    pub(super) fn git(&self) -> Git {
        lock(&self.inner.tools).0.clone()
    }

    pub(super) fn limits(&self) -> Limits {
        lock(&self.inner.tools).1
    }

    /// The right to do something in a workspace, or in a separate build
    /// worktree. None when somebody has it.
    pub(super) fn slot(&self, workspace: &Id) -> Result<Option<Slot>, WorkspaceError> {
        self.inner.busy.take(workspace)
    }

    /// Keep others from changing a repository through Goober.
    pub(super) async fn hold(
        &self,
        common_dir: &Path,
    ) -> Result<OwnedMutexGuard<()>, WorkspaceError> {
        let patience = self.limits().repository;
        Ok(self.inner.locks.hold(common_dir, patience).await?)
    }

    pub(super) async fn read<T: Send + 'static>(
        &self,
        job: impl FnOnce(&Reader<'_>) -> Result<T, WorkspaceError> + Send + 'static,
    ) -> Result<T, WorkspaceError> {
        self.inner.database.run(move |store| store.read(job)).await
    }

    pub(super) async fn write<T: Send + 'static>(
        &self,
        job: impl FnOnce(&mut WriteTx<'_>) -> Result<T, WorkspaceError> + Send + 'static,
    ) -> Result<Committed<T>, WorkspaceError> {
        self.inner.database.run(move |store| store.write(job)).await
    }
}

/// The most that is copied into a worktree.
const COPY: CopyLimits = CopyLimits {
    file: WorkspaceLimits::COPY_FILE_BYTES,
    all: WorkspaceLimits::COPY_ALL_BYTES,
};

/// Run something that can wait for a drive.
pub(super) async fn blocking<T: Send + 'static>(
    job: impl FnOnce() -> Result<T, WorkspaceError> + Send + 'static,
) -> Result<T, WorkspaceError> {
    let done = tokio::task::spawn_blocking(job).await;
    done.unwrap_or_else(|_| {
        Err(refused(
            "interrupted",
            "the engine was stopped, or failed, in the middle of this",
        ))
    })
}

impl From<Refused> for WorkspaceError {
    fn from(why: Refused) -> Self {
        Self::refused(why.code, why.message)
    }
}

pub(super) fn refused(code: &'static str, message: &'static str) -> WorkspaceError {
    WorkspaceError::refused(code, message)
}

/// Take a lock even if a thread panicked while holding it. What is behind these
/// is valid at every step.
fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Everything the app can ask this service for. The app acts for the user.
#[rustfmt::skip]
pub(super) fn register(registry: &mut Registry, service: &ProjectWorkspaces) {
    const USER: Actor = Actor::User;
    let mut on = Methods { registry, service: service.clone() };

    on.add("repository.add", |it, _, p: AddRepository| async move { it.add_repository(USER, p).await });
    on.add("repository.get", |it, _, p: ById| async move { it.repository(p.id).await });
    on.add("repository.list", |it, _, p: ListAll| async move { it.repositories(p).await });
    on.add("repository.update", |it, _, p: UpdateRepository| async move { it.update_repository(USER, p).await });
    on.add("repository.refs", |it, _, p: ById| async move { it.repository_refs(p.id).await });
    on.add("repository.fetch", |it, origin, p: FetchRepository| async move { it.fetch(&origin, p).await });
    on.add("repository.find_pull_request", |it, _, p: FindPullRequest| async move { it.find_pull_request(p).await });
    on.add("repository.check_copy_files", |it, _, p: CheckCopyFiles| async move { it.check_copy_files(p).await });
    on.add("repository.set_setup", |it, origin, p: SetSetup| async move { it.set_setup(&origin, p).await });
    on.add("repository.remove", |it, _, p: ById| async move { it.remove_repository(USER, p.id).await });

    on.add("workspace.setup_log", |it, _, p: GetSetupLog| async move { it.setup_log(p).await });
    on.add("workspace.setup_cancel", |it, _, p: ById| async move {
        it.cancel_setup(p.id).await?;
        Ok(Empty {})
    });
    on.add("workspace.setup_retry", |it, _, p: RetrySetup| async move {
        it.retry_setup(USER, p).await?;
        Ok(Empty {})
    });
    on.add("workspace.check", |it, _, p: CheckWorkspaces| async move { it.check(p).await });
    on.add("workspace.root", |it, _, _: Empty| async move { it.workspaces_root().await });
    on.add("workspace.set_root", |it, origin, p: SetWorkspacesRoot| async move { it.set_workspaces_root(&origin, p).await });
}

struct Methods<'a> {
    registry: &'a mut Registry,
    service: ProjectWorkspaces,
}

impl Methods<'_> {
    fn add<P, R, F, Fut>(&mut self, name: &'static str, job: F)
    where
        P: serde::de::DeserializeOwned + Send + 'static,
        R: serde::Serialize,
        F: Fn(ProjectWorkspaces, AppOrigin, P) -> Fut + Send + Sync + 'static,
        Fut: Future<Output = Result<R, WorkspaceError>> + Send + 'static,
    {
        let service = self.service.clone();
        self.registry
            .method(name, move |origin: AppOrigin, params: P| {
                let done = job(service.clone(), origin, params);
                async move { done.await.map_err(ErrorBody::from) }
            });
    }
}

/// Text that the user typed becomes a command here, so only the app can store
/// it. This compiles:
///
/// ```
/// use goober_engine::AppOrigin;
/// use goober_engine::project_workspace::ProjectWorkspaces;
/// use goober_protocol::project_workspace::SetSetup;
///
/// async fn store(service: &ProjectWorkspaces, origin: &AppOrigin) {
///     let _ = service.set_setup(origin, SetSetup::default()).await;
/// }
/// ```
///
/// and this, for somebody without an origin, does not:
///
/// ```compile_fail
/// use goober_engine::AppOrigin;
/// use goober_engine::project_workspace::ProjectWorkspaces;
/// use goober_protocol::project_workspace::SetSetup;
///
/// async fn store(service: &ProjectWorkspaces, origin: &AppOrigin) {
///     let _ = service.set_setup(SetSetup::default()).await;
/// }
/// ```
#[cfg(doctest)]
pub mod setup_origin {}
