//! The LiteLLM proxy that a user runs: where it is, its key and its models.
//!
//! The address and the key go in together, because a key is good for one address
//! only. No method gives the key back.

use serde::{Deserialize, Serialize};
#[cfg(test)]
use ts_rs::TS;

use crate::chat::ProviderProblem;
use crate::workspace::SecretText;

/// Parameters of `litellm.check`. Cannot be printed: what somebody types can
/// have a password in it, which is one reason to refuse it.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
#[cfg_attr(test, derive(TS), ts(export, export_to = "litellm.ts"))]
pub struct CheckAddress {
    pub address: String,
}

/// Parameters of `litellm.set`. It needs `key` or `no_key`, also for an address
/// that was used before. Cannot be printed, like the one above.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
#[cfg_attr(
    test,
    derive(TS),
    ts(export, export_to = "litellm.ts", optional_fields)
)]
pub struct SetLiteLlm {
    pub address: String,
    #[serde(default)]
    #[cfg_attr(test, ts(as = "Option<String>", optional))]
    pub key: Option<SecretText>,
    /// True when the proxy needs none.
    #[serde(default)]
    pub no_key: Option<bool>,
}

/// Parameters of `litellm.set_models`: all of them, not only new ones.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
#[cfg_attr(test, derive(TS), ts(export, export_to = "litellm.ts"))]
pub struct SetLiteLlmModels {
    pub models: Vec<String>,
}

/// An address that text and a key may go to.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(test, derive(TS), ts(export, export_to = "litellm.ts"))]
pub struct LiteLlmAddress {
    /// All of it, in its one spelling. Show this before a key is entered.
    pub address: String,
    /// Without the scheme, such as `localhost:4000`.
    pub short: String,
    pub on_this_mac: bool,
    pub encrypted: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
#[cfg_attr(test, derive(TS), ts(export, export_to = "litellm.ts"))]
pub enum LiteLlmKey {
    /// There is one, for this address.
    Kept,
    /// The user said that the proxy needs none.
    NotNeeded,
    /// Nothing is sent before there is one, or the user says that none is
    /// needed.
    Missing,
}

/// The answer of `litellm.get`, `litellm.set` and `litellm.remove`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(test, derive(TS), ts(export, export_to = "litellm.ts"))]
pub struct LiteLlmSetup {
    /// Null when the user has entered none.
    pub place: Option<LiteLlmAddress>,
    /// For the address in `place`, and null without one.
    pub key: Option<LiteLlmKey>,
}

/// The answer of `litellm.list_models`: what the proxy says it has.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(test, derive(TS), ts(export, export_to = "litellm.ts"))]
pub struct LiteLlmModels {
    /// Who was asked.
    pub address: String,
    /// Only names that a model can have here, each once.
    pub models: Vec<String>,
    /// How many others there were.
    pub left_out: u64,
    /// Null when the proxy answered and took the key.
    pub problem: Option<ProviderProblem>,
}
