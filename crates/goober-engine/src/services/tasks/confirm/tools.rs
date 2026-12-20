//! What has to be known of a coding tool to write a text for it.

use std::sync::{Arc, OnceLock};

use goober_store::Value;
use goober_tasks::envelope::Mentions;

use crate::services::tasks::TaskError;

/// A coding tool, by the id that its adapter has.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct Tool {
    pub id: String,
    pub mentions: Mentions,
}

/// None for an id that no adapter has.
type Ask = dyn Fn(&str) -> Option<Mentions> + Send + Sync;

/// Asks the adapters. Until somebody says how, nothing is known of any tool, and
/// the text is made so that it is harmless for all. Copies are the same.
#[derive(Clone, Default)]
pub struct Tools {
    ask: Arc<OnceLock<Box<Ask>>>,
}

impl Tools {
    /// Say how to ask, once, before the engine serves anybody.
    pub fn ask_by(&self, ask: impl Fn(&str) -> Option<Mentions> + Send + Sync + 'static) {
        let _ = self.ask.set(Box::new(ask));
    }

    pub(super) fn find(&self, id: &str) -> Result<Tool, TaskError> {
        let known = match self.ask.get() {
            Some(ask) => ask(id),
            None => Value::token(id).ok().map(|_| Mentions::WrittenOut),
        };
        let mentions = known.ok_or_else(|| {
            TaskError::refused("tool_unknown", "tool: there is no such coding tool")
        })?;
        Ok(Tool {
            id: id.to_owned(),
            mentions,
        })
    }
}
