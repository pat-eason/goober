//! The profile, agents, channels, projects, sessions and API keys.
//!
//! Ids are strings the engine made. Text in a request is at most as long as
//! [`Limits`] says. In the `update` methods a field that is left out stays as
//! it is, and an empty text clears a field that may be empty.

use std::fmt;

use serde::de::{Deserializer, Error, Visitor};
use serde::{Deserialize, Serialize};
#[cfg(test)]
use ts_rs::TS;
use zeroize::Zeroizing;

use crate::reading::AgentReading;

/// Text that somebody wrote: `{"text": "..."}`, or `"purged"` once it was
/// deleted for good. Show a placeholder for that. Where there never was a text
/// the field is null.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
#[cfg_attr(test, derive(TS), ts(export, export_to = "workspace.ts"))]
pub enum StoredText {
    Text(String),
    Purged,
}

/// Something as it is after the event `seq`. Whoever follows the event log from
/// there misses no change to it and is told of none twice.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(test, derive(TS), ts(export, export_to = "workspace.ts"))]
pub struct Versioned<T> {
    pub seq: u64,
    pub value: T,
}

/// Part of a list, as it is after the event `seq`.
///
/// Pages are read one at a time, so later ones can have a larger `seq`. Follow
/// the event log from the first page's.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(test, derive(TS), ts(export, export_to = "workspace.ts"))]
pub struct Page<T> {
    pub seq: u64,
    pub items: Vec<T>,
    /// Pass it as `after` to get the next page. Null on the last one.
    pub next: Option<u64>,
}

/// Parameters of the methods that are about one thing.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
#[cfg_attr(test, derive(TS), ts(export, export_to = "workspace.ts"))]
pub struct ById {
    pub id: String,
}

/// Parameters of `agent.list`.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields, default)]
#[cfg_attr(
    test,
    derive(TS),
    ts(export, export_to = "workspace.ts", optional_fields)
)]
pub struct ListAll {
    /// The `next` of the page before this one.
    pub after: Option<u64>,
    /// At most and by default `Limits::PAGE`.
    pub limit: Option<u32>,
}

/// The answer of `profile.purge_about` and `agent.purge_persona`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(test, derive(TS), ts(export, export_to = "workspace.ts"))]
pub struct TextPurge {
    /// Whether the text is gone from Goober's files too. Nothing shows it any
    /// more either way. While this is false the purge is **not done**: the
    /// engine keeps trying, and asking again says how far it is.
    pub finished: bool,
    /// Why not: `database_in_use`, `backup_not_deleted` or
    /// `database_write_failed`.
    pub blocked_by: Option<String>,
}

// The profile -----------------------------------------------------------------

/// What the user says about themselves.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(test, derive(TS), ts(export, export_to = "workspace.ts"))]
pub struct Profile {
    pub name: Option<StoredText>,
    /// What agents call them.
    pub call_me: Option<StoredText>,
    /// Every agent reads this. A session keeps the text it started with.
    pub about: Option<StoredText>,
}

/// Parameters of `profile.update`.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields, default)]
#[cfg_attr(
    test,
    derive(TS),
    ts(export, export_to = "workspace.ts", optional_fields)
)]
pub struct UpdateProfile {
    pub name: Option<String>,
    pub call_me: Option<String>,
    pub about: Option<String>,
}

// Agents ----------------------------------------------------------------------

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(test, derive(TS), ts(export, export_to = "workspace.ts"))]
pub struct Agent {
    pub id: String,
    /// Without the `@`.
    pub handle: StoredText,
    pub name: StoredText,
    /// Also the name that the provider's API key is stored under.
    pub provider: String,
    pub model: String,
    /// It keeps its handle, so that old conversations stay clear.
    pub archived: bool,
    /// Whether it can read and write the plan documents of a session while it
    /// replies there. See `agent.set_plan_documents`.
    pub plan_documents: bool,
}

/// The answer of `agent.get`. Lists leave the persona out, because it is long.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(test, derive(TS), ts(export, export_to = "workspace.ts"))]
pub struct AgentDetails {
    pub agent: Agent,
    pub persona: Option<StoredText>,
}

/// Parameters of `agent.create`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
#[cfg_attr(test, derive(TS), ts(export, export_to = "workspace.ts"))]
pub struct CreateAgent {
    /// 2 to 32 of `a-z`, `0-9`, `-` and `_`, the first a letter.
    pub handle: String,
    pub name: String,
    /// `anthropic`, `openai`, `fireworks`, `litellm`, `claude_plan` or `chatgpt`.
    pub provider: String,
    /// The provider's own id of the model.
    pub model: String,
    #[serde(default)]
    #[cfg_attr(test, ts(optional))]
    pub persona: Option<String>,
}

/// Parameters of `agent.update`.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
#[cfg_attr(
    test,
    derive(TS),
    ts(export, export_to = "workspace.ts", optional_fields)
)]
pub struct UpdateAgent {
    pub id: String,
    #[serde(default)]
    pub handle: Option<String>,
    #[serde(default)]
    pub name: Option<String>,
    #[serde(default)]
    pub provider: Option<String>,
    #[serde(default)]
    pub model: Option<String>,
    #[serde(default)]
    pub persona: Option<String>,
}

// Colours and icons -----------------------------------------------------------

/// A list of names that are stored and sent as they are written here.
macro_rules! names {
    ($(#[$about:meta])* $type:ident {
        $($(#[$note:meta])* $variant:ident = $name:literal),+ $(,)?
    }) => {
        $(#[$about])*
        #[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
        #[cfg_attr(test, derive(TS), ts(export, export_to = "workspace.ts"))]
        pub enum $type {
            $($(#[$note])* #[serde(rename = $name)] $variant),+
        }

        impl $type {
            /// All of them, in the order in which they are given out.
            pub const ALL: &'static [Self] = &[$(Self::$variant),+];
            /// What [`Self::as_str`] gives for each of them.
            pub const NAMES: &'static [&'static str] = &[$($name),+];

            pub fn as_str(self) -> &'static str {
                match self {
                    $(Self::$variant => $name),+
                }
            }

            pub fn from_name(name: &str) -> Option<Self> {
                Self::ALL.iter().copied().find(|it| it.as_str() == name)
            }
        }
    };
}

names! {
    /// The colour of a channel or project. A name, because the value depends
    /// on the palette.
    Color {
        Rose = "rose",
        Lilac = "lilac",
        Periwinkle = "periwinkle",
        Sky = "sky",
        Mint = "mint",
        Sage = "sage",
        Sand = "sand",
        Grey = "grey",
    }
}

names! {
    /// The icon of a channel or project.
    Icon {
        Cart = "cart",
        Tag = "tag",
        Card = "card",
        Leaf = "leaf",
        Rocket = "rocket",
        Bolt = "bolt",
        Book = "book",
        Layers = "layers",
        Box = "box",
        Flask = "flask",
        Shield = "shield",
        Flag = "flag",
        Chart = "chart",
        Globe = "globe",
        Compass = "compass",
        Wrench = "wrench",
        Bell = "bell",
        Camera = "camera",
    }
}

// Channels --------------------------------------------------------------------

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(test, derive(TS), ts(export, export_to = "workspace.ts"))]
pub struct ChatChannel {
    pub id: String,
    pub name: StoredText,
    /// What it is for.
    pub purpose: Option<StoredText>,
    #[cfg_attr(test, ts(as = "Color"))]
    pub color: String,
    #[cfg_attr(test, ts(as = "Icon"))]
    pub icon: String,
    /// The ids of its agents, in order. Some may be archived.
    pub agents: Vec<String>,
    /// Who answers when nobody is mentioned. Null without agents.
    pub lead: Option<String>,
    pub archived: bool,
}

/// Parameters of `channel.create`.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
#[cfg_attr(
    test,
    derive(TS),
    ts(export, export_to = "workspace.ts", optional_fields)
)]
pub struct CreateChannel {
    pub name: String,
    #[serde(default)]
    pub purpose: Option<String>,
    /// Left out, it gets the next one.
    #[serde(default)]
    #[cfg_attr(test, ts(as = "Option<Color>", optional))]
    pub color: Option<String>,
    /// Left out, it gets the next one.
    #[serde(default)]
    #[cfg_attr(test, ts(as = "Option<Icon>", optional))]
    pub icon: Option<String>,
    #[serde(default)]
    #[cfg_attr(test, ts(as = "Option<Vec<String>>", optional))]
    pub agents: Vec<String>,
    /// One of `agents`. Left out, it is the first.
    #[serde(default)]
    pub lead: Option<String>,
}

/// Parameters of `channel.list`, oldest first.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields, default)]
#[cfg_attr(
    test,
    derive(TS),
    ts(export, export_to = "workspace.ts", optional_fields)
)]
pub struct ListChannels {
    /// Archived ones too.
    #[cfg_attr(test, ts(as = "Option<bool>", optional))]
    pub with_archived: bool,
    pub after: Option<u64>,
    pub limit: Option<u32>,
}

/// Parameters of `channel.update`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
#[cfg_attr(
    test,
    derive(TS),
    ts(export, export_to = "workspace.ts", optional_fields)
)]
pub struct UpdateChannel {
    pub id: String,
    #[serde(default)]
    pub name: Option<String>,
    #[serde(default)]
    pub purpose: Option<String>,
}

/// Parameters of `channel.set_look` and `project.set_look`. What is left out
/// stays as it is.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
#[cfg_attr(
    test,
    derive(TS),
    ts(export, export_to = "workspace.ts", optional_fields)
)]
pub struct SetLook {
    pub id: String,
    #[serde(default)]
    #[cfg_attr(test, ts(as = "Option<Color>", optional))]
    pub color: Option<String>,
    #[serde(default)]
    #[cfg_attr(test, ts(as = "Option<Icon>", optional))]
    pub icon: Option<String>,
}

/// Parameters of `channel.set_agents`. Replaces the whole list.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
#[cfg_attr(test, derive(TS), ts(export, export_to = "workspace.ts"))]
pub struct SetChannelAgents {
    pub id: String,
    pub agents: Vec<String>,
    /// One of `agents`. Left out, it is the first.
    #[serde(default)]
    #[cfg_attr(test, ts(optional))]
    pub lead: Option<String>,
}

/// The answer of `channel.purge`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(test, derive(TS), ts(export, export_to = "workspace.ts"))]
pub struct ChannelPurge {
    /// Like [`TextPurge::finished`].
    pub finished: bool,
    /// Like [`TextPurge::blocked_by`].
    pub blocked_by: Option<String>,
    pub kept: ChannelKept,
}

/// What `channel.purge` leaves alone, of the projects that are in the channel
/// now. Any of it can repeat the channel's name.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(test, derive(TS), ts(export, export_to = "workspace.ts"))]
pub struct ChannelKept {
    /// Projects that still have their own name.
    pub projects: u64,
    /// What was written in the sessions of all of them.
    pub said: Kept,
}

// Projects --------------------------------------------------------------------

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(test, derive(TS), ts(export, export_to = "workspace.ts"))]
pub struct Project {
    pub id: String,
    pub channel_id: String,
    pub name: StoredText,
    /// What it is for.
    pub purpose: Option<StoredText>,
    #[cfg_attr(test, ts(as = "Color"))]
    pub color: String,
    #[cfg_attr(test, ts(as = "Icon"))]
    pub icon: String,
    /// What new coding sessions in it run. Null for the one in the settings.
    #[cfg_attr(test, ts(as = "Option<CodingTool>"))]
    pub coding_tool: Option<String>,
    #[cfg_attr(test, ts(as = "ProjectState"))]
    pub state: String,
    /// The ids of the agents that are in this project beside those of its
    /// channel, in order. Some may be archived.
    pub agents: Vec<String>,
    /// Whether its agents are asked to suggest tasks. See
    /// `project.set_tasks_suggest`.
    pub tasks_suggest: bool,
    /// Whether its agents are asked to bring questions to the user as
    /// decisions. See `project.set_decisions_suggest`.
    pub decisions_suggest: bool,
    /// Whether its agents may read its files. See `project.set_agent_reading`.
    pub agent_reading: AgentReading,
    pub workspace: Workspace,
}

names! {
    /// A coding CLI that Goober can start.
    CodingTool {
        Claude = "claude",
        Codex = "codex",
        Opencode = "opencode",
        Pi = "pi",
    }
}

names! {
    ProjectState {
        Open = "open",
        Closed = "closed",
    }
}

/// Where a project's files are. Every project has exactly one.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(test, derive(TS), ts(export, export_to = "workspace.ts"))]
pub struct Workspace {
    pub id: String,
    #[cfg_attr(test, ts(as = "WorkspaceKind"))]
    pub kind: String,
    #[cfg_attr(test, ts(as = "WorkspaceState"))]
    pub state: String,
    /// Absolute, without links and without control characters. It is the name
    /// on the drive, so it can hold characters that hide or reorder text: mark
    /// them when you show it.
    pub path: StoredText,
    /// Null for a folder, like `repository_id`.
    pub branch: Option<StoredText>,
    pub repository_id: Option<String>,
}

names! {
    WorkspaceKind {
        /// A git worktree that Goober made.
        Worktree = "worktree",
        /// A folder the user chose. It is not isolated from anything.
        Folder = "folder",
    }
}

names! {
    WorkspaceState {
        Creating = "creating",
        SetupRunning = "setup_running",
        Ready = "ready",
        SetupFailed = "setup_failed",
        Missing = "missing",
        Removing = "removing",
        Trashed = "trashed",
        /// Goober does not know the directory any more.
        Forgotten = "forgotten",
    }
}

/// Parameters of `project.create`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
#[cfg_attr(test, derive(TS), ts(export, export_to = "workspace.ts"))]
pub struct CreateProject {
    pub channel_id: String,
    pub name: String,
    #[serde(default)]
    #[cfg_attr(test, ts(optional))]
    pub purpose: Option<String>,
    /// Left out, it gets the next one.
    #[serde(default)]
    #[cfg_attr(test, ts(as = "Option<Color>", optional))]
    pub color: Option<String>,
    /// Left out, it gets the next one.
    #[serde(default)]
    #[cfg_attr(test, ts(as = "Option<Icon>", optional))]
    pub icon: Option<String>,
    /// Whether its agents may read its files, for a client that has shown the
    /// user who gets what they read. Left out, they may not until the user has
    /// said so. See `project.set_agent_reading`.
    #[serde(default)]
    #[cfg_attr(test, ts(optional))]
    pub agent_reading: Option<bool>,
    pub workspace: NewWorkspace,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
#[cfg_attr(test, derive(TS), ts(export, export_to = "workspace.ts"))]
pub enum NewWorkspace {
    /// Use an existing folder. Goober never deletes it.
    Folder { path: String },
    /// Make a git worktree.
    Worktree(NewWorktree),
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
#[cfg_attr(test, derive(TS), ts(export, export_to = "workspace.ts"))]
pub struct NewWorktree {
    pub repository_id: String,
    /// Left out, it is the repository's.
    #[serde(default)]
    #[cfg_attr(test, ts(optional))]
    pub base_ref: Option<String>,
    /// Left out, it is named after the project.
    #[serde(default)]
    #[cfg_attr(test, ts(optional))]
    pub branch: Option<String>,
    /// Instead of a new branch, one that is there: the name of a branch or of a
    /// branch of a remote, short or in full. For the second kind git makes a
    /// branch of the same name that follows it. Neither `base_ref` nor `branch`
    /// may be there with it.
    #[serde(default)]
    #[cfg_attr(test, ts(optional))]
    pub existing_branch: Option<String>,
    pub setup: Setup,
}

/// Whether to run the repository's setup command in the new worktree.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
#[cfg_attr(test, derive(TS), ts(export, export_to = "workspace.ts"))]
pub enum Setup {
    Run,
    Skip,
}

/// Parameters of `project.rename`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
#[cfg_attr(test, derive(TS), ts(export, export_to = "workspace.ts"))]
pub struct RenameProject {
    pub id: String,
    pub name: String,
}

/// Parameters of `project.update`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
#[cfg_attr(
    test,
    derive(TS),
    ts(export, export_to = "workspace.ts", optional_fields)
)]
pub struct UpdateProject {
    pub id: String,
    #[serde(default)]
    pub name: Option<String>,
    #[serde(default)]
    pub purpose: Option<String>,
    /// Empty for the one in the settings.
    #[serde(default)]
    #[cfg_attr(test, ts(type = "CodingTool | \"\"", optional))]
    pub coding_tool: Option<String>,
}

/// Parameters of `project.set_agents`. Replaces the whole list. There is no
/// lead: that is the channel's.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
#[cfg_attr(test, derive(TS), ts(export, export_to = "workspace.ts"))]
pub struct SetProjectAgents {
    pub id: String,
    pub agents: Vec<String>,
}

/// Parameters of `project.move`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
#[cfg_attr(test, derive(TS), ts(export, export_to = "workspace.ts"))]
pub struct MoveProject {
    pub id: String,
    pub channel_id: String,
}

/// Parameters of `project.list`, oldest first.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields, default)]
#[cfg_attr(
    test,
    derive(TS),
    ts(export, export_to = "workspace.ts", optional_fields)
)]
pub struct ListProjects {
    /// Only those of one channel, which may be archived.
    pub channel_id: Option<String>,
    /// Without `channel_id`: those of archived channels too.
    #[cfg_attr(test, ts(as = "Option<bool>", optional))]
    pub with_archived: bool,
    pub after: Option<u64>,
    pub limit: Option<u32>,
}

/// The answer of `project.purge`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(test, derive(TS), ts(export, export_to = "workspace.ts"))]
pub struct ProjectPurge {
    /// Like [`TextPurge::finished`].
    pub finished: bool,
    /// Like [`TextPurge::blocked_by`].
    pub blocked_by: Option<String>,
    pub kept: Kept,
}

/// What people and agents wrote in a project's sessions. `project.purge` leaves
/// it alone, and any of it can repeat the project's name or path.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(test, derive(TS), ts(export, export_to = "workspace.ts"))]
pub struct Kept {
    /// Titles of sessions and of threads.
    pub titles: u64,
    pub messages: u64,
    /// What coding runs were asked to do.
    pub briefs: u64,
}

// Sessions --------------------------------------------------------------------

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(test, derive(TS), ts(export, export_to = "workspace.ts"))]
pub struct Session {
    pub id: String,
    pub project_id: String,
    pub title: Option<StoredText>,
    /// How the user began, on one line, for a session without a title. It is
    /// something they said and no title, so only the app gets it, from the
    /// methods that begin with `session.` and `search.`. For everybody else it
    /// is null. Null as well with a title, and where nothing that the user said
    /// is left. It can have characters in it that nobody can see: show those.
    pub first_words: Option<String>,
    #[cfg_attr(test, ts(as = "SessionState"))]
    pub state: String,
    /// The ids of its agents, in order. Some may be archived.
    pub agents: Vec<String>,
    /// Who answers when nobody is mentioned.
    pub lead: Option<String>,
    /// Milliseconds since 1970, UTC.
    pub created_at: i64,
}

names! {
    SessionState {
        Open = "open",
        Closed = "closed",
        Archived = "archived",
    }
}

/// Parameters of `session.create`.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
#[cfg_attr(
    test,
    derive(TS),
    ts(export, export_to = "workspace.ts", optional_fields)
)]
pub struct CreateSession {
    pub project_id: String,
    #[serde(default)]
    pub title: Option<String>,
    /// Left out, they are those of the channel and of the project that are not
    /// archived, and there has to be one. With an empty list nobody takes part
    /// yet.
    #[serde(default)]
    pub agents: Option<Vec<String>>,
    /// One of the agents. Left out, it is the channel's if that one takes part,
    /// and otherwise the first.
    #[serde(default)]
    pub lead: Option<String>,
}

/// Parameters of `session.rename`. An empty title removes it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
#[cfg_attr(test, derive(TS), ts(export, export_to = "workspace.ts"))]
pub struct RenameSession {
    pub id: String,
    pub title: String,
}

/// Parameters of `session.list`, newest first.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields, default)]
#[cfg_attr(
    test,
    derive(TS),
    ts(export, export_to = "workspace.ts", optional_fields)
)]
pub struct ListSessions {
    /// Only those of one project.
    pub project_id: Option<String>,
    pub after: Option<u64>,
    pub limit: Option<u32>,
}

/// Parameters of `session.recent`.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields, default)]
#[cfg_attr(
    test,
    derive(TS),
    ts(export, export_to = "workspace.ts", optional_fields)
)]
pub struct ListRecent {
    /// At most and by default 20.
    pub limit: Option<u32>,
}

/// An open session that somebody can go on with. `session.get` has the rest.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(test, derive(TS), ts(export, export_to = "workspace.ts"))]
pub struct RecentSession {
    pub id: String,
    /// When something was last said in it or in one of its threads, or when it
    /// was made. Milliseconds since 1970, UTC.
    pub last_at: i64,
    pub doing: SessionDoing,
}

names! {
    /// What goes on in a session, its threads included.
    SessionDoing {
        Quiet = "quiet",
        Writing = "writing",
        /// Something waits for an answer of the user.
        Asking = "asking",
    }
}

// API keys --------------------------------------------------------------------

/// Parameters of `secrets.set`. There is no method that gives a key back.
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
#[cfg_attr(test, derive(TS), ts(export, export_to = "workspace.ts"))]
pub struct SetSecret {
    pub provider: String,
    #[cfg_attr(test, ts(type = "string"))]
    pub key: SecretText,
}

/// Parameters of `secrets.exists` and `secrets.delete`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
#[cfg_attr(test, derive(TS), ts(export, export_to = "workspace.ts"))]
pub struct SecretName {
    pub provider: String,
}

/// The answer of `secrets.exists`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(test, derive(TS), ts(export, export_to = "workspace.ts"))]
pub struct SecretExists {
    pub exists: bool,
}

/// The answer of `secrets.delete`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(test, derive(TS), ts(export, export_to = "workspace.ts"))]
pub struct SecretDeleted {
    /// Whether there was one.
    pub deleted: bool,
}

/// A secret in a request. Prints as `[redacted]`, cannot be cloned or sent, and
/// overwrites its memory when it is dropped.
pub struct SecretText(Zeroizing<String>);

impl SecretText {
    /// Gives the text away without copying it. The new owner has to overwrite
    /// it.
    pub fn into_inner(mut self) -> String {
        std::mem::take(&mut *self.0)
    }
}

impl fmt::Debug for SecretText {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("[redacted]")
    }
}

impl<'de> Deserialize<'de> for SecretText {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        struct Take;
        impl Visitor<'_> for Take {
            type Value = SecretText;

            fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                f.write_str("a secret")
            }

            /// Takes the request's own string over.
            fn visit_string<E: Error>(self, text: String) -> Result<SecretText, E> {
                Ok(SecretText(Zeroizing::new(text)))
            }

            fn visit_str<E: Error>(self, text: &str) -> Result<SecretText, E> {
                self.visit_string(text.to_owned())
            }
        }
        deserializer.deserialize_string(Take)
    }
}

/// The most a client may send. Lengths are in characters, as Unicode counts
/// them, unless the name says otherwise.
pub struct Limits;

impl Limits {
    /// Names of people, agents, channels and projects, and what agents call
    /// the user.
    pub const NAME: usize = 100;
    pub const TITLE: usize = 200;
    /// What a channel or project is for.
    pub const PURPOSE: usize = 500;
    pub const PERSONA: usize = 20_000;
    /// The text about the user.
    pub const ABOUT: usize = 10_000;
    pub const MODEL: usize = 128;
    /// What macOS allows, less the zero at the end.
    pub const PATH_BYTES: usize = 1023;
    pub const SECRET_BYTES: usize = 4096;
    /// Agents in one channel or session.
    pub const AGENTS: usize = 16;
    /// Items in one page of a list.
    pub const PAGE: u32 = 500;
    /// Sessions that `session.recent` gives.
    pub const RECENT: u32 = 20;
    /// Characters that a session without a title is shown by.
    pub const FIRST_WORDS: usize = 60;
}

#[cfg(test)]
mod tests {
    use serde_json::{Value, json};

    use super::*;
    use crate::frame::MAX_CONTROL;

    fn wire(value: impl Serialize) -> Value {
        serde_json::to_value(value).expect("serialize")
    }

    #[test]
    fn purged_text_is_not_missing_text() {
        assert_eq!(wire(StoredText::Text("a".to_owned())), json!({"text": "a"}));
        assert_eq!(wire(StoredText::Purged), json!("purged"));
        assert_eq!(wire(None::<StoredText>), Value::Null);
    }

    #[test]
    fn names_match_their_wire_names() {
        for color in Color::ALL {
            assert_eq!(wire(color), color.as_str());
            assert_eq!(Color::from_name(color.as_str()), Some(*color));
        }
        for icon in Icon::ALL {
            assert_eq!(wire(icon), icon.as_str());
        }
        assert_eq!((Color::ALL.len(), Icon::ALL.len()), (8, 18));
        let colors: Vec<_> = Color::ALL.iter().map(|it| it.as_str()).collect();
        assert_eq!(Color::NAMES, colors);
        assert_eq!(Color::from_name("Rose"), None);
        for state in WorkspaceState::ALL {
            assert_eq!(wire(state), state.as_str());
        }
    }

    #[test]
    fn a_new_workspace_says_its_kind() {
        let folder: NewWorkspace =
            serde_json::from_value(json!({"kind": "folder", "path": "/x"})).expect("parse");
        assert_eq!(
            folder,
            NewWorkspace::Folder {
                path: "/x".to_owned()
            }
        );
        let worktree = json!({"kind": "worktree", "repository_id": "r", "setup": "skip"});
        let parsed: NewWorkspace = serde_json::from_value(worktree).expect("parse");
        assert!(matches!(parsed, NewWorkspace::Worktree(new) if new.setup == Setup::Skip));
    }

    #[test]
    fn a_secret_is_taken_over_and_never_printed() {
        let text = "sk-not-a-real-key".to_owned();
        let place = text.as_ptr();
        let params = json!({"provider": "anthropic", "key": text});
        // `json!` copied it. From here on it stays where it is.
        let Value::String(sent) = &params["key"] else {
            panic!("a string");
        };
        let sent = sent.as_ptr();
        assert_ne!(sent, place);
        let params: SetSecret = serde_json::from_value(params).expect("parse");
        assert!(!format!("{params:?} {params:#?}").contains("sk-"));
        let key = params.key.into_inner();
        assert_eq!((key.as_str(), key.as_ptr()), ("sk-not-a-real-key", sent));
    }

    /// The longest answer a list can give, were every item as long as it gets.
    /// A character takes at most six bytes in JSON.
    #[test]
    fn a_full_page_fits_in_a_frame() {
        let longest = |length: usize| StoredText::Text("\u{1}".repeat(length));
        let id = || "0".repeat(26);
        let ids = || vec![id(); Limits::AGENTS];
        let channel = ChatChannel {
            id: id(),
            name: longest(Limits::NAME),
            purpose: Some(longest(Limits::PURPOSE)),
            color: "periwinkle".to_owned(),
            icon: "compass".to_owned(),
            agents: ids(),
            lead: Some(id()),
            archived: false,
        };
        // Control characters are refused in paths and in names of branches, so
        // JSON takes at most two bytes for one of theirs.
        let project = Project {
            id: id(),
            channel_id: id(),
            name: longest(Limits::NAME),
            purpose: Some(longest(Limits::PURPOSE)),
            color: "periwinkle".to_owned(),
            icon: "compass".to_owned(),
            coding_tool: Some("opencode".to_owned()),
            state: "closed".to_owned(),
            agents: ids(),
            tasks_suggest: false,
            decisions_suggest: false,
            agent_reading: AgentReading::NotTold,
            workspace: Workspace {
                id: id(),
                kind: "worktree".to_owned(),
                state: "setup_running".to_owned(),
                path: StoredText::Text("\"".repeat(Limits::PATH_BYTES)),
                branch: Some(StoredText::Text("\"".repeat(255))),
                repository_id: Some(id()),
            },
        };
        let session = Session {
            id: id(),
            project_id: id(),
            // One or the other, and a title can be longer.
            title: Some(longest(Limits::TITLE)),
            first_words: None,
            state: "archived".to_owned(),
            agents: ids(),
            lead: Some(id()),
            created_at: i64::MAX,
        };
        let agent = Agent {
            id: id(),
            handle: longest(32),
            name: longest(Limits::NAME),
            provider: "fireworks".to_owned(),
            model: "m".repeat(Limits::MODEL),
            archived: false,
            plan_documents: false,
        };
        for item in [wire(channel), wire(project), wire(session), wire(agent)] {
            let page = Limits::PAGE as usize * (item.to_string().len() + 1);
            assert!(page + 1024 < MAX_CONTROL, "{page}");
        }
    }
}
