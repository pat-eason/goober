//! What the engine can do. Each service is one file here and one line below.

use std::path::Path;

use crate::Secrets;
use crate::database::Database;
use crate::registry::Registry;
use crate::subscriptions::Subscriptions;

use chat::Chat;
use project_workspace::ProjectWorkspaces;
use workspace::Workspace;

pub mod chat;
mod engine;
mod events;
pub mod project_workspace;
pub mod project_workspace_runner;
pub mod workspace;

/// What services are made of.
#[derive(Clone)]
pub struct Context {
    pub database: Database,
    pub subscriptions: Subscriptions,
    pub secrets: Secrets,
    pub workspace: Workspace,
    pub chat: Chat,
    pub project_workspaces: ProjectWorkspaces,
}

impl Context {
    pub(crate) fn new(database: Database, secrets: Secrets, data_dir: &Path) -> Self {
        let subscriptions = Subscriptions::new(database.clone());
        Self {
            workspace: Workspace::new(database.clone(), data_dir),
            chat: Chat::new(database.clone(), subscriptions.clone(), secrets.clone()),
            project_workspaces: ProjectWorkspaces::new(database.clone(), data_dir),
            subscriptions,
            database,
            secrets,
        }
    }
}

/// Every service of the engine.
pub(crate) fn all(context: &Context) -> Registry {
    let mut registry = Registry::default();
    engine::register(&mut registry);
    events::register(&mut registry, &context.subscriptions);
    workspace::register(&mut registry, context);
    chat::register(&mut registry, &context.chat);
    project_workspace::register(&mut registry, &context.project_workspaces);
    registry
}
