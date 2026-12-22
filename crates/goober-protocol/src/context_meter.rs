//! How much of what it can read each agent of a conversation has to read.
//!
//! Numbers, ids and the names of models. Nothing in here is text from a
//! conversation, a persona or a task.

use serde::{Deserialize, Serialize};
#[cfg(test)]
use ts_rs::TS;

/// Parameters of `context.meter`. Without a thread it is about the main line.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
#[cfg_attr(test, derive(TS), ts(export, export_to = "context_meter.ts"))]
pub struct ReadContext {
    pub session_id: String,
    #[serde(default)]
    #[cfg_attr(test, ts(optional))]
    pub thread_id: Option<String>,
}

/// The answer of `context.meter`: one reading for each agent that can reply, in
/// the order in which they take part.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(test, derive(TS), ts(export, export_to = "context_meter.ts"))]
pub struct ContextMeter {
    pub agents: Vec<ContextReading>,
}

/// What one agent would be sent now.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(test, derive(TS), ts(export, export_to = "context_meter.ts"))]
pub struct ContextReading {
    pub agent_id: String,
    pub provider: String,
    pub model: String,
    /// How many tokens the model can read at most. Null when nobody knows, and
    /// then there is no share to speak of either.
    pub window: Option<u64>,
    pub tokens: u64,
    pub basis: ContextBasis,
    /// The count of the provider that `tokens` is, or that the estimate goes on
    /// from. Null for an estimate without one.
    pub count: Option<ContextCount>,
    /// Null before the first reply that the provider took on.
    pub last_reply: Option<LastReply>,
    /// Time to suggest a new session.
    pub nearly_full: bool,
    pub parts: ContextParts,
}

/// Where the number of tokens comes from.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
#[cfg_attr(test, derive(TS), ts(export, export_to = "context_meter.ts"))]
pub enum ContextBasis {
    /// The provider counted it for the last reply, and nothing but that reply
    /// came after it. The reply itself is not in it yet.
    Counted,
    /// Goober's own.
    Estimate,
}

/// What a provider said about the prompt of a reply.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(test, derive(TS), ts(export, export_to = "context_meter.ts"))]
pub struct ContextCount {
    pub tokens: u64,
    /// When that reply began, in milliseconds since 1970.
    pub at: i64,
}

/// The last reply of an agent in this conversation.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(test, derive(TS), ts(export, export_to = "context_meter.ts"))]
pub struct LastReply {
    /// When it began, in milliseconds since 1970.
    pub at: i64,
    /// The provider said how long the prompt was.
    pub counted: bool,
}

/// About how many tokens each part has. Together they are exactly `tokens`. No
/// provider counts them one by one, so they are Goober's estimate also when the
/// whole was counted.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(test, derive(TS), ts(export, export_to = "context_meter.ts"))]
pub struct ContextParts {
    /// The persona, and how to read the conversation.
    pub instructions: u64,
    /// What the user says about themselves.
    pub profile: u64,
    pub conversation: u64,
    /// What came back from threads.
    pub threads: u64,
    /// Tasks and decisions.
    pub plan: u64,
}
