//! The work area: which tabs a session has, how they are arranged, where every
//! program is and what waits for the user.
//!
//! A layout holds ids, kinds, sizes and switches. It has no name and no path:
//! those of files stand beside it, and those of terminals, runs, sessions and
//! threads are where they always are.

use serde::{Deserialize, Serialize};
#[cfg(test)]
use ts_rs::TS;

use crate::changes::CompareWith;
use crate::workspace::StoredText;
#[cfg(test)]
use crate::workspace::WorkspaceState;

/// The most that a layout can have.
pub struct LayoutLimits;

impl LayoutLimits {
    /// Splits and the stack in them, on the longest way down.
    pub const DEPTH: usize = 6;
    pub const TABS: usize = 48;
    /// Tabs that are a terminal or a coding run. Each has a screen.
    pub const PROGRAMS: usize = 16;
    /// The part of a split that its first half gets.
    pub const RATIO: (f64, f64) = (0.05, 0.95);
    /// How wide the drawer is, in pixels.
    pub const DRAWER: (u32, u32) = (280, 640);
    /// The path of a file in a tab, as UTF-8.
    pub const PATH_BYTES: usize = 1024;
}

/// What a layout belongs to: `{"session": "<its id>"}`, `{"new": "<the id of a
/// project>"}` or `"home"`.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
#[cfg_attr(test, derive(TS), ts(export, export_to = "work_layout.ts"))]
pub enum Place {
    Session(String),
    /// The session that a project does not have yet. `work_layout.adopt` makes
    /// its layout that of the session, once there is one.
    New(String),
    /// Terminals that belong to no project.
    Home,
}

/// Part of a layout: `{"split": {...}}` or `{"stack": {...}}`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
#[cfg_attr(test, derive(TS), ts(export, export_to = "work_layout.ts"))]
pub enum LayoutNode {
    Split(LayoutSplit),
    Stack(LayoutStack),
}

/// Two parts next to each other.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
#[cfg_attr(test, derive(TS), ts(export, export_to = "work_layout.ts"))]
pub struct LayoutSplit {
    /// Made by the client, like those of stacks and tabs, and used once in a
    /// layout: 26 characters, as `Id` in the engine makes them.
    pub id: String,
    pub direction: SplitDirection,
    /// How much of it `a` gets, within `LAYOUT_LIMITS.ratio`.
    pub ratio: f64,
    /// On the left or at the top.
    pub a: Box<LayoutNode>,
    pub b: Box<LayoutNode>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
#[cfg_attr(test, derive(TS), ts(export, export_to = "work_layout.ts"))]
pub enum SplitDirection {
    /// Side by side.
    Row,
    /// One above the other.
    Column,
}

/// Tabs of which one is shown.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
#[cfg_attr(test, derive(TS), ts(export, export_to = "work_layout.ts"))]
pub struct LayoutStack {
    pub id: String,
    /// Empty only when it is all there is of the place `home`.
    pub tabs: Vec<LayoutTab>,
    /// The id of the tab that is shown. Null when there is none.
    pub active: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
#[cfg_attr(test, derive(TS), ts(export, export_to = "work_layout.ts"))]
pub struct LayoutTab {
    pub id: String,
    pub kind: TabKind,
    /// The id of what it shows. Null only for the session that is still to
    /// come, in the place `new`.
    pub r#ref: Option<String>,
    /// Of a tab with a file. Null for any other.
    pub flags: Option<FileFlags>,
}

/// What a tab shows. It comes from what the user did, and never from what a
/// program, a file or an agent said.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
#[cfg_attr(test, derive(TS), ts(export, export_to = "work_layout.ts"))]
pub enum TabKind {
    /// The chat. A session has it once in its layout.
    Session,
    /// One of the threads of that session.
    Thread,
    /// The plan of that session. `ref` is the id of the session.
    Plan,
    CodingRun,
    /// One that no coding run started.
    Terminal,
    /// `ref` is what `work_layout.file_ref` gave.
    File,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
#[cfg_attr(test, derive(TS), ts(export, export_to = "work_layout.ts"))]
pub struct FileFlags {
    /// The folder that the file was opened from, as `workspace.folders` lists
    /// it.
    pub folder: String,
    /// The next file that is looked at takes its place. One tab at most.
    pub preview: bool,
    pub view: FileView,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
#[cfg_attr(test, derive(TS), ts(export, export_to = "work_layout.ts"))]
pub enum FileView {
    Diff,
    Whole,
}

/// What is beside the tabs of a session.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
#[cfg_attr(test, derive(TS), ts(export, export_to = "work_layout.ts"))]
pub struct Drawer {
    pub open: bool,
    pub part: DrawerPart,
    /// Within `LAYOUT_LIMITS.drawer`.
    pub width: u32,
    /// What `work_layout.file_ref` gave for the file that is selected.
    pub selection: Option<String>,
    pub compare: CompareWith,
    /// The one folder that it shows, as `workspace.folders` lists it. Null for
    /// all that belong to the project itself.
    pub folder: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
#[cfg_attr(test, derive(TS), ts(export, export_to = "work_layout.ts"))]
pub enum DrawerPart {
    Files,
    Changes,
    PullRequest,
}

/// The layout of a place. What `work_layout.get` answers, and every method that
/// changes one.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(test, derive(TS), ts(export, export_to = "work_layout.ts"))]
pub struct WorkLayout {
    pub place: Place,
    /// Zero while nobody has arranged anything. Otherwise only good for being
    /// sent back as `base_version`: it says nothing about how often it changed.
    pub version: i64,
    pub layout: LayoutNode,
    /// Null for a place that is not a session.
    pub drawer: Option<Drawer>,
    /// The files that `layout` and `drawer` refer to, each once.
    pub files: Vec<LayoutFile>,
}

/// A file that a tab or the drawer refers to.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(test, derive(TS), ts(export, export_to = "work_layout.ts"))]
pub struct LayoutFile {
    pub r#ref: String,
    pub folder_id: String,
    /// From the top of that folder on, with any hidden characters. Anybody can
    /// have chosen it.
    pub path: StoredText,
}

/// Parameters of `work_layout.get` and `work_layout.touch`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
#[cfg_attr(test, derive(TS), ts(export, export_to = "work_layout.ts"))]
pub struct InPlace {
    pub place: Place,
}

/// Parameters of `work_layout.set`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
#[cfg_attr(
    test,
    derive(TS),
    ts(export, export_to = "work_layout.ts", optional_fields)
)]
pub struct SetWorkLayout {
    pub place: Place,
    pub layout: LayoutNode,
    /// The drawer stays as it is when this is left out.
    #[serde(default)]
    pub drawer: Option<Drawer>,
    /// The `version` that this was made from.
    pub base_version: i64,
}

/// Parameters of `work_layout.adopt`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
#[cfg_attr(test, derive(TS), ts(export, export_to = "work_layout.ts"))]
pub struct AdoptWorkLayout {
    pub project_id: String,
    /// The session of that project that was made from its place `new`.
    pub session_id: String,
}

/// Parameters of `work_layout.take`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
#[cfg_attr(test, derive(TS), ts(export, export_to = "work_layout.ts"))]
pub struct TakeProgram {
    pub kind: ProgramKind,
    pub r#ref: String,
    /// Where it goes.
    pub place: Place,
    /// The id of a stack of that layout. It comes last there, and is shown.
    pub stack: String,
    /// The `version` of the layout of `place`.
    pub base_version: i64,
}

/// A program that has a tab.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
#[cfg_attr(test, derive(TS), ts(export, export_to = "work_layout.ts"))]
pub enum ProgramKind {
    CodingRun,
    /// One that no coding run started.
    Terminal,
}

/// Parameters of `work_layout.find`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
#[cfg_attr(test, derive(TS), ts(export, export_to = "work_layout.ts"))]
pub struct FindProgram {
    pub kind: ProgramKind,
    pub r#ref: String,
}

/// The answer of `work_layout.find`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(test, derive(TS), ts(export, export_to = "work_layout.ts"))]
pub struct ProgramPlace {
    /// Null when it has no tab anywhere.
    pub place: Option<Place>,
}

/// Parameters of `work_layout.elsewhere`.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields, default)]
#[cfg_attr(
    test,
    derive(TS),
    ts(export, export_to = "work_layout.ts", optional_fields)
)]
pub struct ListElsewhere {
    /// Left out, it is about the terminals that belong to no project.
    pub project_id: Option<String>,
}

/// A program that runs without a tab that the user could come upon.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(test, derive(TS), ts(export, export_to = "work_layout.ts"))]
pub struct ProgramElsewhere {
    pub kind: ProgramKind,
    pub r#ref: String,
    /// As in `Terminal` or `CodingRun`.
    pub state: String,
    /// Which tool a coding run is, such as `claude`.
    pub tool: Option<String>,
    /// What the user has called it. Null when they have not.
    pub name: Option<StoredText>,
    /// The session that it has its tab in, which is closed or archived. Null
    /// when it has none.
    pub was: Option<Place>,
    /// Milliseconds since 1970, UTC.
    pub created_at: i64,
}

/// Parameters of `work_layout.file_ref`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
#[cfg_attr(test, derive(TS), ts(export, export_to = "work_layout.ts"))]
pub struct OpenFileRef {
    /// The session whose tab or drawer it is for.
    pub session_id: String,
    /// One of `workspace.folders`.
    pub folder_id: String,
    /// The file, from the top of that folder on.
    pub path: String,
}

/// Parameters of the methods about the whole of a project.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
#[cfg_attr(test, derive(TS), ts(export, export_to = "work_layout.ts"))]
pub struct OfProject {
    pub project_id: String,
}

/// The answer of `work_layout.last`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(test, derive(TS), ts(export, export_to = "work_layout.ts"))]
pub struct LastSession {
    /// Null when no session of the project was ever shown.
    pub session_id: Option<String>,
}

/// What goes on in one place, in numbers. Places where nothing does are left
/// out.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(test, derive(TS), ts(export, export_to = "work_layout.ts"))]
pub struct PlaceMarks {
    /// Null for the programs that have no tab anywhere.
    pub place: Option<Place>,
    /// Not those of coding runs.
    pub terminals_running: u32,
    pub runs_working: u32,
    /// Things that wait for the user.
    pub waiting: u32,
    /// Only those with something to say. They need not be in the layout: a
    /// thread can wait without having a tab.
    pub tabs: Vec<TabMark>,
}

/// `{"kind": ..., "ref": ..., "waiting": {...}}`, or `unsure` in its place.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(test, derive(TS), ts(export, export_to = "work_layout.ts"))]
pub struct TabMark {
    pub kind: TabKind,
    pub r#ref: String,
    #[serde(flatten)]
    pub mark: WaitingMark,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
#[cfg_attr(test, derive(TS), ts(export, export_to = "work_layout.ts"))]
pub enum WaitingMark {
    /// It waits for an answer of the user.
    Waiting(Waiting),
    /// Goober cannot tell whether it does. Say that, and do not call the user.
    Unsure(Unsure),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(test, derive(TS), ts(export, export_to = "work_layout.ts"))]
pub struct Waiting {
    pub why: WaitingWhy,
    /// Milliseconds since 1970, UTC. Of the oldest, when several wait in a tab.
    pub since: i64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
#[cfg_attr(test, derive(TS), ts(export, export_to = "work_layout.ts"))]
pub enum WaitingWhy {
    /// A coding run wants a permission or an answer.
    RunAsks,
    /// Agents in a chat have stopped, and go on when the user says so.
    BurstAsks,
    /// A question was asked there that the user has not decided. Nothing has
    /// stopped for it.
    DecisionOpen,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(test, derive(TS), ts(export, export_to = "work_layout.ts"))]
pub struct Unsure {
    pub why: UnsureWhy,
}

/// Why nobody can say whether a coding run waits. The first four are as in
/// `CodingRunReason`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
#[cfg_attr(test, derive(TS), ts(export, export_to = "work_layout.ts"))]
pub enum UnsureWhy {
    NotReported,
    Silent,
    Stopped,
    Untracked,
    /// It has not ended, and the engine is not in touch with its program.
    NotLive,
}

/// The payload of the live message `work_layout.changed`. Whoever shows this
/// place and has another version asks for it with `work_layout.get`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(test, derive(TS), ts(export, export_to = "work_layout.ts"))]
pub struct WorkLayoutChanged {
    pub place: Place,
    pub version: i64,
}

/// A folder of a project: that of a repository or of the project itself, or one
/// that a build has for itself. All sessions of a project have the same ones.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(test, derive(TS), ts(export, export_to = "work_layout.ts"))]
pub struct ProjectFolder {
    /// For every method that takes a `workspace_id`.
    pub id: String,
    pub kind: FolderKind,
    /// Null for a folder that is not one of a repository.
    pub repository_id: Option<String>,
    /// The coding run of a build.
    pub run_id: Option<String>,
    #[cfg_attr(test, ts(as = "WorkspaceState"))]
    pub state: String,
    /// The name on the drive, and the whole path. Mark hidden characters when
    /// you show them.
    pub name: StoredText,
    pub path: StoredText,
    /// Null for a folder that is not one of a repository.
    pub branch: Option<StoredText>,
    /// What that branch began from: the full name of a branch or a tag, or the id
    /// of a commit. For a branch that was there before the folder it can be that
    /// branch itself. Null like `branch`.
    pub base: Option<StoredText>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
#[cfg_attr(test, derive(TS), ts(export, export_to = "work_layout.ts"))]
pub enum FolderKind {
    Project,
    Build,
}

#[cfg(test)]
mod tests {
    use serde_json::{Value, json};

    use super::*;

    const ID: &str = "01K0000000000000000000000A";

    fn read<T: for<'de> Deserialize<'de>>(json: Value) -> Result<T, serde_json::Error> {
        serde_json::from_value(json)
    }

    #[test]
    fn places_are_one_word_or_one_field() {
        for (place, json) in [
            (Place::Session(ID.into()), json!({"session": ID})),
            (Place::New(ID.into()), json!({"new": ID})),
            (Place::Home, json!("home")),
        ] {
            assert_eq!(serde_json::to_value(&place).expect("serialize"), json);
            assert_eq!(read::<Place>(json).expect("parse"), place);
        }
        for wrong in [
            json!({"project": ID}),
            json!({"session": ID, "new": ID}),
            json!({"session": null}),
            json!(ID),
            json!("session"),
        ] {
            read::<Place>(wrong).expect_err("no place");
        }
    }

    #[test]
    fn a_layout_has_nothing_but_what_is_named_here() {
        let tab = json!({"id": ID, "kind": "terminal", "ref": ID, "flags": null});
        let stack = |tab: &Value| json!({"stack": {"id": ID, "tabs": [tab], "active": ID}});
        let split = json!({"split": {
            "id": ID, "direction": "row", "ratio": 0.5, "a": stack(&tab), "b": stack(&tab),
        }});
        let layout: LayoutNode = read(split.clone()).expect("parse");
        assert_eq!(serde_json::to_value(&layout).expect("serialize"), split);

        for (field, value) in [
            ("title", json!("claude")),
            ("kind", json!("browser")),
            ("kind", json!("changes")),
            ("kind", json!("Terminal")),
            (
                "flags",
                json!({"folder": ID, "preview": false, "view": "diff", "path": "a"}),
            ),
            (
                "flags",
                json!({"folder": ID, "preview": false, "view": "blame"}),
            ),
            (
                "flags",
                json!({"folder": ID, "preview": "a", "view": "diff"}),
            ),
        ] {
            let mut bad = tab.clone();
            bad[field] = value;
            read::<LayoutNode>(stack(&bad)).expect_err("nothing else goes in");
        }
    }

    #[test]
    fn a_mark_is_one_of_two() {
        let mark = |mark| TabMark {
            kind: TabKind::CodingRun,
            r#ref: ID.into(),
            mark,
        };
        let why = WaitingWhy::RunAsks;
        let waiting = mark(WaitingMark::Waiting(Waiting { why, since: 5 }));
        assert_eq!(
            serde_json::to_value(waiting).expect("serialize"),
            json!({"kind": "coding_run", "ref": ID, "waiting": {"why": "run_asks", "since": 5}}),
        );
        let why = UnsureWhy::NotReported;
        let unsure = mark(WaitingMark::Unsure(Unsure { why }));
        assert_eq!(
            serde_json::to_value(unsure).expect("serialize"),
            json!({"kind": "coding_run", "ref": ID, "unsure": {"why": "not_reported"}}),
        );
    }
}
