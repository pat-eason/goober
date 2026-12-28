//! Moving workspaces to the Trash, getting them back, and giving them up.

use serde::{Deserialize, Serialize};
#[cfg(test)]
use ts_rs::TS;

use crate::workspace::Setup;

// What is in a workspace ------------------------------------------------------

/// The answer of `workspace.report` and `worktree.report`: what is in a
/// worktree that a new checkout of its branch would not bring back.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(
    test,
    derive(TS),
    ts(export, export_to = "project_workspace_removal.ts")
)]
pub struct WorkspaceReport {
    /// Stands for the state that this report is about. Send it back to say that
    /// the user has seen the report. It is good for as long as nothing in the
    /// report has changed.
    pub seen: String,
    /// The project uses a folder that Goober did not make. Nothing of it is ever
    /// moved, and only Goober's link to it goes. There are no groups then.
    pub files_stay: bool,
    /// The settings of the repository or of the user name filters, and none of
    /// them ran. A file that only a filter knows to be unchanged may be among
    /// the changed ones.
    pub filters_off: bool,
    /// Only those with something in them. Without any, git finds nothing in the
    /// workspace that exists only there. It goes by its own record of the files,
    /// and a program that ran there can have changed that.
    pub groups: Vec<ReportGroup>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(
    test,
    derive(TS),
    ts(export, export_to = "project_workspace_removal.ts")
)]
pub struct ReportGroup {
    pub kind: ReportKind,
    /// False when it could not be checked, or not all of it. Say so: `count` is
    /// then only what is known, and can be 0.
    pub checked: bool,
    pub count: u64,
    /// At most the first 200.
    pub items: Vec<ReportItem>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
#[cfg_attr(
    test,
    derive(TS),
    ts(export, export_to = "project_workspace_removal.ts")
)]
pub enum ReportKind {
    /// Files that are not as in the last commit.
    Changed,
    /// Files that git does not know.
    Untracked,
    /// Files and folders that git ignores. A folder ends with a slash and stands
    /// for all that is in it.
    Ignored,
    /// Folders inside that are repositories of their own.
    NestedRepository,
    /// Folders inside that are worktrees, or that worktrees elsewhere need.
    /// While there is one, the workspace cannot be removed.
    NestedWorktree,
    /// Files that git was told not to look at (`skip-worktree`,
    /// `assume-unchanged`), so changes in them are in no other group.
    Hidden,
    /// Commits on no branch. They get a branch when the workspace is removed.
    DetachedCommit,
    /// Commits that are on no other branch than the one of this workspace, which
    /// stays.
    BranchCommit,
    /// What git is in the middle of, such as `a rebase` or `a merge`.
    Operation,
    Submodule,
    /// The ids of coding agents' runs that are parked here. They cannot go on
    /// without the folder.
    ParkedRun,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(
    test,
    derive(TS),
    ts(export, export_to = "project_workspace_removal.ts")
)]
pub struct ReportItem {
    /// A path inside the workspace. For commits the full id, a space and the
    /// subject. Anybody can have chosen it, so it can hold characters that hide
    /// or reorder text: mark them when you show it.
    pub text: String,
    /// The file came from the copy list of the repository, and the main checkout
    /// has the very same one.
    pub copied: bool,
}

// Removing --------------------------------------------------------------------

/// Parameters of `workspace.remove` and `worktree.remove`.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
#[cfg_attr(
    test,
    derive(TS),
    ts(export, export_to = "project_workspace_removal.ts", optional_fields)
)]
pub struct RemoveWorkspace {
    pub id: String,
    /// The user has seen the report with this `seen`, and agreed. Left out, only
    /// a workspace with nothing to report is removed.
    #[serde(default)]
    pub seen: Option<String>,
}

/// The answer of `workspace.remove` and `worktree.remove`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "outcome", rename_all = "snake_case")]
#[cfg_attr(
    test,
    derive(TS),
    ts(export, export_to = "project_workspace_removal.ts")
)]
pub enum WorkspaceRemoval {
    /// The folder is in the Trash. The branch stays.
    Trashed {
        /// Where, if macOS said so.
        trash_path: Option<String>,
        /// The branch that was made for commits on no branch.
        rescued: Option<String>,
    },
    /// The project used a folder that Goober did not make. Goober has forgotten
    /// it, and it is as it was.
    Unlinked,
    /// Nothing was moved, because there is something to show first.
    WorkspaceHasWork { report: WorkspaceReport },
    /// Nothing was moved, because it is not as it was when the user agreed. This
    /// is how it is now.
    WorkspaceChanged { report: WorkspaceReport },
}

// Getting it back -------------------------------------------------------------

/// Parameters of `workspace.recover`.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
#[cfg_attr(
    test,
    derive(TS),
    ts(export, export_to = "project_workspace_removal.ts", optional_fields)
)]
pub struct RecoverWorkspace {
    pub id: String,
    /// What to do in a folder that has to be made again. Left out, nothing is
    /// copied into it and nothing runs. With `skip`, files are copied.
    #[serde(default)]
    pub setup: Option<Setup>,
    /// The name of a new branch in place of the one that was asked for. Only for
    /// a workspace that is `unmade` in its `SetupLog`.
    #[serde(default)]
    pub branch: Option<String>,
}

/// The answer of `workspace.recover` and `workspace.restore_from_trash`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "outcome", rename_all = "snake_case")]
#[cfg_attr(
    test,
    derive(TS),
    ts(export, export_to = "project_workspace_removal.ts")
)]
pub enum WorkspaceRecovery {
    /// The folder was there, and git knew it. Nothing had to be done.
    Returned,
    /// The folder was there, and git knows it again. No file was changed. What
    /// was staged is not staged any more.
    Reattached {
        /// There are other commits on the branch now than when the folder went
        /// to the Trash. So git shows their changes the other way round, as if
        /// they were undone here. Null when nobody knows.
        branch_moved: Option<bool>,
    },
    /// The folder was gone, and was made again from the last commit of the
    /// branch. With `setup`, that goes on as after `workspace.setup_retry`.
    Recreated {
        recovered_lost: Vec<RecoveredLost>,
        /// The branch that was made for commits on no branch.
        rescued: Option<String>,
    },
    /// The folder was `unmade`, and now it is there. `setup` goes on in it, as
    /// for a new project.
    Made,
}

/// What a folder that was made again does not have.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
#[cfg_attr(
    test,
    derive(TS),
    ts(export, export_to = "project_workspace_removal.ts")
)]
pub enum RecoveredLost {
    UncommittedChanges,
    UntrackedFiles,
    /// Such as `.env` and installed packages.
    IgnoredFiles,
}

/// The answer of `workspace.forget`. No file was touched.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(
    test,
    derive(TS),
    ts(export, export_to = "project_workspace_removal.ts")
)]
pub struct WorkspaceForgotten {
    /// The branch that was made for commits on no branch, because the folder was
    /// gone.
    pub rescued: Option<String>,
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn answers_say_their_outcome() {
        let wire = |it: &WorkspaceRemoval| serde_json::to_value(it).expect("writes");
        assert_eq!(
            wire(&WorkspaceRemoval::Unlinked),
            json!({"outcome": "unlinked"})
        );
        let report = WorkspaceReport {
            seen: "x".to_owned(),
            files_stay: false,
            filters_off: false,
            groups: Vec::new(),
        };
        let changed = wire(&WorkspaceRemoval::WorkspaceChanged { report });
        assert_eq!(changed["outcome"], "workspace_changed");
        assert_eq!(changed["report"]["seen"], "x");
    }

    #[test]
    fn agreeing_is_never_a_default() {
        let params: RemoveWorkspace = serde_json::from_value(json!({"id": "a"})).expect("reads");
        assert_eq!(params.seen, None);
        let confirm = json!({"id": "a", "confirm": true});
        assert!(serde_json::from_value::<RemoveWorkspace>(confirm).is_err());
    }
}
