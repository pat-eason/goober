//! What the engine can do. Each service is one file here and one line below.

use std::path::Path;

use crate::Secrets;
use crate::database::Database;
use crate::registry::Registry;
use crate::subscriptions::Subscriptions;

use chat::Chat;
use project_workspace::ProjectWorkspaces;
use search::Search;
use settings::Settings;
use terminal::Terminals;
use threads::Threads;
use workspace::Workspace;

pub mod chat;
mod engine;
mod events;
pub mod project_workspace;
pub mod project_workspace_runner;
pub mod search;
pub mod settings;
pub mod terminal;
pub mod threads;
pub mod workspace;

/// What services are made of.
#[derive(Clone)]
pub struct Context {
    pub database: Database,
    pub subscriptions: Subscriptions,
    pub secrets: Secrets,
    pub terminals: Terminals,
    pub workspace: Workspace,
    pub chat: Chat,
    pub search: Search,
    pub project_workspaces: ProjectWorkspaces,
    pub settings: Settings,
    pub threads: Threads,
}

impl Context {
    pub(crate) fn new(database: Database, secrets: Secrets, data_dir: &Path) -> Self {
        let subscriptions = Subscriptions::new(database.clone());
        let workspace = Workspace::new(database.clone(), data_dir);
        let chat = Chat::new(database.clone(), subscriptions.clone(), secrets.clone());
        let threads = Threads::new(database.clone());
        Self {
            terminals: Terminals::new(database.clone(), data_dir),
            search: Search::new(
                database.clone(),
                workspace.clone(),
                chat.clone(),
                threads.clone(),
            ),
            workspace,
            chat,
            threads,
            project_workspaces: ProjectWorkspaces::new(database.clone(), data_dir),
            settings: Settings::new(database.clone()),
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
    search::register(&mut registry, context);
    threads::register(&mut registry, &context.threads);
    terminal::register(&mut registry, context);
    settings::register(&mut registry, &context.settings);
    project_workspace::register(&mut registry, &context.project_workspaces);
    registry
}
