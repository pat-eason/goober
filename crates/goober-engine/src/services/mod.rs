//! What the engine can do. Each service is one file here and one line below.

use std::path::Path;

use crate::Secrets;
use crate::database::Database;
use crate::registry::Registry;
use crate::subscriptions::Subscriptions;

use chat::Chat;
use search::Search;
use terminal::Terminals;
use workspace::Workspace;

pub mod chat;
mod engine;
mod events;
pub mod search;
pub mod terminal;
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
}

impl Context {
    pub(crate) fn new(database: Database, secrets: Secrets, data_dir: &Path) -> Self {
        let subscriptions = Subscriptions::new(database.clone());
        let workspace = Workspace::new(database.clone(), data_dir);
        let chat = Chat::new(database.clone(), subscriptions.clone(), secrets.clone());
        Self {
            terminals: Terminals::new(database.clone(), data_dir),
            search: Search::new(database.clone(), workspace.clone(), chat.clone()),
            workspace,
            chat,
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
    terminal::register(&mut registry, context);
    registry
}
