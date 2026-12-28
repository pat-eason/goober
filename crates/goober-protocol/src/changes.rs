//! What has changed in a workspace, compared with a commit.
//!
//! All names and all text here can come from anybody. Show them as plain text,
//! with the characters of `HIDDEN_CHARACTERS` written out.

use serde::{Deserialize, Serialize};
#[cfg(test)]
use ts_rs::TS;

/// What to compare the files of a workspace with.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
#[cfg_attr(test, derive(TS), ts(export, export_to = "changes.ts"))]
pub enum CompareWith {
    /// The commit at which the branch of the workspace left the one that it was
    /// made from. A project that is a folder has none.
    SinceBase,
    /// The last commit.
    Uncommitted,
}

/// Parameters of `workspace.changes`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
#[cfg_attr(test, derive(TS), ts(export, export_to = "changes.ts"))]
pub struct ListChanges {
    /// The workspace, or a worktree that a build has for itself.
    pub workspace_id: String,
    pub compare: CompareWith,
}

/// The answer of `workspace.changes`. Only when `complete` is true do no files
/// mean that nothing has changed.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(test, derive(TS), ts(export, export_to = "changes.ts"))]
pub struct ChangeList {
    /// The id of the commit. None when there is no commit yet, and then
    /// everything is new.
    pub compared_with: Option<String>,
    /// `since_base` can be asked for too.
    pub has_base: bool,
    /// Sorted by the bytes of their paths.
    pub files: Vec<ChangedFile>,
    /// How many there are, as far as is known. No more than
    /// `CHANGE_LIMITS.files` are listed.
    pub count: u32,
    /// How many are left out because their names are not text. They are in
    /// `count`.
    pub unnamed: u32,
    /// How many files the commit has and the folder has not, because git was
    /// told so, as in a sparse checkout. They are not in `count`.
    pub absent: u32,
    /// Everything was looked at and everything is listed.
    pub complete: bool,
    /// Nobody could say in time which files are new to git. Any number of them
    /// can be missing here.
    pub untracked_unknown: bool,
    /// The settings of the repository name filters, and those did not run. A
    /// file that only a filter knows to be unchanged may be listed.
    pub filters_off: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(test, derive(TS), ts(export, export_to = "changes.ts"))]
pub struct ChangedFile {
    /// From the top of the workspace on. As it is on the drive, with any hidden
    /// characters.
    pub path: String,
    /// What it is called in the commit, if git takes it for the same file.
    /// `files.diff` wants to know.
    pub old_path: Option<String>,
    pub kind: ChangeKind,
    /// Git does not know it. Nobody has added it.
    pub untracked: bool,
    /// Something is staged that is neither in the commit nor in the file.
    pub staged_differs: bool,
    /// Git was told not to look at it, so `git status` does not show it.
    pub hidden: Option<HiddenFromGit>,
    /// None when nobody counted.
    pub lines: Option<LineCount>,
    /// It is not compared by lines.
    pub binary: bool,
    /// Usually holds secrets, going by its name or the old one. Ask before
    /// showing what is in it.
    pub secrets_hint: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(test, derive(TS), ts(export, export_to = "changes.ts"))]
pub struct LineCount {
    pub added: u32,
    pub removed: u32,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
#[cfg_attr(test, derive(TS), ts(export, export_to = "changes.ts"))]
pub enum ChangeKind {
    Added,
    Modified,
    Deleted,
    Renamed,
    /// A file has become a link, or the other way round.
    TypeChanged,
    /// A merge has stopped at it.
    Conflicted,
    /// A repository inside of this one. Nobody looks into it.
    Nested,
    /// Only the index has it: it was added and then deleted.
    StagedOnly,
    /// Git was told not to look at it, so nobody knows whether it has changed.
    /// `files.diff` can say.
    Hidden,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
#[cfg_attr(test, derive(TS), ts(export, export_to = "changes.ts"))]
pub enum HiddenFromGit {
    AssumeUnchanged,
    SkipWorktree,
}

/// Parameters of `files.diff`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
#[cfg_attr(test, derive(TS), ts(export, export_to = "changes.ts"))]
pub struct GetDiff {
    /// The workspace, or a worktree that a build has for itself.
    pub workspace_id: String,
    /// The file, from the top of the workspace on.
    pub path: String,
    /// What it is called in the commit, as `workspace.changes` says.
    #[serde(default)]
    #[cfg_attr(test, ts(optional))]
    pub old_path: Option<String>,
    pub compare: CompareWith,
    /// Show it as text, whatever it is. What is no text gets a mark in its
    /// place.
    #[serde(default)]
    #[cfg_attr(test, ts(optional, as = "Option<bool>"))]
    pub as_text: bool,
    /// Show it although it is large.
    #[serde(default)]
    #[cfg_attr(test, ts(optional, as = "Option<bool>"))]
    pub show_anyway: bool,
    /// Show every line of the file, with what has changed in its place.
    #[serde(default)]
    #[cfg_attr(test, ts(optional, as = "Option<bool>"))]
    pub all_lines: bool,
}

/// The answer of `files.diff`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(test, derive(TS), ts(export, export_to = "changes.ts"))]
pub struct FileDiff {
    /// The id of the commit. None when there is no commit yet.
    pub compared_with: Option<String>,
    pub state: DiffState,
    /// What the commit has. None when it does not have the file.
    pub old: Option<DiffSide>,
    /// What the folder has. None when the file is gone.
    pub new: Option<DiffSide>,
    /// Only when `state` is `ok`.
    pub hunks: Vec<DiffHunk>,
    /// None when nobody counted.
    pub lines: Option<LineCount>,
    /// The same as in the list.
    pub secrets_hint: bool,
    /// The settings of the repository name filters, and those did not run. What
    /// is different may be only what a filter would have changed back.
    pub filters_off: bool,
    /// Stands for what the folder has. None when it has too much or did not
    /// stay the same. `files.mark_viewed` wants it.
    pub content_id: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
#[cfg_attr(test, derive(TS), ts(export, export_to = "changes.ts"))]
pub enum DiffState {
    Ok,
    /// No line is different. `old` and `new` can be, and so can line ends that
    /// git does not mind.
    Same,
    /// Over `CHANGE_LIMITS.lines` or `CHANGE_LIMITS.bytes`. Ask again with
    /// `show_anyway`.
    Large,
    /// It is not shown: over `CHANGE_LIMITS.mostBytes`, too large for one answer
    /// once it is written as JSON, or one of the files is over
    /// `CHANGE_LIMITS.fileBytes`.
    TooLarge,
    /// One of the two is no text: it has zero bytes near its start.
    Binary,
    /// Both look like text, but the repository says that they are not to be
    /// compared as such. Ask again with `as_text`.
    MarkedBinary,
    /// Text in another encoding, or no text. Ask again with `as_text`.
    NotUtf8,
    /// A repository of its own, or a file in one that this one does not have.
    /// Nobody looks into it.
    Nested,
    /// The file is only online, and was not fetched.
    NotDownloaded,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(test, derive(TS), ts(export, export_to = "changes.ts"))]
pub struct DiffSide {
    pub kind: DiffSideKind,
    /// In bytes. Of a repository it says nothing.
    pub size: u64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
#[cfg_attr(test, derive(TS), ts(export, export_to = "changes.ts"))]
pub enum DiffSideKind {
    File,
    /// A file that can be run.
    Executable,
    /// Its text is where it leads. It is never followed.
    Link,
    Repository,
}

/// Lines that belong together. Lines are counted as in `files.read`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(test, derive(TS), ts(export, export_to = "changes.ts"))]
pub struct DiffHunk {
    /// The number of the first line in the old file. With `old_lines` 0, of the
    /// line before.
    pub old_start: u32,
    pub old_lines: u32,
    /// The same in the new file.
    pub new_start: u32,
    pub new_lines: u32,
    /// What git takes for the heading of these lines, such as the name of a
    /// function. Often empty, and it can be cut off.
    pub section: String,
    pub parts: Vec<DiffPart>,
}

/// Lines of one kind that follow each other.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(test, derive(TS), ts(export, export_to = "changes.ts"))]
pub struct DiffPart {
    pub kind: DiffPartKind,
    /// Each line ends with `\n`, except the last one of a file that has none at
    /// its end.
    pub text: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
#[cfg_attr(test, derive(TS), ts(export, export_to = "changes.ts"))]
pub enum DiffPartKind {
    /// In both files.
    Context,
    Added,
    Removed,
}

/// Parameters of `files.mark_viewed`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
#[cfg_attr(test, derive(TS), ts(export, export_to = "changes.ts"))]
pub struct MarkViewed {
    /// The workspace, or a worktree that a build has for itself.
    pub workspace_id: String,
    /// The file, from the top of the workspace on. It can be gone: that is
    /// something to have seen too.
    pub path: String,
    /// What was on screen, as `files.diff` says.
    pub content_id: String,
}

/// Parameters of `files.unmark_viewed`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
#[cfg_attr(test, derive(TS), ts(export, export_to = "changes.ts"))]
pub struct UnmarkViewed {
    pub workspace_id: String,
    pub path: String,
}

/// The live message `files.viewed_changed`: a file of this workspace was marked
/// as viewed, or lost its mark. Everybody gets it who follows the events. It
/// does not say which file.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(test, derive(TS), ts(export, export_to = "changes.ts"))]
pub struct ViewedChanged {
    pub workspace_id: String,
}

/// Parameters of `files.viewed_list`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
#[cfg_attr(test, derive(TS), ts(export, export_to = "changes.ts"))]
pub struct ListViewed {
    pub workspace_id: String,
    /// The files to say it for, as `workspace.changes` lists them. No more than
    /// `CHANGE_LIMITS.files`. The engine stores no path, so it cannot name the
    /// marked files by itself.
    pub paths: Vec<String>,
}

/// The answer of `files.viewed_list`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(test, derive(TS), ts(export, export_to = "changes.ts"))]
pub struct ViewedFiles {
    /// One for each path, in the order in which they were asked for. None for a
    /// file without a mark.
    pub marks: Vec<Option<ViewedMark>>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
#[cfg_attr(test, derive(TS), ts(export, export_to = "changes.ts"))]
pub enum ViewedMark {
    /// The file is as it was when it was marked.
    Viewed,
    /// The file has changed since it was marked.
    Changed,
    /// It was marked, but nobody could say in time what is in it now, or it has
    /// become too large or is only online. Do not show it as viewed.
    Unknown,
}
