//! Repositories, and the worktrees that projects get from them.
//!
//! A worktree project is made with `project.create`, whose types are in
//! `workspace.rs`. Text in a request is at most as long as [`WorkspaceLimits`]
//! says.

use serde::{Deserialize, Serialize};
#[cfg(test)]
use ts_rs::TS;

#[cfg(test)]
use crate::workspace::WorkspaceState;
use crate::workspace::{Setup, StoredText, TextPurge};

// Repositories ----------------------------------------------------------------

/// A git repository that worktrees are made from.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(test, derive(TS), ts(export, export_to = "project_workspace.ts"))]
pub struct Repository {
    pub id: String,
    /// Workspaces go into a folder that is named after it.
    pub name: StoredText,
    /// The top folder of the main checkout. Ignored files are copied from here,
    /// and nothing in it is ever changed. It is a name on the drive, so it can
    /// hold characters that hide or reorder text.
    pub main_path: StoredText,
    /// The full name of a branch or tag, or the id of a commit. Null when
    /// worktrees start from the branch that is checked out at that moment.
    pub default_base_ref: Option<StoredText>,
    /// Whether there is a setup command.
    pub has_setup: bool,
    /// It was removed from Goober. Workspaces that came from it still name it.
    pub removed: bool,
}

/// The answer of `repository.get` and of what changes one. Lists leave the rest
/// out, because it is long.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(test, derive(TS), ts(export, export_to = "project_workspace.ts"))]
pub struct RepositoryDetails {
    pub repository: Repository,
    /// Exactly what the user typed.
    pub setup_command: Option<String>,
    /// Names this very command, for `workspace.setup_retry`. Null without one.
    pub setup_command_id: Option<String>,
    /// Paths inside the main checkout, in the order they were given.
    pub copy_files: Vec<String>,
}

/// Parameters of `repository.add`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
#[cfg_attr(test, derive(TS), ts(export, export_to = "project_workspace.ts"))]
pub struct AddRepository {
    /// The top folder of a checkout. A linked worktree stands for the
    /// repository it belongs to.
    pub main_path: String,
    /// Left out, it is the name of the folder.
    #[serde(default)]
    #[cfg_attr(test, ts(optional))]
    pub name: Option<String>,
    #[serde(default)]
    #[cfg_attr(test, ts(optional))]
    pub default_base_ref: Option<String>,
}

/// Parameters of `repository.update`. A field that is left out stays as it is.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
#[cfg_attr(
    test,
    derive(TS),
    ts(export, export_to = "project_workspace.ts", optional_fields)
)]
pub struct UpdateRepository {
    pub id: String,
    #[serde(default)]
    pub name: Option<String>,
    /// An empty text clears it.
    #[serde(default)]
    pub default_base_ref: Option<String>,
}

/// Parameters of `repository.set_setup`. A field that is left out stays as it
/// is. What was there before is deleted for good.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
#[cfg_attr(
    test,
    derive(TS),
    ts(export, export_to = "project_workspace.ts", optional_fields)
)]
pub struct SetSetup {
    pub id: String,
    /// Runs through the user's own shell in every new worktree, so only what
    /// the user typed may be sent here. It shows up in the list of processes.
    /// An empty text clears it.
    #[serde(default)]
    pub setup_command: Option<String>,
    /// Files that git ignores, by their paths inside the main checkout. An
    /// empty list clears it.
    #[serde(default)]
    pub copy_files: Option<Vec<String>>,
}

/// The answer of `repository.set_setup`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(test, derive(TS), ts(export, export_to = "project_workspace.ts"))]
pub struct SetupSaved {
    pub details: RepositoryDetails,
    /// Whether the text that was there before is gone from Goober's files too.
    pub old_text: TextPurge,
}

/// Parameters of `repository.check_copy_files`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
#[cfg_attr(test, derive(TS), ts(export, export_to = "project_workspace.ts"))]
pub struct CheckCopyFiles {
    pub id: String,
    pub copy_files: Vec<String>,
}

/// The answer of `repository.check_copy_files`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(test, derive(TS), ts(export, export_to = "project_workspace.ts"))]
pub struct CopyFilesChecked {
    /// For each file why it cannot be copied, or null when it can.
    pub codes: Vec<Option<String>>,
}

/// The answer of `repository.refs`: what a worktree can start from.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(test, derive(TS), ts(export, export_to = "project_workspace.ts"))]
pub struct RepositoryRefs {
    /// Full names: branches (`refs/heads/`), then those of remotes
    /// (`refs/remotes/`), then tags (`refs/tags/`). Somebody else can have
    /// chosen them, so they can hold characters that hide or reorder text.
    pub names: Vec<String>,
    /// There are more than 1,000 of one kind. The others can be used too.
    pub truncated: bool,
    /// The branch that is checked out, if one is.
    pub current: Option<String>,
    /// What to offer first.
    pub suggested: Option<String>,
    /// The names of the remotes. One can have a slash in it, so these tell where
    /// the name of a branch begins in `refs/remotes/`. First is the one that the
    /// current branch follows, then `origin`. When two have a branch of the same
    /// name, the first one is usually meant.
    pub remotes: Vec<String>,
    /// The hosts that a fetch would reach, each once. Somebody else can have
    /// chosen them, like the names.
    pub hosts: Vec<String>,
    /// The branches in `names` that have a folder. Git gives each only one.
    pub checked_out: Vec<CheckedOut>,
    /// When something was fetched the last time, by Goober or by anybody else. In
    /// milliseconds since 1970. Null when nobody can say.
    pub fetched_at: Option<i64>,
}

/// The parameters of `repository.fetch`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(test, derive(TS), ts(export, export_to = "project_workspace.ts"))]
#[serde(deny_unknown_fields)]
pub struct FetchRepository {
    pub id: String,
    /// The hosts that the user has seen. A remote at another one isn't asked. With a
    /// link there can be none, because it has one in it.
    #[serde(default)]
    pub hosts: Vec<String>,
    /// The link of a pull request whose branch is wanted. Then only its remote is
    /// asked. It only says which one that is: nothing is fetched from a link.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(test, ts(optional))]
    pub pull_request: Option<String>,
}

/// The answer of `repository.fetch`: the remotes, those that matter most first.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(test, derive(TS), ts(export, export_to = "project_workspace.ts"))]
pub struct RepositoryFetched {
    pub remotes: Vec<RemoteFetched>,
    /// The full name of the branch that the pull request is from
    /// (`refs/remotes/…`). Null when none was asked for.
    pub branch: Option<String>,
}

/// The parameters of `repository.find_pull_request`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(test, derive(TS), ts(export, export_to = "project_workspace.ts"))]
#[serde(deny_unknown_fields)]
pub struct FindPullRequest {
    pub link: String,
}

/// Which of the repositories in the list a pull request is of.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(test, derive(TS), ts(export, export_to = "project_workspace.ts"))]
pub struct PullRequestFound {
    /// Null when none of them has a remote that leads there.
    pub repository_id: Option<String>,
    /// Where that remote is, as `hosts` in `RepositoryRefs` has it. It can be the
    /// user's own name for the host in the link. Show it before you ask to fetch.
    pub host: Option<String>,
}

/// How it went with one of them.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(test, derive(TS), ts(export, export_to = "project_workspace.ts"))]
pub struct RemoteFetched {
    pub name: String,
    /// Why nothing came, or null when everything did.
    pub code: Option<String>,
}

/// A branch, and the folder of the worktree that it is checked out in.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(test, derive(TS), ts(export, export_to = "project_workspace.ts"))]
pub struct CheckedOut {
    /// The full name.
    pub name: String,
    /// As git has it. The folder can be gone.
    pub path: String,
}

// Workspaces ------------------------------------------------------------------

/// Parameters of `workspace.setup_log`.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
#[cfg_attr(
    test,
    derive(TS),
    ts(export, export_to = "project_workspace.ts", optional_fields)
)]
pub struct GetSetupLog {
    /// Of the workspace, not of the project.
    pub id: String,
    /// The `next` of the answer before this one.
    #[serde(default)]
    pub from: Option<u64>,
}

/// The answer of `workspace.setup_log`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(test, derive(TS), ts(export, export_to = "project_workspace.ts"))]
pub struct SetupLog {
    #[cfg_attr(test, ts(as = "WorkspaceState"))]
    pub state: String,
    /// Why the last attempt did not work. Null while it runs and when it did.
    pub failure: Option<SetupFailure>,
    /// Git could not make the folder, and `failure` says why. `text` is what git
    /// printed then. `workspace.recover` tries it again, as it was asked for.
    pub unmade: bool,
    /// What the setup command printed, as it came: it can hold secrets, and
    /// sequences that mean something to a terminal. Show it as text.
    pub text: String,
    /// Ask again from here for what comes after it.
    pub next: u64,
    /// How long the log is now, in bytes. All of it was read when `next` is
    /// the same and the setup has ended.
    pub size: u64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(test, derive(TS), ts(export, export_to = "project_workspace.ts"))]
pub struct SetupFailure {
    pub code: String,
    /// What the setup command ended with, if it ended by itself.
    pub exit_code: Option<i64>,
    /// Which file of the copy list it is about, counted from 1.
    pub file: Option<i64>,
}

/// Parameters of `workspace.setup_retry`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
#[cfg_attr(test, derive(TS), ts(export, export_to = "project_workspace.ts"))]
pub struct RetrySetup {
    pub id: String,
    /// Whether to run the setup command. Files are copied either way.
    pub setup: Setup,
    /// The `setup_command_id` of the command that the user was shown, or null
    /// if they were shown that there is none. If the repository has another one
    /// now, nothing runs. With `setup: "skip"` no command runs, and this may be
    /// null.
    pub setup_command_id: Option<String>,
}

/// Parameters of `workspace.check`.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields, default)]
#[cfg_attr(
    test,
    derive(TS),
    ts(export, export_to = "project_workspace.ts", optional_fields)
)]
pub struct CheckWorkspaces {
    /// Left out, all of them are looked at.
    pub id: Option<String>,
}

/// The answer of `workspace.check`: the ids of workspaces, as far as anything
/// is new.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(test, derive(TS), ts(export, export_to = "project_workspace.ts"))]
pub struct WorkspacesChecked {
    /// Their folder is gone.
    pub missing: Vec<String>,
    /// Their folder is back.
    pub returned: Vec<String>,
    /// Nobody could say, for example because a drive does not answer.
    pub unknown: Vec<String>,
}

/// The answer of `workspace.root` and `workspace.set_root`: where worktrees are
/// made.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(test, derive(TS), ts(export, export_to = "project_workspace.ts"))]
pub struct WorkspacesRoot {
    pub path: String,
    /// The user chose it.
    pub chosen: bool,
}

/// Parameters of `workspace.set_root`. Workspaces that exist stay where they
/// are.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields, default)]
#[cfg_attr(
    test,
    derive(TS),
    ts(export, export_to = "project_workspace.ts", optional_fields)
)]
pub struct SetWorkspacesRoot {
    /// An absolute path without a space. Left out, it is the default again.
    pub path: Option<String>,
}

/// The most a client may send.
pub struct WorkspaceLimits;

impl WorkspaceLimits {
    /// The setup command, in characters.
    pub const SETUP: usize = 10_000;
    /// Files in a copy list.
    pub const COPY_FILES: usize = 50;
    /// One of them, in bytes.
    pub const COPY_FILE_BYTES: u64 = 10 * 1024 * 1024;
    /// All of them together, in bytes.
    pub const COPY_ALL_BYTES: u64 = 50 * 1024 * 1024;
}
