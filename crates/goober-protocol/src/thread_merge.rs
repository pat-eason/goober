//! Ending a thread: its result comes back, goes on in a session of its own, or
//! is let go.

use serde::{Deserialize, Serialize};
#[cfg(test)]
use ts_rs::TS;

use crate::chat::{Message, ProviderProblem};
use crate::threads::Thread;
use crate::workspace::StoredText;

/// How a thread ended that was not let go.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
#[cfg_attr(test, derive(TS), ts(export, export_to = "thread_merge.ts"))]
pub enum MergeMode {
    /// A text that the user confirmed.
    Recap,
    /// Everything that was said in it.
    Full,
    /// A note in a new session.
    Handoff,
}

impl MergeMode {
    /// As it is stored.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Recap => "recap",
            Self::Full => "full",
            Self::Handoff => "handoff",
        }
    }

    pub fn from_name(name: &str) -> Option<Self> {
        let all = [Self::Recap, Self::Full, Self::Handoff];
        all.into_iter().find(|it| it.as_str() == name)
    }
}

/// The answer of `thread.merge.preview`: what ending the thread now would do.
/// Nothing is changed and nothing is sent.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(test, derive(TS), ts(export, export_to = "thread_merge.ts"))]
pub struct MergePreview {
    /// The thread itself.
    pub thread: Thread,
    /// Where the result goes: a thread, or null for the main line.
    pub into: Option<Thread>,
    /// The line it branched from is over, so it goes further up.
    pub rerouted: bool,
    /// Threads that branched from this one and stay behind. From then on what
    /// comes out of them goes to `into`.
    pub open_children: Vec<Thread>,
    /// What bringing back everything adds.
    pub messages: u32,
    /// About how many tokens that is, for every later reply there.
    pub tokens: u64,
    /// Messages that wait for their turn in the thread. They would never have
    /// one.
    pub waiting: u32,
    /// `thread_busy` or `merge_target_busy`, when nothing can be confirmed
    /// because an agent is writing.
    pub busy: Option<String>,
    /// What a draft costs. Null when no agent could write one.
    pub draft: Option<DraftPrices>,
}

/// What an agent can be asked to write for the user.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(test, derive(TS), ts(export, export_to = "thread_merge.ts"))]
pub struct DraftPrices {
    /// Who would write it: the agent that spoke last.
    pub agent_id: String,
    /// The most each can cost. Null for a model without a price, or when a plan
    /// pays.
    pub recap_micro_usd: Option<u64>,
    pub handoff_micro_usd: Option<u64>,
    /// A plan of the user's pays: each is one request and has no amount.
    pub on_plan: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
#[cfg_attr(test, derive(TS), ts(export, export_to = "thread_merge.ts"))]
pub enum DraftKind {
    Recap,
    Handoff,
}

/// Parameters of `thread.merge.draft`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
#[cfg_attr(test, derive(TS), ts(export, export_to = "thread_merge.ts"))]
pub struct DraftMerge {
    /// The thread.
    pub id: String,
    pub kind: DraftKind,
    /// The amount the user was shown, or null if the price was not known. If it
    /// could cost more by now, nothing is sent.
    pub shown_micro_usd: Option<u64>,
    /// What `on_plan` was. Left out, it is false.
    #[serde(default)]
    #[cfg_attr(test, ts(optional))]
    pub shown_on_plan: Option<bool>,
}

/// A proposal. It is stored nowhere and no agent is shown it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(test, derive(TS), ts(export, export_to = "thread_merge.ts"))]
pub struct MergeDraft {
    /// Pass it to `thread.merge.confirm`, so that it can tell whether the user
    /// has changed the text.
    pub draft_id: String,
    pub agent_id: String,
    /// What there is of it, also when the provider broke off.
    pub text: String,
    /// The model came to its end by itself.
    pub complete: bool,
    pub problem: Option<ProviderProblem>,
}

/// Parameters of `thread.merge.confirm`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
#[cfg_attr(test, derive(TS), ts(export, export_to = "thread_merge.ts"))]
pub struct ConfirmMerge {
    /// The thread.
    pub id: String,
    /// The `seq` of the preview or of the draft that the user was shown. If
    /// something in the thread has changed since, nothing is done.
    pub seq: u64,
    pub how: ConfirmHow,
}

/// What the user confirmed.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "mode", rename_all = "snake_case")]
#[cfg_attr(test, derive(TS), ts(export, export_to = "thread_merge.ts"))]
pub enum ConfirmHow {
    Recap(ConfirmRecap),
    Full(ConfirmFull),
    Handoff(ConfirmHandoff),
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
#[cfg_attr(test, derive(TS), ts(export, export_to = "thread_merge.ts"))]
pub struct ConfirmRecap {
    /// Where the user was told it goes. Null for the main line.
    pub into_thread_id: Option<String>,
    pub text: String,
    /// Null when there was no draft.
    pub draft_id: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
#[cfg_attr(test, derive(TS), ts(export, export_to = "thread_merge.ts"))]
pub struct ConfirmFull {
    /// Where the user was told it goes. Null for the main line.
    pub into_thread_id: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
#[cfg_attr(test, derive(TS), ts(export, export_to = "thread_merge.ts"))]
pub struct ConfirmHandoff {
    pub text: String,
    /// Null when there was no draft.
    pub draft_id: Option<String>,
    /// What the new session is called, if anything.
    pub title: Option<String>,
}

/// The answer of `thread.merge.confirm`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(test, derive(TS), ts(export, export_to = "thread_merge.ts"))]
pub struct Merged {
    /// The thread, which is over now.
    pub thread: Thread,
    /// What came out of it. After a handoff its session is the new one.
    pub message: Message,
}

/// What a message is that came out of a thread.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(test, derive(TS), ts(export, export_to = "thread_merge.ts"))]
pub struct MergeNotice {
    /// The thread. Its messages are still there: with the mode `full` they are
    /// what this message says, and its own `body` is empty.
    pub thread_id: String,
    pub mode: MergeMode,
    /// The words that Goober puts above it for the agents. Show them as they
    /// are, as plain text.
    pub notice: String,
    /// What the thread was called when it ended.
    pub title: Option<StoredText>,
    /// How many messages came back with the mode `full`.
    pub messages: u32,
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn what_the_user_confirmed_on_the_wire() {
        let how = |value| serde_json::from_value::<ConfirmHow>(value);
        let recap = json!({
            "mode": "recap", "into_thread_id": null, "text": "Beans.", "draft_id": null,
        });
        let parsed = how(recap.clone()).expect("parses");
        assert_eq!(serde_json::to_value(parsed).expect("serialize"), recap);
        assert!(how(json!({"mode": "full", "into_thread_id": "x"})).is_ok());
        for bad in [
            json!({"mode": "discard"}),
            json!({"mode": "recap", "into_thread_id": null}),
            json!({"mode": "full", "into_thread_id": null, "text": "x"}),
        ] {
            assert!(how(bad.clone()).is_err(), "{bad}");
        }
    }

    #[test]
    fn the_stored_mode_is_the_one_on_the_wire() {
        for name in ["recap", "full", "handoff"] {
            let mode = MergeMode::from_name(name).expect("a mode");
            assert_eq!(mode.as_str(), name);
            assert_eq!(serde_json::to_value(mode).expect("serialize"), name);
        }
    }
}
