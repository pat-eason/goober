//! Side conversations that branch from a message.

use serde::{Deserialize, Serialize};
#[cfg(test)]
use ts_rs::TS;

use crate::thread_merge::MergeMode;
use crate::workspace::StoredText;

/// The most there can be of something here.
pub struct ThreadLimits;

impl ThreadLimits {
    /// How deep threads can branch from threads. One that branches from the main
    /// line has depth 1. An agent in a thread reads everything above it too, so
    /// each level makes a reply dearer.
    pub const DEPTH: u32 = 16;
}

/// A conversation that branched from a message of the main line of a session, or
/// of another thread.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(test, derive(TS), ts(export, export_to = "threads.ts"))]
pub struct Thread {
    pub id: String,
    pub session_id: String,
    /// Null when it branched from the main line.
    pub parent_thread_id: Option<String>,
    /// The message it branched from, which is in the parent itself and not in
    /// what the parent inherited. Null when nothing had been said there.
    pub fork_message_id: Option<String>,
    /// The `place` of that message. What the agents see of the parent in this
    /// thread is everything up to and with this place.
    pub fork_place: Option<u64>,
    /// 1 for a thread of the main line.
    pub depth: u32,
    pub title: Option<StoredText>,
    /// How the user began in it, on one line, for a thread without a title, and
    /// without the agents that the message is for when something comes after
    /// them. As with a session it is something they said, so only the app gets
    /// it, from the methods that begin with `thread.` and `search.`. For
    /// everybody else it is null. Null as well with a title, and where nothing
    /// that the user said is left. It can have characters in it that nobody can
    /// see: show those.
    pub first_words: Option<String>,
    pub status: ThreadStatus,
    /// How it came back or went on. Null while it is not over, and when it was
    /// let go.
    pub merge_mode: Option<MergeMode>,
    /// `review` when comments on files opened it. Null when the user did.
    pub origin: Option<String>,
    /// Milliseconds since 1970, UTC.
    pub created_at: i64,
}

/// What a thread is there for now.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
#[cfg_attr(test, derive(TS), ts(export, export_to = "threads.ts"))]
pub enum ThreadStatus {
    Open,
    /// The user put it aside. Nothing can be sent in it until it is open again.
    Parked,
    /// What came out of it is in the conversation it branched from.
    Merged,
    /// The user let it go.
    Discarded,
    /// It went on in a session of its own.
    HandedOff,
}

impl ThreadStatus {
    /// As it is stored.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Open => "open",
            Self::Parked => "parked",
            Self::Merged => "merged",
            Self::Discarded => "discarded",
            Self::HandedOff => "handed_off",
        }
    }

    pub fn from_name(name: &str) -> Option<Self> {
        use ThreadStatus::{Discarded, HandedOff, Merged, Open, Parked};
        let all = [Open, Parked, Merged, Discarded, HandedOff];
        all.into_iter().find(|it| it.as_str() == name)
    }

    /// Over for good. A parked thread is not.
    pub fn is_closed(self) -> bool {
        !matches!(self, Self::Open | Self::Parked)
    }
}

/// Parameters of `thread.fork`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
#[cfg_attr(test, derive(TS), ts(export, export_to = "threads.ts"))]
pub struct ForkThread {
    pub session_id: String,
    /// The thread that the message is in. Left out for the main line.
    #[serde(default)]
    #[cfg_attr(test, ts(optional))]
    pub parent_thread_id: Option<String>,
    /// The thread begins with everything up to and with this message.
    pub at_message_id: String,
    /// At most `LIMITS.title` code points.
    #[serde(default)]
    #[cfg_attr(test, ts(optional))]
    pub title: Option<String>,
}

/// Parameters of `thread.rename`. An empty title removes it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
#[cfg_attr(test, derive(TS), ts(export, export_to = "threads.ts"))]
pub struct RenameThread {
    pub id: String,
    /// At most `LIMITS.title` code points.
    pub title: String,
}

/// Parameters of `thread.list` and `thread.list_open`, in the order in which the
/// threads branched off.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
#[cfg_attr(test, derive(TS), ts(export, export_to = "threads.ts"))]
pub struct ListThreads {
    pub session_id: String,
    /// The `next` of the page before this one.
    #[serde(default)]
    #[cfg_attr(test, ts(optional))]
    pub after: Option<u64>,
    /// At most and by default `LIMITS.page`.
    #[serde(default)]
    #[cfg_attr(test, ts(optional))]
    pub limit: Option<u32>,
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn the_stored_name_is_the_one_on_the_wire() {
        for name in ["open", "parked", "merged", "discarded", "handed_off"] {
            let status = ThreadStatus::from_name(name).expect("a status");
            assert_eq!(status.as_str(), name);
            assert_eq!(serde_json::to_value(status).expect("serialize"), name);
            assert_eq!(
                serde_json::from_value::<ThreadStatus>(json!(name)).expect("parse"),
                status
            );
            assert_eq!(status.is_closed(), !["open", "parked"].contains(&name));
        }
        assert_eq!(ThreadStatus::from_name("gone"), None);
    }
}
