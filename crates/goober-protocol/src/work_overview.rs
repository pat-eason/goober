//! Every piece of work in a few facts, for a list of all of them.

use serde::{Deserialize, Serialize};
#[cfg(test)]
use ts_rs::TS;

use crate::pr_status::PrRead;

/// Parameters of `work.overview`.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
#[cfg_attr(
    test,
    derive(TS),
    ts(export, export_to = "work_overview.ts", optional_fields)
)]
pub struct GetOverview {
    /// Which projects to look at again, if the last look was half a minute ago or
    /// more. Null for all of them. The answer always has all of them.
    pub look_at: Option<Vec<String>>,
}

/// The open projects of all channels that are not archived. What runs in them and
/// what waits is in `coding_run.list` and `work_layout.marks`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(test, derive(TS), ts(export, export_to = "work_overview.ts"))]
pub struct WorkOverview {
    /// The one in which something happened last is the first.
    pub items: Vec<WorkItem>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(test, derive(TS), ts(export, export_to = "work_overview.ts"))]
pub struct WorkItem {
    pub project_id: String,
    /// The project's own folder. The rest is about that.
    pub folder_id: String,
    /// When something was last said in it, or a coding tool in it last did
    /// something else than before. Milliseconds since 1970, UTC.
    pub last_at: i64,
    pub changes: WorkChanges,
    /// Whether the user lets Goober ask GitHub about this project.
    pub pr_status_on: bool,
    /// What `pr.status` remembers about the branch, without anything that others
    /// wrote: the title, the branch it is for, the links, the notes and the list
    /// of checks are empty. Null when nothing was read about this branch.
    pub pull_request: Option<Box<PrRead>>,
}

/// What has changed in the folder since the work began, as
/// `workspace.changes` with `since_base` says it. For a folder that was not made
/// from a branch it is since the last commit.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "state", rename_all = "snake_case")]
#[cfg_attr(test, derive(TS), ts(export, export_to = "work_overview.ts"))]
pub enum WorkChanges {
    /// Nobody has looked yet. `work.changed` tells when somebody has.
    NotRead,
    /// It cannot be said. The code is one of `workspace.changes`.
    Unknown {
        code: String,
    },
    Read(WorkNumbers),
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(test, derive(TS), ts(export, export_to = "work_overview.ts"))]
pub struct WorkNumbers {
    /// What is checked out now. Null when that is no branch. It can hold
    /// characters that hide or reorder text: mark them when you show it.
    pub branch: Option<String>,
    pub files: u32,
    pub added: u32,
    pub removed: u32,
    /// Files that are not as in the last commit. One with a new name counts
    /// twice.
    pub uncommitted: u32,
    /// False when there can be more than these numbers say.
    pub is_all: bool,
    /// When git was asked. Milliseconds since 1970, UTC.
    pub read_at: i64,
}

/// What `work.changed` tells: that `work.overview` has something new to say about
/// this project.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(test, derive(TS), ts(export, export_to = "work_overview.ts"))]
pub struct WorkChanged {
    pub project_id: String,
}
