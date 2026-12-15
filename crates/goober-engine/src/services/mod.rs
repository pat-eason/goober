//! What the engine can do. Each service is one file here and one line below.

use crate::database::Database;
use crate::registry::Registry;
use crate::subscriptions::Subscriptions;

mod engine;
mod events;

/// What services are made of.
#[derive(Clone)]
pub struct Context {
    pub database: Database,
    pub subscriptions: Subscriptions,
}

impl Context {
    pub(crate) fn new(database: Database) -> Self {
        Self {
            subscriptions: Subscriptions::new(database.clone()),
            database,
        }
    }
}

/// Every service of the engine.
pub(crate) fn all(context: &Context) -> Registry {
    let mut registry = Registry::default();
    engine::register(&mut registry);
    events::register(&mut registry, &context.subscriptions);
    registry
}
