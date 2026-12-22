//! The pull request of the branch in a folder, and its checks.
//!
//! Every method takes a folder, by the id that `workspace.folders` has. Titles,
//! names, descriptions and links are what other people wrote. They are cut, and
//! what hides in them is written out. Show them as plain text and nowhere else.

use serde::{Deserialize, Serialize};
#[cfg(test)]
use ts_rs::TS;

/// Parameters of `pr.status`, `pr.unwatch` and `pr.refresh`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
#[cfg_attr(test, derive(TS), ts(export, export_to = "pr_status.ts"))]
pub struct PrFolder {
    pub folder_id: String,
}

/// Parameters of `pr.watch`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
#[cfg_attr(test, derive(TS), ts(export, export_to = "pr_status.ts"))]
pub struct WatchPr {
    pub folder_id: String,
    /// The list of checks is on the screen, so it matters which are required.
    /// That is one more question for GitHub.
    pub checks_shown: bool,
}

/// Parameters of `project.set_pr_status`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
#[cfg_attr(test, derive(TS), ts(export, export_to = "pr_status.ts"))]
pub struct SetPrStatus {
    pub id: String,
    pub on: bool,
}

/// The answer of `project.set_pr_status`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(test, derive(TS), ts(export, export_to = "pr_status.ts"))]
pub struct PrStatusSwitch {
    pub id: String,
    pub on: bool,
}

/// The answer of `pr.refresh`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(test, derive(TS), ts(export, export_to = "pr_status.ts"))]
pub struct PrRefreshed {
    /// Goober asks now, or as soon as it may. `pr.changed` tells when it has.
    pub started: bool,
    /// When not: how long until it can be asked for again.
    pub wait_ms: u64,
}

/// What `pr.changed` tells those who watch a folder: that `pr.status` has
/// something else to say now.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(test, derive(TS), ts(export, export_to = "pr_status.ts"))]
pub struct PrChanged {
    pub folder_id: String,
}

/// The answer of `pr.status`. It comes from what Goober has read before, and asks
/// GitHub nothing.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "state", rename_all = "snake_case")]
#[cfg_attr(test, derive(TS), ts(export, export_to = "pr_status.ts"))]
pub enum PrStatus {
    /// The user has not turned it on for this project, so no `gh` is started for
    /// it.
    Off {
        /// What to tell the user before they do.
        notice: String,
        /// What GitHub would be asked about: one for each folder of the project
        /// that has its repository there.
        asks: Vec<PrAsked>,
    },
    /// There is nothing to show, and this is why.
    Problem {
        problem: PrProblem,
        /// Null when it cannot be asked about this folder at all.
        asked: Option<PrAsked>,
    },
    /// It is on, and nobody has looked yet.
    NotRead { asked: PrAsked },
    /// What was read. Never show anything of it without `freshness`.
    Read(Box<PrRead>),
}

/// What was read last about the branch in a folder.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(test, derive(TS), ts(export, export_to = "pr_status.ts"))]
pub struct PrRead {
    pub asked: PrAsked,
    /// One line about it, such as "All 9 checks passed" or "Merged".
    pub summary: String,
    pub freshness: PrFreshness,
    /// Null when the branch has none.
    pub pull_request: Option<PullRequest>,
    /// More sentences about it, such as that there is none, that there are
    /// others, or which ones were left out.
    pub notes: Vec<String>,
    /// Other open ones for this branch, by their numbers.
    pub other_open: Vec<u32>,
    /// Null when nobody has asked for them, because the pull request is not
    /// open, and when they could not be read.
    pub checks: Option<PrChecks>,
    /// Why there are no checks, or only old ones.
    pub checks_problem: Option<PrProblem>,
    /// Why the last look at it failed. Everything else is from before.
    pub problem: Option<PrProblem>,
}

/// A repository at github.com, and a branch.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(test, derive(TS), ts(export, export_to = "pr_status.ts"))]
pub struct PrAsked {
    pub folder_id: String,
    pub owner: String,
    pub name: String,
    pub branch: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(test, derive(TS), ts(export, export_to = "pr_status.ts"))]
pub struct PrProblem {
    /// Such as `gh_not_signed_in`. `docs/PROTOCOL.md` has all of them.
    pub code: String,
    /// For people, in Goober's own words.
    pub message: String,
}

/// How far what was read can be trusted to be so now.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(test, derive(TS), ts(export, export_to = "pr_status.ts"))]
pub struct PrFreshness {
    /// It was read a short time ago, the last look worked, and an open pull
    /// request is at the commit in the folder. Only then may it look like the
    /// state of things.
    pub is_current: bool,
    pub commit: PrCommit,
    /// What to say when it is about another commit.
    pub note: Option<String>,
    /// When it was read. Milliseconds since 1970, UTC.
    pub read_at: i64,
    /// More than ten minutes ago.
    pub is_old: bool,
    /// Something went wrong since. Say "as of" and the time.
    pub is_from_before: bool,
}

/// How the commit in the folder stands to the one that was read about.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
#[cfg_attr(test, derive(TS), ts(export, export_to = "pr_status.ts"))]
pub enum PrCommit {
    /// They are the same.
    Same,
    /// The folder has more commits, which are not at GitHub.
    Ahead,
    /// The folder is at another one that does not come after it.
    Other,
    /// The folder does not have that commit.
    Missing,
    Unknown,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(test, derive(TS), ts(export, export_to = "pr_status.ts"))]
pub struct PullRequest {
    pub number: u32,
    pub title: String,
    pub link: Option<PrLink>,
    pub state: PrState,
    /// Null when that is not known.
    pub draft: Option<bool>,
    /// The branch that it is for.
    pub base: String,
    /// The id of its newest commit. Null when that is not known.
    pub head: Option<String>,
    pub mergeable: PrMergeable,
    pub merge_state: PrMergeState,
    pub review: PrReview,
    /// What else is known about merging it, in a word or two each. Empty does not
    /// say that it is ready.
    pub holds: Vec<String>,
    /// Something about merging it is not known.
    pub holds_unknown: bool,
}

/// An `https` address of a named host. Open it only when the user clicks, and
/// show them the host before that.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(test, derive(TS), ts(export, export_to = "pr_status.ts"))]
pub struct PrLink {
    pub address: String,
    /// A name with other than plain letters is in it with `xn--`.
    pub host: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
#[cfg_attr(test, derive(TS), ts(export, export_to = "pr_status.ts"))]
pub enum PrState {
    Open,
    Closed,
    Merged,
    Unknown,
}

/// Whether there are conflicts.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
#[cfg_attr(test, derive(TS), ts(export, export_to = "pr_status.ts"))]
pub enum PrMergeable {
    Yes,
    No,
    /// Also while GitHub has not found out.
    Unknown,
}

/// What GitHub says about merging as a whole.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
#[cfg_attr(test, derive(TS), ts(export, export_to = "pr_status.ts"))]
pub enum PrMergeState {
    Clean,
    Hooks,
    /// It could be merged, and some check has not passed.
    Unstable,
    Behind,
    Blocked,
    Conflicts,
    Draft,
    Unknown,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
#[cfg_attr(test, derive(TS), ts(export, export_to = "pr_status.ts"))]
pub enum PrReview {
    Approved,
    ChangesRequested,
    Required,
    /// Nobody has decided, and nobody has to.
    None,
    Unknown,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(test, derive(TS), ts(export, export_to = "pr_status.ts"))]
pub struct PrChecks {
    /// Those that have failed first.
    pub list: Vec<PrCheck>,
    /// "and 1 more", when the list does not have all of them.
    pub more: Option<String>,
    /// Of all of them.
    pub counts: PrCounts,
    /// When they were read, which can be before the rest. Milliseconds since
    /// 1970, UTC.
    pub read_at: i64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(test, derive(TS), ts(export, export_to = "pr_status.ts"))]
pub struct PrCounts {
    pub fail: u32,
    pub unknown: u32,
    pub pending: u32,
    pub cancel: u32,
    pub pass: u32,
    pub skipping: u32,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(test, derive(TS), ts(export, export_to = "pr_status.ts"))]
pub struct PrCheck {
    pub bucket: PrBucket,
    pub name: String,
    pub workflow: String,
    pub description: String,
    /// Milliseconds since 1970, UTC, as is `completed_at`.
    pub started_at: Option<i64>,
    pub completed_at: Option<i64>,
    pub duration_ms: Option<u64>,
    pub required: PrRequired,
    pub link: Option<PrLink>,
}

/// What has become of a check.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
#[cfg_attr(test, derive(TS), ts(export, export_to = "pr_status.ts"))]
pub enum PrBucket {
    Fail,
    /// Goober cannot tell. Never show it as passed.
    Unknown,
    Pending,
    Cancel,
    Pass,
    Skipping,
}

/// Whether a check has to pass.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
#[cfg_attr(test, derive(TS), ts(export, export_to = "pr_status.ts"))]
pub enum PrRequired {
    Yes,
    No,
    /// Nobody has asked, or GitHub did not say.
    Unknown,
}

/// What the assistant gets of it: words of Goober's own, and counts.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(test, derive(TS), ts(export, export_to = "pr_status.ts"))]
pub struct PrWords {
    /// The summary, why there is none, and how old it is. Whole sentences or a
    /// few words each.
    pub words: Vec<String>,
    /// It is about the commit in the folder and was read a short time ago.
    pub is_current: bool,
    pub counts: Option<PrCounts>,
}
