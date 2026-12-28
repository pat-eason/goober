//! The profile, agents, channels, projects, sessions and API keys.
//!
//! Each command is a method of [`Workspace`] that takes who asks for it. The
//! methods of the protocol are in [`register`] and nowhere else, and there the
//! one who asks is the user. Whoever acts for somebody else calls the same
//! command with another [`Actor`].
//!
//! Three rules hold for all of them:
//!
//! - What a command decides, it decides inside its transaction. Transactions
//!   run one at a time, so of two clients that ask for the same handle or the
//!   same folder at the same moment, the second finds the first one's row and
//!   gets a typed error.
//! - Names, handles, paths and longer texts are content. An event, a log line
//!   and an error say which field is meant, never what is in it.
//! - An answer and the `seq` that comes with it are read in one transaction.

use std::path::{Path, PathBuf};
use std::sync::{Arc, OnceLock};

use goober_protocol::chat::AddSessionAgent;
use goober_protocol::message::{Empty, ErrorBody};
use goober_protocol::plan_documents::SetAgentPlanDocuments;
use goober_protocol::workspace::{
    ById, CreateAgent, CreateChannel, CreateProject, CreateSession, ListAll, ListChannels,
    ListProjects, ListRecent, ListSessions, MoveProject, RenameProject, RenameSession, SecretName,
    SetChannelAgents, SetLook, SetProjectAgents, SetSecret, UpdateAgent, UpdateChannel,
    UpdateProfile, UpdateProject,
};
use goober_store::{Actor, Committed, Reader, WriteTx};

use crate::connection::AppOrigin;
use crate::database::Database;
use crate::registry::Registry;

use super::Context;

mod agents;
mod arrange;
mod begun;
mod channels;
mod error;
pub(super) mod folders;
mod participants;
mod profile;
mod projects;
mod provision;
pub(super) mod purge;
mod purge_channel;
mod recent;
pub(super) mod rows;
pub(super) mod run_titles;
pub(super) mod secrets;
mod session_agents;
mod sessions;
pub(crate) mod words;

pub use error::WorkspaceError;
pub use participants::{Participant, Participants, participants};
pub(super) use projects::find as find_project;
pub use provision::{NewProject, Pending, PlannedWorktree, Provisioner, Worktree};
pub use rows::Rows;
pub(super) use rows::{Window, same, some_text, text, versioned};
pub(super) use sessions::{FirstWords, said};
pub(super) use sessions::{create as create_session, find as find_session};
pub(super) use words::{first_in_thread, short};

pub(super) use purge::outcome as purge_outcome;

use folders::Ground;

/// The commands and queries of this service. Copies are the same service.
#[derive(Clone)]
pub struct Workspace {
    inner: Arc<Inner>,
    /// Whoever calls it inside the engine gets titles of sessions and nothing
    /// that was said in them. See [`Workspace::for_app`].
    first_words: FirstWords,
}

struct Inner {
    database: Database,
    ground: Ground,
    worktrees: OnceLock<Arc<dyn Provisioner>>,
}

impl Workspace {
    pub(crate) fn new(database: Database, data_dir: &Path) -> Self {
        Self {
            inner: Arc::new(Inner {
                database,
                ground: Ground::new(data_dir),
                worktrees: OnceLock::new(),
            }),
            first_words: FirstWords::UNTOLD,
        }
    }

    /// The same service, whose answers also say how a session without a title
    /// began. No tool can get there: only a request of the app has an origin.
    pub(super) fn for_app(&self, origin: &AppOrigin) -> Self {
        Self {
            first_words: FirstWords::for_app(origin),
            ..self.clone()
        }
    }

    /// Say who makes worktrees. Until then a project that needs one is refused
    /// with `workspace_kind_unavailable`.
    ///
    /// # Panics
    ///
    /// When somebody does already, which is a mistake in the engine.
    pub fn provide_worktrees(&self, provisioner: Arc<dyn Provisioner>) {
        let first = self.inner.worktrees.set(provisioner).is_ok();
        assert!(first, "worktrees are provided twice");
    }

    /// Where worktrees are made, if somebody makes them.
    async fn worktrees_root(&self) -> Result<Option<PathBuf>, WorkspaceError> {
        match self.inner.worktrees.get() {
            Some(provisioner) => provisioner.root().await.map(Some),
            None => Ok(None),
        }
    }

    /// Whether somebody makes worktrees.
    pub(crate) fn has_worktrees(&self) -> bool {
        self.inner.worktrees.get().is_some()
    }

    async fn read<T: Send + 'static>(
        &self,
        job: impl FnOnce(&Reader<'_>) -> Result<T, WorkspaceError> + Send + 'static,
    ) -> Result<T, WorkspaceError> {
        self.inner.database.run(move |store| store.read(job)).await
    }

    async fn write<T: Send + 'static>(
        &self,
        job: impl FnOnce(&mut WriteTx<'_>) -> Result<T, WorkspaceError> + Send + 'static,
    ) -> Result<Committed<T>, WorkspaceError> {
        self.inner.database.run(move |store| store.write(job)).await
    }
}

/// Everything the app can ask this service for. The app acts for the user.
#[rustfmt::skip]
pub(super) fn register(registry: &mut Registry, context: &Context) {
    const USER: Actor = Actor::User;
    let mut on = Methods { registry, workspace: context.workspace.clone() };

    on.add("profile.get", |it, _: Empty| async move { it.profile().await });
    on.add("profile.update", |it, p: UpdateProfile| async move { it.update_profile(USER, p).await });
    on.add("profile.purge_about", |it, _: Empty| async move { it.purge_about(USER).await });

    on.add("agent.create", |it, p: CreateAgent| async move { it.create_agent(USER, p).await });
    on.add("agent.get", |it, p: ById| async move { it.agent(p.id).await });
    on.add("agent.list", |it, p: ListAll| async move { it.agents(p).await });
    on.add("agent.update", |it, p: UpdateAgent| async move { it.update_agent(USER, p).await });
    on.add_with_origin("agent.set_plan_documents", |it, origin, p: SetAgentPlanDocuments| async move { it.set_plan_documents(&origin, p).await });
    on.add("agent.archive", |it, p: ById| async move { it.archive_agent(USER, p.id).await });
    on.add("agent.restore", |it, p: ById| async move { it.restore_agent(USER, p.id).await });
    on.add("agent.purge_persona", |it, p: ById| async move { it.purge_persona(USER, p.id).await });

    on.add("channel.create", |it, p: CreateChannel| async move { it.create_channel(USER, p).await });
    on.add("channel.get", |it, p: ById| async move { it.channel(p.id).await });
    on.add("channel.list", |it, p: ListChannels| async move { it.channels(p).await });
    on.add("channel.set_agents", |it, p: SetChannelAgents| async move { it.set_channel_agents(USER, p).await });
    on.add("channel.update", |it, p: UpdateChannel| async move { it.update_channel(USER, p).await });
    on.add("channel.set_look", |it, p: SetLook| async move { it.set_channel_look(USER, p).await });
    on.add("channel.archive", |it, p: ById| async move { it.archive_channel(USER, p.id).await });
    on.add("channel.restore", |it, p: ById| async move { it.restore_channel(USER, p.id).await });
    on.add("channel.purge", |it, p: ById| async move { it.purge_channel(USER, p.id).await });

    on.add_with_origin("project.create", |it, origin, p: CreateProject| async move { it.create_project(Some(&origin), USER, p).await });
    on.add("project.get", |it, p: ById| async move { it.project(p.id).await });
    on.add("project.list", |it, p: ListProjects| async move { it.projects(p).await });
    on.add("project.rename", |it, p: RenameProject| async move { it.rename_project(USER, p).await });
    on.add("project.close", |it, p: ById| async move { it.close_project(USER, p.id).await });
    on.add("project.reopen", |it, p: ById| async move { it.reopen_project(USER, p.id).await });
    let chat = context.chat.clone();
    on.add("project.purge", move |it, p: ById| { let chat = chat.clone(); async move { it.purge_project(USER, &chat, p.id).await } });
    on.add("project.update", |it, p: UpdateProject| async move { it.update_project(USER, p).await });
    on.add("project.set_look", |it, p: SetLook| async move { it.set_project_look(USER, p).await });
    on.add("project.move", |it, p: MoveProject| async move { it.move_project(USER, p).await });
    on.add("project.set_agents", |it, p: SetProjectAgents| async move { it.set_project_agents(USER, p).await });

    on.add("session.create", |it, p: CreateSession| async move { it.create_session(USER, p).await });
    on.add("session.get", |it, p: ById| async move { it.session(p.id).await });
    on.add("session.list", |it, p: ListSessions| async move { it.sessions(p).await });
    on.add("session.recent", |it, p: ListRecent| async move { it.recent_sessions(p).await });
    on.add("session.rename", |it, p: RenameSession| async move { it.rename_session(USER, p).await });
    on.add("session.close", |it, p: ById| async move { it.close_session(USER, p.id).await });
    on.add("session.archive", |it, p: ById| async move { it.archive_session(USER, p.id).await });
    on.add("session.reopen", |it, p: ById| async move { it.reopen_session(USER, p.id).await });
    on.add_with_origin("session.add_agent", |it, origin, p: AddSessionAgent| async move { it.add_session_agent(&origin, USER, p).await });

    // Not about the database, so they are no commands of `Workspace`.
    let keys = context.secrets.clone();
    on.add("secrets.set", move |_, p: SetSecret| secrets::set(keys.clone(), p));
    let keys = context.secrets.clone();
    on.add("secrets.exists", move |_, p: SecretName| secrets::exists(keys.clone(), p));
    let keys = context.secrets.clone();
    on.add("secrets.delete", move |_, p: SecretName| secrets::delete(keys.clone(), p));
}

struct Methods<'a> {
    registry: &'a mut Registry,
    workspace: Workspace,
}

impl Methods<'_> {
    fn add<P, R, F, Fut>(&mut self, name: &'static str, job: F)
    where
        P: serde::de::DeserializeOwned + Send + 'static,
        R: serde::Serialize,
        F: Fn(Workspace, P) -> Fut + Send + Sync + 'static,
        Fut: Future<Output = Result<R, WorkspaceError>> + Send + 'static,
    {
        let workspace = self.workspace.clone();
        self.registry
            .method(name, move |origin: AppOrigin, params: P| {
                let done = job(workspace.for_app(&origin), params);
                async move { done.await.map_err(ErrorBody::from) }
            });
    }

    /// For a command that takes the proof that the app asked for it.
    fn add_with_origin<P, R, F, Fut>(&mut self, name: &'static str, job: F)
    where
        P: serde::de::DeserializeOwned + Send + 'static,
        R: serde::Serialize,
        F: Fn(Workspace, AppOrigin, P) -> Fut + Send + Sync + 'static,
        Fut: Future<Output = Result<R, WorkspaceError>> + Send + 'static,
    {
        let workspace = self.workspace.clone();
        self.registry
            .method(name, move |origin: AppOrigin, params: P| {
                let done = job(workspace.for_app(&origin), origin, params);
                async move { done.await.map_err(ErrorBody::from) }
            });
    }
}
