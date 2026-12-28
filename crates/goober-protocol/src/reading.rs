//! Agents that read the files of a project.
//!
//! They can list folders and read text files of their own project, and change
//! nothing. What they read goes to their provider, so nobody reads anything
//! before the user was told and has said yes. Nothing here has the text of a
//! file in it: not a message, not an event, not an answer.

use serde::{Deserialize, Serialize};
#[cfg(test)]
use ts_rs::TS;

/// Whether the agents of a project may read its files.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
#[cfg_attr(test, derive(TS), ts(export, export_to = "reading.ts"))]
pub enum AgentReading {
    /// Nobody has told the user yet, so they may not. The first answer to that
    /// is `project.set_agent_reading`.
    NotTold,
    On,
    Off,
}

impl AgentReading {
    /// As it is stored.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::NotTold => "not_told",
            Self::On => "on",
            Self::Off => "off",
        }
    }

    pub fn from_name(name: &str) -> Option<Self> {
        let all = [Self::NotTold, Self::On, Self::Off];
        all.into_iter().find(|it| it.as_str() == name)
    }
}

/// Parameters of `project.set_agent_reading`: what the user said when they saw
/// who gets what the agents read. From then on it counts for every reply that is
/// not finished, also for one that is being written.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
#[cfg_attr(test, derive(TS), ts(export, export_to = "reading.ts"))]
pub struct SetAgentReading {
    pub id: String,
    pub on: bool,
}

/// The answer of `project.agent_reading`: all that there is to tell the user
/// before they say yes or no.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(test, derive(TS), ts(export, export_to = "reading.ts"))]
pub struct ProjectReading {
    pub agent_reading: AgentReading,
    /// Who gets what is read, each of them once: the providers of the agents
    /// that can read files, or of whom nobody knows yet.
    pub places: Vec<ReadingPlace>,
    /// The agents that are in the project and in its channel.
    pub agents: Vec<AgentFiles>,
}

/// Where what an agent reads is sent.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(test, derive(TS), ts(export, export_to = "reading.ts"))]
pub struct ReadingPlace {
    /// The provider, by name.
    pub provider: String,
    /// The address of the user's proxy, which passes it on to somebody else.
    /// Null for a company, and for a proxy without an address yet.
    pub address: Option<String>,
}

/// Whether an agent can read files, as far as that is a matter of its model. The
/// answer of `agent.file_access` and `agent.try_files_again`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(test, derive(TS), ts(export, export_to = "reading.ts"))]
pub struct AgentFiles {
    pub agent_id: String,
    pub place: ReadingPlace,
    pub model: String,
    pub can_read: CanRead,
    /// Why not. Null for the others.
    pub why_not: Option<WhyNotRead>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
#[cfg_attr(test, derive(TS), ts(export, export_to = "reading.ts"))]
pub enum CanRead {
    Yes,
    No,
    /// Nobody has seen it use a tool. It is given them, and goes on without them
    /// if that is refused.
    Unknown,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
#[cfg_attr(test, derive(TS), ts(export, export_to = "reading.ts"))]
pub enum WhyNotRead {
    /// Its company has no tools for this model on the way that Goober takes. For
    /// now that is so for every agent on a plan.
    Route,
    /// It refused when it was given tools. `agent.try_files_again` forgets that.
    Refused,
}

/// What an agent has read for one reply, in numbers.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(test, derive(TS), ts(export, export_to = "reading.ts"))]
pub struct ReplyReading {
    /// How often it has looked at something by now. While the reply is being
    /// written this says how far it is.
    pub rounds: u32,
    /// Different files that it was given text of. `message.files_read` has their
    /// names.
    pub files: u32,
    /// Different folders that it was given a list of.
    pub folders: u32,
}

/// The answer of `message.files_read`, in the order in which the agent looked.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(test, derive(TS), ts(export, export_to = "reading.ts"))]
pub struct FilesRead {
    pub read: Vec<FileRead>,
    /// The message was deleted for good, and the names with it.
    pub purged: bool,
}

/// One file or folder that an agent was given something of. Characters that
/// nobody would see are written out.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(test, derive(TS), ts(export, export_to = "reading.ts"))]
pub struct FileRead {
    /// Which folder of the project, by its name.
    pub repository: String,
    /// From there on. Empty for that folder itself.
    pub path: String,
    pub is_folder: bool,
    /// Which lines, for a file. Those that follow each other are one entry.
    pub lines: Vec<LinesRead>,
}

/// From the first of these lines to the last, counted from 1.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(test, derive(TS), ts(export, export_to = "reading.ts"))]
pub struct LinesRead {
    pub from: u32,
    pub to: u32,
}

/// For a question in the middle of a reply that can take several requests.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(test, derive(TS), ts(export, export_to = "reading.ts"))]
pub struct ReplySoFar {
    /// Null before its first request.
    pub message_id: Option<String>,
    /// Different files that the agent was given text of.
    pub files: u32,
    /// What the reply has cost so far. Null when that is not known.
    pub spent_micro_usd: Option<u64>,
    /// The most that it costs to have the answer now, with what the agent has
    /// seen. That is `burst.answer_now`. Null when it can't be asked for.
    pub answer_micro_usd: Option<u64>,
}
