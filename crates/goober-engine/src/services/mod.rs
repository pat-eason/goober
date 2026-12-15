//! What the engine can do. Each service is one file here and one line below.

use crate::registry::Registry;

mod engine;

/// Every service of the engine.
pub fn all() -> Registry {
    let mut registry = Registry::default();
    engine::register(&mut registry);
    registry
}
