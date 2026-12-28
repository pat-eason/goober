//! Coding runs: a coding tool of the user's, at work in a project.

use std::fmt;

use serde::{Deserialize, Serialize};
#[cfg(test)]
use ts_rs::TS;

use crate::workspace::StoredText;

/// One run. It stays the same when it is parked and resumed, also in another
/// terminal.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(test, derive(TS), ts(export, export_to = "agents.ts"))]
pub struct CodingRun {
    pub id: String,
    pub project_id: String,
    /// The session that it was started from, if it was.
    pub session_id: Option<String>,
    /// Which tool, such as `claude`.
    pub tool: String,
    /// The folder that it works in.
    pub folder: StoredText,
    #[cfg_attr(test, ts(as = "CodingRunState"))]
    pub state: String,
    /// Its terminal, or the last one it had. That one may have been closed.
    pub terminal_id: Option<String>,
    /// Whether Goober knows which conversation it was, so that it can go on.
    pub can_resume: bool,
    /// Its tool reported another conversation after the one that the run is
    /// bound to, so Goober is not certain which one is the run's. It goes on
    /// with the first one only without a text.
    pub session_changed: bool,
    /// Milliseconds since 1970, UTC.
    pub created_at: i64,
    /// When it got into its state.
    pub changed_at: i64,
    /// What its tool said last that it works on, also after its program has ended:
    /// one line, cleaned like the title of a terminal. The tool can say anything,
    /// so it is text to be shown and nothing else. Null when it said nothing, when
    /// that looks like a key, and after it was purged. While the program runs this
    /// can be a minute behind the title of its terminal.
    pub last_title: Option<String>,
    /// Null when its program does not run.
    pub live: Option<CodingRunLive>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
#[cfg_attr(test, derive(TS), ts(export, export_to = "agents.ts"))]
pub enum CodingRunState {
    /// Its program was started and has not reported yet.
    Starting,
    /// It waits for something to do.
    Idle,
    Working,
    /// It waits for the user. `live.reason` says what for.
    NeedsYou,
    /// A turn has ended, and the user has not looked at it.
    Done,
    /// A turn has ended, and agents that it started go on.
    WorkingBackground,
    /// A turn has ended with an error of the provider.
    Errored,
    /// Ended by the user, to be resumed.
    Parked,
    /// Its program has ended.
    Ended,
    /// The engine ended before its program did.
    Lost,
    /// It was working, and nobody can say whether it still is.
    Unknown,
}

/// What is known about a run while its program runs. It is kept in memory only.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(test, derive(TS), ts(export, export_to = "agents.ts"))]
pub struct CodingRunLive {
    #[cfg_attr(test, ts(as = "Option<CodingRunReason>"))]
    pub reason: Option<String>,
    /// What it asks. Null when it did not say, which is no reason not to open
    /// its terminal.
    pub question: Option<CodingQuestion>,
    /// Things that go on beside the session, such as a server, as it said last.
    pub running: u32,
    /// Times at which it will wake up by itself.
    pub wakeups: u32,
    /// When it last reported something. Milliseconds since 1970, UTC.
    pub reported_at: Option<i64>,
    /// What it did last. Null when it has done nothing yet.
    pub last_step: Option<CodingStep>,
}

/// Something that a run did, without saying with what.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(test, derive(TS), ts(export, export_to = "agents.ts"))]
pub struct CodingStep {
    #[cfg_attr(test, ts(as = "CodingStepKind"))]
    pub kind: String,
    /// When it was done. Milliseconds since 1970, UTC.
    pub at: i64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
#[cfg_attr(test, derive(TS), ts(export, export_to = "agents.ts"))]
pub enum CodingStepKind {
    /// It ran a command.
    #[serde(rename = "command")]
    Ran,
    /// It changed or made a file.
    Edit,
    Read,
    /// It looked for something in the project.
    Search,
    /// It read or searched the web.
    Web,
    Other,
}

/// The payload of the live message `coding_run.step`. It is sent at most once a
/// second for each run, with the step that was the last one by then.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(test, derive(TS), ts(export, export_to = "agents.ts"))]
pub struct CodingStepDone {
    pub id: String,
    pub step: CodingStep,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
#[cfg_attr(test, derive(TS), ts(export, export_to = "agents.ts"))]
pub enum CodingRunReason {
    /// `needs_you`: it has not reported that it started. It may be asking
    /// something before that, or the user has turned hooks off in its settings.
    NotReported,
    /// `needs_you`: it wants a permission or an answer.
    Question,
    /// `unknown`: no report and nothing on its terminal for two minutes.
    Silent,
    /// `unknown`: its program was stopped, for example with Ctrl-Z.
    Stopped,
    /// `starting`: nothing has reported for a while, from a tool that reports
    /// nothing before its first turn, and only once the user has trusted
    /// Goober's hook. Goober only knows that the program is running.
    Untracked,
}

/// What a run asks the user. The text is from an agent, and can have been
/// written to mislead: show it as text and as theirs.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(test, derive(TS), ts(export, export_to = "agents.ts"))]
pub struct CodingQuestion {
    /// The tool that it wants to use.
    pub tool: Option<String>,
    /// What `text` is. Null together with it.
    #[cfg_attr(test, ts(as = "Option<CodingQuestionAbout>"))]
    pub about: Option<String>,
    /// One line of at most 500 characters, and a note when it was longer.
    pub text: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
#[cfg_attr(test, derive(TS), ts(export, export_to = "agents.ts"))]
pub enum CodingQuestionAbout {
    #[serde(rename = "command")]
    CommandLine,
    File,
    Url,
    Question,
}

/// The payload of the live message `coding_run.question`. It is sent when a run
/// asks something and when that is over, and never again.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(test, derive(TS), ts(export, export_to = "agents.ts"))]
pub struct CodingQuestionChanged {
    pub id: String,
    pub question: Option<CodingQuestion>,
}

/// Parameters of `coding_run.start`.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
#[cfg_attr(test, derive(TS), ts(export, export_to = "agents.ts", optional_fields))]
pub struct StartCodingRun {
    pub project_id: String,
    /// The session that it is started from.
    #[serde(default)]
    pub session_id: Option<String>,
    /// What it should do. Without it the user types that in the terminal.
    #[serde(default)]
    pub brief: Option<String>,
    /// Which tool, such as `codex`. Left out, it is the project's own, or else
    /// that of the settings.
    #[serde(default)]
    pub tool: Option<String>,
    /// The folder to work in: one inside of the project's workspace or of one of
    /// its build worktrees. Left out, it is the workspace.
    #[serde(default)]
    pub folder: Option<String>,
    pub cols: u16,
    pub rows: u16,
}

/// Parameters of `coding_run.resume`.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
#[cfg_attr(test, derive(TS), ts(export, export_to = "agents.ts", optional_fields))]
pub struct ResumeCodingRun {
    pub id: String,
    /// What to say next. With it, a run that is `done` or `idle` is parked first.
    #[serde(default)]
    pub prompt: Option<String>,
    pub cols: u16,
    pub rows: u16,
}

/// Leaves out what the user wrote.
impl fmt::Debug for StartCodingRun {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("StartCodingRun")
            .field("project_id", &self.project_id)
            .field("brief", &self.brief.is_some())
            .finish_non_exhaustive()
    }
}

/// Leaves out what the user wrote.
impl fmt::Debug for ResumeCodingRun {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("ResumeCodingRun")
            .field("id", &self.id)
            .field("prompt", &self.prompt.is_some())
            .finish_non_exhaustive()
    }
}

/// Parameters of `coding_run.list`.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields, default)]
#[cfg_attr(test, derive(TS), ts(export, export_to = "agents.ts", optional_fields))]
pub struct ListCodingRuns {
    /// Only those of this project.
    pub project_id: Option<String>,
    /// The `next` of the page before this one.
    pub after: Option<u64>,
    /// At most and by default `Limits::PAGE`.
    pub limit: Option<u32>,
}

/// Parameters of `coding_tool.project_settings`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
#[cfg_attr(test, derive(TS), ts(export, export_to = "agents.ts", optional_fields))]
pub struct ProjectToolSettings {
    pub tool: String,
    pub project_id: String,
    /// The folder that a run would work in: one inside of the project's
    /// workspace or of one of its build worktrees. Left out, it is the
    /// workspace.
    #[serde(default)]
    pub folder: Option<String>,
}

/// The answer of `coding_tool.project_settings`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(test, derive(TS), ts(export, export_to = "agents.ts"))]
pub struct ProjectToolSettingsFound {
    /// Folders of the tool's own settings that it would read for a run there,
    /// such as `.codex`, from the outermost in. Goober has opened none of them,
    /// and judges nothing in them. Empty when there are none, or the tool has no
    /// such folder.
    pub folders: Vec<String>,
}

/// Parameters of `coding_tool.check`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
#[cfg_attr(test, derive(TS), ts(export, export_to = "agents.ts"))]
pub struct CheckCodingTool {
    pub tool: String,
}

/// The answer of `coding_tool.check`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(test, derive(TS), ts(export, export_to = "agents.ts"))]
pub struct CodingToolChecked {
    /// Such as `2.1.348`.
    pub version: String,
    /// It is older than what Goober needs, which is `oldest`.
    pub too_old: bool,
    pub oldest: String,
    /// It is new enough and still does not take what Goober passes to it.
    pub unsupported: bool,
    /// Where it is. Null when the shell started it and did not say where.
    pub path: Option<String>,
    /// It was found at the path that the user set, and not by their shell.
    pub at_path: bool,
}

/// Parameters of `coding_tool.hooks`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
#[cfg_attr(test, derive(TS), ts(export, export_to = "agents.ts"))]
pub struct ShowCodingToolHooks {
    pub tool: String,
}

/// The answer of `coding_tool.hooks`: what the user has to trust in the tool
/// itself before it reports anything. Goober can neither do that nor see it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(test, derive(TS), ts(export, export_to = "agents.ts"))]
pub struct CodingToolHooks {
    /// All that Goober passes to the tool, exactly as it does. Empty for a tool
    /// that runs them without asking.
    pub to_trust: Vec<CodingToolHook>,
    /// How each of the commands begins. The word after it is the event, and then
    /// the command is over.
    pub begins: Option<String>,
    /// The same hooks as lines for the tool's own settings file, for a user who
    /// wants to put them there. Goober does not open that file.
    pub by_hand: Option<String>,
    /// Whether the newest run with this tool has reported anything. Null when
    /// there was none.
    pub last_run_reported: Option<bool>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(test, derive(TS), ts(export, export_to = "agents.ts"))]
pub struct CodingToolHook {
    /// In the tool's own words, such as `Stop`.
    pub event: String,
    /// Shell text, as the tool gets it and shows it.
    pub command: String,
}

/// Parameters of `coding_tool.set_path`.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
#[cfg_attr(test, derive(TS), ts(export, export_to = "agents.ts", optional_fields))]
pub struct SetCodingToolPath {
    pub tool: String,
    /// An absolute path to the program, or one that begins with `~/`. The name of
    /// the file has to begin with that of the tool's program. It is used only
    /// when the user's shell does not find the tool. Left out, there is none.
    #[serde(default)]
    pub path: Option<String>,
}

/// Leaves out the path.
impl fmt::Debug for SetCodingToolPath {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("SetCodingToolPath")
            .field("tool", &self.tool)
            .field("path", &self.path.is_some())
            .finish()
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn printing_shows_nothing_the_user_wrote() {
        let start: StartCodingRun = serde_json::from_value(json!({
            "project_id": "p", "brief": "canary", "folder": "/canary", "cols": 80, "rows": 24,
        }))
        .expect("reads");
        let resume: ResumeCodingRun =
            serde_json::from_value(json!({"id": "r", "prompt": "canary", "cols": 80, "rows": 24}))
                .expect("reads");
        let path: SetCodingToolPath =
            serde_json::from_value(json!({"tool": "claude", "path": "/canary"})).expect("reads");
        for printed in [
            format!("{start:?}"),
            format!("{resume:?}"),
            format!("{path:?}"),
        ] {
            assert!(!printed.contains("canary"), "{printed}");
        }
    }

    #[test]
    fn a_run_takes_no_options_of_the_tool() {
        for more in ["argv", "permission_mode", "env", "settings"] {
            let mut start = json!({"project_id": "p", "cols": 80, "rows": 24});
            start[more] = json!("x");
            assert!(
                serde_json::from_value::<StartCodingRun>(start).is_err(),
                "{more}"
            );
        }
    }
}
