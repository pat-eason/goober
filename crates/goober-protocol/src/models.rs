//! The models that Goober knows by name, to pick one for an agent.
//!
//! Every model can be used, also one that is not in here. The list comes with
//! the app, so it gets old, and `as_of` says how old it is. For a ChatGPT plan OpenAI
//! is asked instead, when somebody is signed in and the user wants to see the list.

use serde::{Deserialize, Serialize};
#[cfg(test)]
use ts_rs::TS;

use crate::chat::ModelRates;

/// Parameters of `models.list`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
#[cfg_attr(test, derive(TS), ts(export, export_to = "models.ts"))]
pub struct ListModels {
    /// `anthropic`, `openai`, `fireworks`, `claude_plan` or `chatgpt`. The list of
    /// `litellm` is empty: what a proxy calls its models is up to whoever runs it.
    pub provider: String,
    /// Only for `chatgpt`: OpenAI may be asked, with the user's sign-in. For when the
    /// user has opened the list or wants to look again, and never for a start or for a
    /// page that is only looked at. Left out, the answer is what Goober knows by then.
    #[serde(default)]
    #[cfg_attr(test, ts(optional))]
    pub ask: Option<bool>,
}

/// The answer of `models.list`, in the order in which people see it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(test, derive(TS), ts(export, export_to = "models.ts"))]
pub struct ModelList {
    pub models: Vec<ListedModel>,
    /// Only for `chatgpt`, and only when there is no list: the code of why.
    /// `chatgpt_not_asked` when nobody has asked OpenAI yet, one of those that hold back
    /// an agent, such as `chatgpt_signed_out` or `plan_limits_not_set`, or that of an
    /// error of the request.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(test, ts(optional))]
    pub missing: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(test, derive(TS), ts(export, export_to = "models.ts"))]
pub struct ListedModel {
    /// The provider's own id. This is what an agent stores.
    pub id: String,
    /// What the provider calls it, in at most 40 characters. With `chatgpt` it is the
    /// id where OpenAI gives no name that can be shown.
    pub name: String,
    /// True for one model of each provider: the one to start with. For none of
    /// `chatgpt`, because OpenAI doesn't say which that would be.
    pub usual: bool,
    /// The day on which this was read, such as `2026-12-15`.
    pub as_of: String,
    /// What it costs now. A price that the user entered goes before the one that
    /// came with Goober. Null for a plan, which has no price for a model.
    pub rates: Option<ModelRates>,
}
