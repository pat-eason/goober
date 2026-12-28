//! The models that Goober knows by name, to pick one for an agent.
//!
//! Every model can be used, also one that is not in here. The list comes with
//! the app, so it gets old, and `as_of` says how old it is.

use serde::{Deserialize, Serialize};
#[cfg(test)]
use ts_rs::TS;

use crate::chat::ModelRates;

/// Parameters of `models.list`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
#[cfg_attr(test, derive(TS), ts(export, export_to = "models.ts"))]
pub struct ListModels {
    /// `anthropic`, `openai`, `fireworks` or `claude_plan`. The list of `litellm` is
    /// empty: what a proxy calls its models is up to whoever runs it.
    pub provider: String,
}

/// The answer of `models.list`, in the order in which people see it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(test, derive(TS), ts(export, export_to = "models.ts"))]
pub struct ModelList {
    pub models: Vec<ListedModel>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(test, derive(TS), ts(export, export_to = "models.ts"))]
pub struct ListedModel {
    /// The provider's own id. This is what an agent stores.
    pub id: String,
    /// What the provider calls it. At most 40 characters.
    pub name: String,
    /// True for one model of each provider: the one to start with.
    pub usual: bool,
    /// The day on which this was read, such as `2026-12-15`.
    pub as_of: String,
    /// What it costs now. A price that the user entered goes before the one that
    /// came with Goober. Null for a plan, which has no price for a model.
    pub rates: Option<ModelRates>,
}
