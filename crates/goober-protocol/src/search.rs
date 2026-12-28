//! Finding things by the words in them.

use serde::{Deserialize, Serialize};
#[cfg(test)]
use ts_rs::TS;

use crate::chat::{Burst, Message, UsageSession};
use crate::plan_documents::PlanDocument;
use crate::threads::Thread;
use crate::workspace::{Agent, AgentDetails, ChatChannel, Project, Session, StoredText};

/// How much a search takes and gives.
pub struct SearchLimits;

impl SearchLimits {
    /// Code points of a search text that are looked at. The rest is ignored.
    pub const TEXT: usize = 256;
    /// Words, separated by spaces, that are looked for. The rest is ignored.
    pub const TERMS: usize = 8;
    /// The most results of one kind.
    pub const HITS: u32 = 50;
    /// Results of one kind when the request does not say.
    pub const USUAL_HITS: u32 = 10;
}

/// What can be found.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
#[cfg_attr(test, derive(TS), ts(export, export_to = "search.ts"))]
pub enum SearchKind {
    Session,
    Thread,
    Message,
    Project,
    Channel,
    Agent,
    /// The path of a file in a workspace. What is in files is not searched.
    File,
    /// The title and the newest text of a plan document. No older version is
    /// found, and nothing that waits in it.
    PlanDocument,
}

impl SearchKind {
    pub const ALL: [Self; 8] = [
        Self::Session,
        Self::Thread,
        Self::Message,
        Self::Project,
        Self::Channel,
        Self::Agent,
        Self::File,
        Self::PlanDocument,
    ];

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Session => "session",
            Self::Thread => "thread",
            Self::Message => "message",
            Self::Project => "project",
            Self::Channel => "channel",
            Self::Agent => "agent",
            Self::File => "file",
            Self::PlanDocument => "plan_document",
        }
    }

    pub fn from_name(name: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|it| it.as_str() == name)
    }
}

/// Parameters of `search.query`.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
#[cfg_attr(test, derive(TS), ts(export, export_to = "search.ts", optional_fields))]
pub struct SearchQuery {
    /// What was typed. No character in it has a special meaning.
    pub text: String,
    /// Only these. Left out, all of them.
    #[serde(default)]
    pub kinds: Option<Vec<SearchKind>>,
    /// Left out, everywhere.
    #[serde(default)]
    pub scope: Option<SearchScope>,
    /// How many of each kind.
    #[serde(default)]
    pub limit: Option<u32>,
    /// The project that the user is in. Copies of one repository have the same
    /// files, so of those that match as well, the ones of this project come first.
    #[serde(default)]
    pub near: Option<String>,
}

/// Parameters of `search.add_files`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
#[cfg_attr(test, derive(TS), ts(export, export_to = "search.ts"))]
pub struct AddFiles {
    /// The workspace, or a worktree that a build has for itself.
    pub workspace_id: String,
}

/// Where to look. Agents belong to no channel and no project, so they are found
/// only without a scope.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
#[cfg_attr(test, derive(TS), ts(export, export_to = "search.ts"))]
pub enum SearchScope {
    /// The channel itself, its projects and everything in them.
    Channel(String),
    /// The project itself and everything in it.
    Project(String),
}

/// The answer of `search.query`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(test, derive(TS), ts(export, export_to = "search.ts"))]
pub struct SearchResults {
    pub seq: u64,
    /// The group with the best result first. Its first hit is the best of all.
    pub groups: Vec<SearchGroup>,
    /// The index is being built again, so something can be missing.
    pub rebuilding: bool,
}

/// What was found of one kind, the best first.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(test, derive(TS), ts(export, export_to = "search.ts"))]
pub struct SearchGroup {
    pub kind: SearchKind,
    /// How many there are, also those that are not in `hits`.
    pub total: u64,
    pub hits: Vec<SearchHit>,
}

/// One result. Pass its kind and `id` to `search.preview` for more.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(test, derive(TS), ts(export, export_to = "search.ts"))]
pub struct SearchHit {
    /// Of a file it is the id of its workspace, a slash and its path.
    pub id: String,
    /// The title or name. Null for a message.
    pub title: Option<MarkedText>,
    /// For a message the part of it that matches, for an agent its handle, for
    /// a file its path, and for a project, a channel or a plan document the part
    /// of its purpose or text that matches, if one does.
    pub excerpt: Option<MarkedText>,
    /// `open`, `closed` or `archived` for a session, a project, a channel and
    /// an agent. The status of a thread, the state of a message, for a file the
    /// state of its workspace, and `active` or `archived` for a plan document.
    pub state: String,
    /// Where it is. Null where it is no part of one, and for the thing itself.
    pub channel_id: Option<String>,
    pub project_id: Option<String>,
    /// Of a plan document the session whose plan it is in.
    pub session_id: Option<String>,
    pub session_title: Option<StoredText>,
    /// How the session began that a message or thread is in, when it has no
    /// title. Like [`Session::first_words`], and only for the app as well.
    pub session_first_words: Option<String>,
    /// The thread that a message is in.
    pub thread_id: Option<String>,
    /// Of a message, like [`Message::author`]. Of a plan document who wrote its
    /// newest version: `user`, `agent`, `assistant`, or `outside` for a tool that
    /// is connected to Goober.
    pub author: Option<String>,
    /// Which agent that is, if it is one.
    pub agent_id: Option<String>,
    /// Milliseconds since 1970. Null for a file.
    pub created_at: Option<i64>,
}

/// One line of text and what in it matches.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(test, derive(TS), ts(export, export_to = "search.ts"))]
pub struct MarkedText {
    /// As somebody wrote it, so it can hold characters that hide or reorder
    /// text. Line breaks have become spaces. An ellipsis stands for what was
    /// left out.
    pub text: String,
    /// In order, without overlaps.
    pub marks: Vec<Mark>,
}

/// A part of a text, counted as JavaScript counts the `length` of a string:
/// `text.slice(start, end)`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(test, derive(TS), ts(export, export_to = "search.ts"))]
pub struct Mark {
    pub start: u32,
    pub end: u32,
}

/// Parameters of `search.preview`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
#[cfg_attr(test, derive(TS), ts(export, export_to = "search.ts"))]
pub struct PreviewOf {
    pub kind: SearchKind,
    /// The `id` of a hit.
    pub id: String,
}

/// What to show beside a result. It comes from the same places as the answers
/// of `session.get`, `message.get` and the others, so a text that was purged is
/// `"purged"` here as well.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
#[cfg_attr(test, derive(TS), ts(export, export_to = "search.ts"))]
pub enum SearchPreview {
    Session {
        session: Session,
        /// What is going on in its main line. The `question` is what it waits
        /// for.
        burst: Option<Burst>,
        last_message: Option<Message>,
        usage: UsageSession,
    },
    Thread {
        thread: Thread,
        session: Session,
        /// What is going on in the thread.
        burst: Option<Burst>,
        last_message: Option<Message>,
    },
    Message {
        message: Message,
        /// The agent that wrote it, if one did.
        author: Option<Agent>,
        session: Session,
        thread: Option<Thread>,
    },
    Project {
        project: Project,
        /// The newest ones.
        sessions: Vec<Session>,
        /// There are others.
        more: bool,
    },
    Channel {
        channel: ChatChannel,
        /// The oldest ones.
        projects: Vec<Project>,
        more: bool,
    },
    Agent {
        agent: AgentDetails,
        today: AgentToday,
    },
    File {
        name: String,
        /// From the folder of the workspace.
        path: String,
        workspace_id: String,
        /// The state of the workspace.
        state: String,
        project: Project,
    },
    PlanDocument {
        document: PlanDocument,
        /// How the newest text begins, with hidden characters written out. Ask
        /// `docs.get` for all of it.
        text: String,
        /// There is more.
        more: bool,
        /// The one whose plan it is in.
        session: Option<Session>,
    },
}

/// What an agent did on this calendar day.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(test, derive(TS), ts(export, export_to = "search.ts"))]
pub struct AgentToday {
    pub replies: u64,
    /// Includes the most that requests under way can cost.
    pub cost_micro_usd: u64,
    /// Requests whose cost nobody knows, so it is not in the amount.
    pub unpriced: u64,
    /// All requests to a plan. Some of them can be in `unpriced` as well.
    pub plan_requests: u64,
}

/// The answer of `search.rebuild`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(test, derive(TS), ts(export, export_to = "search.ts"))]
pub struct SearchRebuild {
    /// False when one was going on already.
    pub started: bool,
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn requests_on_the_wire() {
        let query: SearchQuery = serde_json::from_value(json!({
            "text": "x", "kinds": ["file"], "scope": {"channel": "c"},
        }))
        .expect("parse");
        assert_eq!(query.kinds, Some(vec![SearchKind::File]));
        assert_eq!(query.scope, Some(SearchScope::Channel("c".to_owned())));
        for bad in [
            json!({"text": "x", "kinds": ["secret"]}),
            json!({"text": "x", "scope": {"agent": "a"}}),
            json!({"text": "x", "more": 1}),
        ] {
            assert!(serde_json::from_value::<SearchQuery>(bad).is_err());
        }
    }

    #[test]
    fn every_kind_has_one_name() {
        for kind in SearchKind::ALL {
            assert_eq!(
                serde_json::to_value(kind).expect("serialize"),
                kind.as_str()
            );
            assert_eq!(SearchKind::from_name(kind.as_str()), Some(kind));
        }
    }
}
