//! The files of a workspace, for looking at them.
//!
//! All names and all text here can come from anybody. Show them as plain text,
//! with the characters of `HIDDEN_CHARACTERS` written out.

use serde::{Deserialize, Serialize};
#[cfg(test)]
use ts_rs::TS;

/// Limits of the methods about files.
pub struct FileLimits;

impl FileLimits {
    /// Workspaces that are watched at the same time, by all connections
    /// together.
    pub const WATCHES: usize = 2;
    /// Lines in the answer of `files.search`.
    pub const FOUND: usize = 300;
    /// Characters of each of those lines.
    pub const FOUND_LINE: usize = 200;
}

/// Parameters of `files.list`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
#[cfg_attr(test, derive(TS), ts(export, export_to = "files.ts"))]
pub struct ListFiles {
    /// The workspace, or a worktree that a build has for itself.
    pub workspace_id: String,
    /// The folder, from the top of the workspace on, such as `src/app`. Empty
    /// for the top itself.
    pub folder: String,
    /// Also list what git ignores.
    #[serde(default)]
    #[cfg_attr(test, ts(optional, as = "Option<bool>"))]
    pub show_ignored: bool,
}

/// The answer of `files.list`: one folder, and nothing of what is in those
/// inside of it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(test, derive(TS), ts(export, export_to = "files.ts"))]
pub struct FileList {
    /// Sorted by the bytes of their names. What git keeps in `.git` is not in
    /// it.
    pub entries: Vec<FileEntry>,
    /// There are more entries. These are the first `FILE_LIMITS.entries`.
    pub truncated: bool,
    /// How many are left out because their names are not text.
    pub unnamed: u32,
    /// How many are left out because git ignores them.
    pub ignored: u32,
    pub marks: FileMarks,
}

/// Whether the entries of a list have marks.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
#[cfg_attr(test, derive(TS), ts(export, export_to = "files.ts"))]
pub enum FileMarks {
    /// An entry without a mark is as in the last commit.
    Known,
    /// Git did not answer in time or could not answer. Every entry is listed,
    /// also those that git ignores.
    Unknown,
    /// The folder is in no repository.
    None,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(test, derive(TS), ts(export, export_to = "files.ts"))]
pub struct FileEntry {
    /// As it is on the drive, with any hidden characters.
    pub name: String,
    pub kind: FileKind,
    /// In bytes. Of a folder it says nothing.
    pub size: u64,
    /// Usually holds secrets, going by its name. Ask before showing what is in
    /// it.
    pub secrets_hint: bool,
    /// What git says about it, compared with the last commit.
    pub mark: Option<FileMark>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
#[cfg_attr(test, derive(TS), ts(export, export_to = "files.ts"))]
pub enum FileMark {
    /// Of a folder: something in it is not as in the commit.
    Changed,
    /// The next commit will have it.
    Added,
    /// Git does not know it.
    Untracked,
    /// Git was told to leave it alone. Only with `show_ignored`.
    Ignored,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
#[cfg_attr(test, derive(TS), ts(export, export_to = "files.ts"))]
pub enum FileKind {
    File,
    Folder,
    /// It is never followed, so nobody looked at where it leads.
    Link,
    /// A pipe, a socket or a device. It cannot be read.
    Other,
}

/// Parameters of `files.read`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
#[cfg_attr(test, derive(TS), ts(export, export_to = "files.ts"))]
pub struct ReadFile {
    /// The workspace, or a worktree that a build has for itself.
    pub workspace_id: String,
    /// The file, from the top of the workspace on, such as `src/main.rs`.
    pub path: String,
}

/// The answer of `files.read`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(test, derive(TS), ts(export, export_to = "files.ts"))]
pub struct FileContent {
    pub state: FileState,
    /// Of the whole file, in bytes.
    pub size: u64,
    /// The same as in the list.
    pub secrets_hint: bool,
    /// What is in it. Only when `state` is `ok`.
    pub text: Option<FileText>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
#[cfg_attr(test, derive(TS), ts(export, export_to = "files.ts"))]
pub enum FileState {
    Ok,
    /// Over `FILE_LIMITS.bytes`, or too large for one answer once it is written
    /// as JSON.
    TooLarge,
    /// No text: it has zero bytes near its start.
    Binary,
    /// No text, or text in another encoding.
    NotUtf8,
    /// It is only online, and was not fetched.
    NotDownloaded,
}

/// The text of a file. Lines end with `\n` and with nothing else, as they do for
/// git, and their numbers start at 1.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(test, derive(TS), ts(export, export_to = "files.ts"))]
pub struct FileText {
    /// The first `FILE_LIMITS.lines` lines.
    pub text: String,
    /// How many lines the whole file has.
    pub lines: u32,
    /// There is more than `text`.
    pub truncated: bool,
    /// Lines with more than `FILE_LIMITS.longLine` characters. They are in
    /// `text` as they are.
    pub long_lines: Vec<LongLine>,
    /// The numbers of the lines with a carriage return in them that is not at
    /// their end. Other programs may start a new line there.
    pub lone_cr: Vec<u32>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(test, derive(TS), ts(export, export_to = "files.ts"))]
pub struct LongLine {
    pub line: u32,
    /// How long it is, in characters.
    pub chars: u32,
}

/// Parameters of `files.search`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
#[cfg_attr(test, derive(TS), ts(export, export_to = "files.ts"))]
pub struct SearchFiles {
    /// The workspace, or a worktree that a build has for itself.
    pub workspace_id: String,
    /// At most 200 characters, in one line. Capitals do not matter, and nothing in
    /// it stands for something else.
    pub text: String,
}

/// The answer of `files.search`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(test, derive(TS), ts(export, export_to = "files.ts"))]
pub struct FoundLines {
    /// The lines with the text, at most `FILE_LIMITS.found`. Those of a file are
    /// together, and so are the files of a folder.
    pub lines: Vec<FoundLine>,
    /// How many files were looked through.
    pub files: u32,
    /// How many entries were not, because of their names: what usually holds
    /// secrets, and other repositories. What git ignores is not counted.
    pub left_out: u32,
    pub end: SearchEnd,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(test, derive(TS), ts(export, export_to = "files.ts"))]
pub struct FoundLine {
    /// From the top of the workspace on.
    pub path: String,
    pub line: u32,
    /// The line, or the part of it around the text. Keys in it are left out.
    pub text: String,
    pub cut_before: bool,
    pub cut_after: bool,
}

/// Where a search ended.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
#[cfg_attr(test, derive(TS), ts(export, export_to = "files.ts"))]
pub enum SearchEnd {
    /// Everything was looked through.
    All,
    /// There are more lines with this text.
    MoreLines,
    /// There were too many files, or it took too long.
    NotAllFiles,
}

/// Parameters of `files.watch` and `files.unwatch`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
#[cfg_attr(test, derive(TS), ts(export, export_to = "files.ts"))]
pub struct WatchFiles {
    /// The workspace, or a worktree that a build has for itself.
    pub workspace_id: String,
}

/// The live message `files.changed`. Only who watches the workspace gets it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(test, derive(TS), ts(export, export_to = "files.ts"))]
pub struct FilesChanged {
    pub workspace_id: String,
    /// In how many folders something changed. At least that many: see `missed`.
    pub count: u32,
    /// Something was committed, staged or checked out.
    pub git_changed: bool,
    /// Changes were lost, or there were too many to keep. Look at everything
    /// again that is on screen.
    pub missed: bool,
}

/// The live message `files.watch_ended`: nothing more comes about this
/// workspace, because its folder is gone, was moved, or is being removed.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(test, derive(TS), ts(export, export_to = "files.ts"))]
pub struct WatchEnded {
    pub workspace_id: String,
}
