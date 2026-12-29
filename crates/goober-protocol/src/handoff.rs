//! Wire types: Handoff. From the plan of a session to a coding tool at work.
//!
//! First the user is shown everything that a build starts with, and then they start
//! exactly that. See "Handoff" in `docs/PROTOCOL.md`.

use serde::{Deserialize, Serialize};
#[cfg(test)]
use ts_rs::TS;

use crate::agents::CodingRun;
use crate::chat::{Cost, ProviderProblem};
use crate::claude_plan::UsageCredits;
use crate::decisions::HandoffDecisions;
use crate::plan_documents::{PlanDocumentChanges, PlanDocumentMarks};
use crate::project_workspace::SetupFailure;
#[cfg(test)]
use crate::review::ReviewReason;
use crate::review::{ReviewByHand, ReviewHow, ReviewSend};
use crate::tasks::OutsideScope;
use crate::workspace::StoredText;

// What the user wants to be shown ---------------------------------------------

/// Parameters of `handoff.preview`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
#[cfg_attr(
    test,
    derive(TS),
    ts(export, export_to = "handoff.ts", optional_fields)
)]
pub struct PreviewHandoff {
    /// The session whose plan is built. The run belongs to it.
    pub session_id: String,
    /// The thread that the user came from. The plan is that of its session.
    #[serde(default)]
    pub thread_id: Option<String>,
    /// Which of the project's repositories the build works in. Left out, the
    /// project has to have one folder, and that is the one.
    #[serde(default)]
    pub repository_id: Option<String>,
    /// Such as `codex`. Left out, it is the project's own, or else the one in the
    /// settings.
    #[serde(default)]
    pub tool: Option<String>,
    /// What should be done, or the background of the tasks. May be left out when
    /// there are confirmed tasks.
    #[serde(default)]
    pub brief_source: Option<BriefSource>,
    pub tasks: HandoffTasks,
    /// The ids of decisions that this build is not told of. One that it would not
    /// be told of anyway does no harm.
    #[serde(default)]
    #[cfg_attr(test, ts(optional, as = "Option<Vec<String>>"))]
    pub leave_out_decisions: Vec<String>,
    /// Left out, it is `project`.
    #[serde(default)]
    #[cfg_attr(test, ts(optional, as = "Option<HandoffPlacement>"))]
    pub placement: HandoffPlacement,
}

/// Where a brief comes from.
///
/// More kinds can be added beside these. An engine that does not know a kind answers
/// `brief_source_unknown` and starts nothing.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
#[cfg_attr(test, derive(TS), ts(export, export_to = "handoff.ts"))]
pub enum BriefSource {
    /// The words themselves: typed, taken from a message, or a draft.
    Text(BriefText),
    /// A plan document in the plan of this session, with its title and all of its
    /// text. Only when the user has chosen it: nothing takes one by itself.
    Document(BriefDocument),
    /// Whatever this engine does not know.
    #[serde(other)]
    #[cfg_attr(test, ts(skip))]
    Unknown,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
#[cfg_attr(
    test,
    derive(TS),
    ts(export, export_to = "handoff.ts", optional_fields)
)]
pub struct BriefDocument {
    pub id: String,
    /// The version that the user looks at. An older one than the newest is
    /// `document_changed`. Left out, it is the newest, and the preview says which
    /// that was. Either way only that version can be started.
    #[serde(default)]
    pub version: Option<u32>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
#[cfg_attr(test, derive(TS), ts(export, export_to = "handoff.ts"))]
pub struct BriefText {
    pub text: String,
}

/// Which tasks a build is asked for. There is no default: a build never leaves out
/// open tasks without somebody having said so.
///
/// A review that is confirmed with the start itself would be one more kind here.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
#[cfg_attr(test, derive(TS), ts(export, export_to = "handoff.ts"))]
pub enum HandoffTasks {
    /// The brief is all there is. With open tasks in the plan the answer is
    /// `tasks_open`.
    None,
    /// Those that the user has confirmed with `tasks.confirm`.
    Confirmed(ConfirmedTasks),
    /// "Start without them". The tasks stay open, and the run says how many were
    /// left out.
    WithoutOpen(WithoutOpenTasks),
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
#[cfg_attr(test, derive(TS), ts(export, export_to = "handoff.ts"))]
pub struct ConfirmedTasks {
    pub confirmation_id: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
#[cfg_attr(test, derive(TS), ts(export, export_to = "handoff.ts"))]
pub struct WithoutOpenTasks {
    /// The ids in the `open` of the answer `tasks_open` that the user was shown. It
    /// has to be every open task of the plan and no other.
    pub task_ids: Vec<String>,
}

/// Where a build works.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
#[cfg_attr(test, derive(TS), ts(export, export_to = "handoff.ts"))]
pub enum HandoffPlacement {
    /// In the project's folder, as long as no other build works there.
    #[default]
    Project,
    /// In a folder and on a branch of its own.
    Separate,
    /// In the project's folder beside another build. The user was warned that the
    /// two can get in each other's way.
    ProjectConfirmed,
}

// What the user is shown ------------------------------------------------------

/// The answer of `handoff.preview`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "outcome", rename_all = "snake_case")]
#[cfg_attr(test, derive(TS), ts(export, export_to = "handoff.ts"))]
pub enum HandoffPreviewed {
    Preview(Box<HandoffPreview>),
    /// There are open tasks that nobody has confirmed or left out. Let the user
    /// check them, or start `without_open` with these ids.
    TasksOpen(OpenTasks),
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(test, derive(TS), ts(export, export_to = "handoff.ts"))]
pub struct OpenTasks {
    pub open: Vec<HandoffTask>,
}

/// Everything that a build starts with. If anything of it is different when the
/// user starts it, nothing is started.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(test, derive(TS), ts(export, export_to = "handoff.ts"))]
pub struct HandoffPreview {
    /// For `handoff.confirm`, once.
    pub preview_id: String,
    /// Milliseconds from now until it can no longer be started.
    pub expires_in_ms: u64,
    pub project_id: String,
    pub session_id: String,
    pub thread_id: Option<String>,
    /// All that the coding tool is given, to the letter. Show it as plain text.
    pub text: String,
    /// How long that is, in bytes.
    pub size: u32,
    /// How long it can be.
    pub limit: u32,
    /// The characters that stand written out in the text, each of them once. Empty
    /// when all is as it was written.
    pub written_out: Vec<WrittenOut>,
    /// The plan document that is the brief, in the version that the text has, and what
    /// is different in it from the last version that the user said they have read or
    /// has handed off, whichever is newer. That one is `since`, and it is null when
    /// there is none. Then the whole text is new. The marks go by what the user has
    /// read, and `waiting` changes are not in the text. Null for any other brief.
    pub document: Option<PlanDocumentChanges>,
    pub tool: HandoffTool,
    /// The project's folder. With `separate`, the one that the build's folder is
    /// made from.
    pub folder: HandoffFolder,
    pub placement: HandoffPlacement,
    /// Only with the placement `separate`.
    pub separate: Option<SeparateFolder>,
    /// The build that works in this folder now. While it does, `handoff.confirm`
    /// starts none with the placement `project`.
    pub running: Option<RunningBuild>,
    /// A run of this tool that is open in this folder already, and that the text can go
    /// to instead of starting another one. Of several it is one that can take it now, and
    /// of those the one that was used last. Null when none is open, and while something
    /// else is at work in the folder.
    pub open: Option<OpenTool>,
    /// The tasks in this build, in their order.
    pub tasks: Vec<HandoffTask>,
    /// The open tasks of the plan that the user has left out of it.
    pub tasks_left_out: Vec<HandoffTask>,
    /// Open tasks of the project that are in other plans or in none.
    pub outside_scope: OutsideScope,
    /// What the build is told of the decisions. Its `left_out` says how many more
    /// there are than fit into a build.
    pub decisions: HandoffDecisions,
    /// Those that the user has left out.
    pub decisions_left_out: HandoffDecisions,
    /// What the user should know and what does not keep the build from starting.
    pub notes: Vec<HandoffNote>,
}

/// A task by its name.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(test, derive(TS), ts(export, export_to = "handoff.ts"))]
pub struct HandoffTask {
    pub task_id: String,
    pub number: u32,
    pub revision: u32,
    pub title: StoredText,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(test, derive(TS), ts(export, export_to = "handoff.ts"))]
pub struct WrittenOut {
    /// As it stands in the text, such as `<U+202E>` or `<U+0040>`.
    pub shown: String,
    pub why: WhyWrittenOut,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
#[cfg_attr(test, derive(TS), ts(export, export_to = "handoff.ts"))]
pub enum WhyWrittenOut {
    /// Nobody would see it.
    Hidden,
    /// This coding tool takes it for something to do, such as a file to read or a
    /// command to run.
    ToolCommand,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(test, derive(TS), ts(export, export_to = "handoff.ts"))]
pub struct HandoffTool {
    /// Such as `codex`.
    pub id: String,
    /// What to call it, such as `Codex`.
    pub title: String,
    pub version: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(test, derive(TS), ts(export, export_to = "handoff.ts"))]
pub struct HandoffFolder {
    pub id: String,
    pub repository_id: Option<String>,
    /// The name on the drive, and the whole path. Mark hidden characters when you
    /// show them.
    pub name: StoredText,
    pub path: String,
    /// The branch that is checked out now. Null for a folder without git, and when
    /// no branch is checked out.
    pub branch: Option<String>,
}

/// The folder that a build will get for itself.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(test, derive(TS), ts(export, export_to = "handoff.ts"))]
pub struct SeparateFolder {
    pub name: String,
    pub path: String,
    pub branch: String,
    /// The branch of the project that it starts from. Null when none is checked
    /// out.
    pub base_branch: Option<String>,
    /// The full id of the commit that it starts from. What is not committed in the
    /// project's folder is not in the new one.
    pub base_commit: String,
    /// The files that are copied into it, as the repository's settings say.
    pub copy_files: Vec<String>,
    /// Runs in it before the build starts. Null for none.
    pub setup_command: Option<String>,
}

/// A build that works in the same folder.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(test, derive(TS), ts(export, export_to = "handoff.ts"))]
pub struct RunningBuild {
    /// It can be one of another session or, for a folder that two projects share,
    /// of another project.
    pub run: CodingRun,
    /// Where another build can work meanwhile. Empty when it has to wait.
    pub placements: Vec<HandoffPlacement>,
}

/// A coding tool that is open in the folder.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(test, derive(TS), ts(export, export_to = "handoff.ts"))]
pub struct OpenTool {
    pub run: CodingRun,
    /// Whether `handoff.confirm` takes it as `send_to`. It does not while the tool asks
    /// the user something or has stopped with an error, which they have to see first, and
    /// when `how` is `by_hand`.
    pub can_send: bool,
    /// `now`, `waits` or `by_hand`, as for comments.
    pub how: ReviewHow,
    /// Why it would wait longer than until the end of a turn.
    #[cfg_attr(test, ts(as = "Option<ReviewReason>"))]
    pub reason: Option<String>,
    /// Why `how` is `by_hand`. Null when it is something else.
    pub by_hand: Option<ReviewByHand>,
    /// Nothing was said in it yet, so it begins with the text.
    pub begins: bool,
    /// More of them are open here, so say which one this is.
    pub is_one_of_several: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(test, derive(TS), ts(export, export_to = "handoff.ts"))]
pub struct HandoffNote {
    /// Such as `hooks_not_trusted`.
    pub code: String,
    /// What to do about it, for people.
    pub message: String,
}

// Starting --------------------------------------------------------------------

/// Parameters of `handoff.confirm`. There is nothing in it that could say something
/// else than the preview.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
#[cfg_attr(
    test,
    derive(TS),
    ts(export, export_to = "handoff.ts", optional_fields)
)]
pub struct StartHandoff {
    pub preview_id: String,
    /// The id of the run in `open`, to send the text to that one and start none. With any
    /// other, nothing is sent. Left out, another run is started.
    #[serde(default)]
    pub send_to: Option<String>,
    /// The size of the terminal.
    pub cols: u16,
    pub rows: u16,
}

/// The answer of `handoff.confirm`. The preview was used, whatever it is.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "outcome", rename_all = "snake_case")]
#[cfg_attr(test, derive(TS), ts(export, export_to = "handoff.ts"))]
pub enum HandoffConfirmed {
    /// The program of the coding tool was started, with exactly the text of the
    /// preview.
    Started(Box<StartedBuild>),
    /// Nothing was started, because it is not what the user was shown any more.
    /// Show them another preview.
    Changed(ChangedHandoff),
    /// Nothing was started, because another build works in this folder.
    BuildInProgress(Box<RunningBuild>),
    /// The build gets a folder of its own, and starts by itself once that is
    /// ready. Ask `handoff.separate` how it goes.
    Preparing(SeparateBuild),
    /// The run in `open` gets exactly the text of the preview. It has it, or it waits
    /// until that run has finished: see the `state` of the send.
    Sent(Box<SentHandoff>),
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(test, derive(TS), ts(export, export_to = "handoff.ts"))]
pub struct SentHandoff {
    /// Take one that waits back with `review.cancel`, and send it all the same with
    /// `review.send_now`, like comments that wait.
    pub send: ReviewSend,
    pub run: CodingRun,
    /// As for a build that was started.
    pub decisions_since: HandoffDecisions,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(test, derive(TS), ts(export, export_to = "handoff.ts"))]
pub struct StartedBuild {
    pub run: CodingRun,
    /// Decisions that came into the plan after the preview. The build was not told
    /// of them, so name them.
    pub decisions_since: HandoffDecisions,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(test, derive(TS), ts(export, export_to = "handoff.ts"))]
pub struct ChangedHandoff {
    /// `tasks_changed` when it is the tasks and nothing else, and else
    /// `preview_stale`.
    pub code: String,
    /// What is known to be different now. Empty when nobody can say what it is.
    pub what: Vec<HandoffPart>,
}

/// A part of what the user was shown.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
#[cfg_attr(test, derive(TS), ts(export, export_to = "handoff.ts"))]
pub enum HandoffPart {
    /// The plan document that is the brief has a newer version, was archived, moved
    /// into another plan or deleted. Or it was marked as read or handed off since, so
    /// that something else is new in it.
    Document,
    /// A task was added, changed, moved or dropped, or is not open any more.
    Tasks,
    /// A decision that was shown was answered, changed, opened again, moved,
    /// dropped or deleted.
    Decisions,
    /// Something of the conversation was deleted for good, and the brief is the user's own
    /// text, which can repeat it.
    Deleted,
    /// The thread was parked, merged or let go.
    Thread,
    /// It is another coding tool, another version, or another program.
    Tool,
    Folder,
    /// Another branch is checked out.
    Branch,
    /// With `separate`: the branch that it starts from has other commits, or the
    /// name of the new folder or branch is taken.
    Base,
    /// With `separate`: the files to copy or the setup command.
    Setup,
    /// The run that was open has ended, asks the user something, or is in another
    /// conversation.
    Open,
}

// What was sent to a tool that was open -----------------------------------------

/// The answer of `handoff.sends`, which takes the id of a session: the plans of it that
/// went to a run that was open already, wait for one or came back, the last one first.
/// Not those that the user took back.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(test, derive(TS), ts(export, export_to = "handoff.ts"))]
pub struct HandoffSends {
    pub items: Vec<HandoffSend>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(test, derive(TS), ts(export, export_to = "handoff.ts"))]
pub struct HandoffSend {
    pub send: ReviewSend,
    /// It can be one of another session.
    pub run: CodingRun,
    /// What waits, to the letter. Null once it has gone, when `tasks.of_run` has it, and
    /// when it came back.
    pub text: Option<String>,
    /// It waits, and the plan is not what it was when the user sent it. What they saw
    /// goes all the same, so say so.
    pub plan_changed: bool,
}

// A folder for one build ------------------------------------------------------

/// How it stands with a build that gets a folder of its own. Also the answer of
/// `handoff.separate`, which takes the id of the folder.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(test, derive(TS), ts(export, export_to = "handoff.ts"))]
pub struct SeparateBuild {
    /// For `worktree.report`, `worktree.remove` and `worktree.setup_log`, and for
    /// every method that takes a `workspace_id`.
    pub folder_id: String,
    pub build: SeparateBuildState,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "state", rename_all = "snake_case")]
#[cfg_attr(test, derive(TS), ts(export, export_to = "handoff.ts"))]
pub enum SeparateBuildState {
    /// The folder is being made, files are copied, or the setup command runs.
    Preparing,
    Started {
        run_id: String,
    },
    /// The build was not started. Its folder is there, and `worktree.setup_log`
    /// says what went wrong.
    SetupFailed {
        /// Null when nobody knows any more.
        failure: Option<SetupFailure>,
    },
    NotStarted(SeparateNotStarted),
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(test, derive(TS), ts(export, export_to = "handoff.ts"))]
pub struct SeparateNotStarted {
    pub code: String,
    /// For people.
    pub message: String,
    /// What is not as the user was shown it, if that is why.
    pub what: Vec<HandoffPart>,
    /// The folder is still there, because something in it was changed or it could
    /// not be moved to the Trash.
    pub folder_kept: bool,
    /// The branch is still there, because it has other commits than it began with.
    pub branch_kept: bool,
}

// A draft ---------------------------------------------------------------------

/// Parameters of `handoff.draft_price`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
#[cfg_attr(
    test,
    derive(TS),
    ts(export, export_to = "handoff.ts", optional_fields)
)]
pub struct PriceHandoffDraft {
    pub session_id: String,
    /// Left out, the brief is made from the main line of the session.
    #[serde(default)]
    pub thread_id: Option<String>,
    /// Who should write it: the agent that the handoff begins with. When it cannot,
    /// or when this is left out, it is the lead of the session.
    #[serde(default)]
    pub agent_id: Option<String>,
}

/// The answer of `handoff.draft_price`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(test, derive(TS), ts(export, export_to = "handoff.ts"))]
pub struct HandoffDraftPrice {
    /// Null when there is nothing to offer: nobody has said anything here yet, or
    /// no agent of the session can write.
    pub offer: Option<HandoffDraftOffer>,
    /// The draft that is being written from this conversation at the moment,
    /// whoever has asked for it.
    pub running: Option<HandoffDraftRunning>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(test, derive(TS), ts(export, export_to = "handoff.ts"))]
pub struct HandoffDraftOffer {
    /// Who would write it.
    pub agent_id: String,
    /// With what that agent answers now. All of the conversation goes there.
    pub provider: String,
    pub model: String,
    /// The most it can cost. Null when the price is not known or a plan pays.
    pub micro_usd: Option<u64>,
    /// A plan of the user's pays: it is one request and has no amount.
    pub on_plan: bool,
    /// Usage credits, which cost money, would pay and not the plan: with `asks` once
    /// the user has said yes in this session, and until then nothing is sent. With
    /// `allowed` they have. As in `claude_plan.used_up`, and `no` for everybody else.
    pub credits: UsageCredits,
    /// So many messages it would be made from: what people and agents have said and
    /// what came back from threads. What was deleted does not count.
    pub messages: u32,
    /// So many more are there that it would not be made from, because they are not
    /// what somebody said but what somebody looked up.
    pub left_out: u32,
}

/// Parameters of `handoff.draft`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
#[cfg_attr(test, derive(TS), ts(export, export_to = "handoff.ts"))]
pub struct DraftHandoff {
    pub session_id: String,
    #[serde(default)]
    #[cfg_attr(test, ts(optional))]
    pub thread_id: Option<String>,
    /// Who writes it: the agent of the offer that the user has seen. No other one
    /// takes its place.
    pub agent_id: String,
    /// The provider and the model of that offer. If the agent has another one by now,
    /// nothing is sent, also when that is cheaper.
    pub shown_provider: String,
    pub shown_model: String,
    /// The amount of that offer. If it could cost more by now, or is paid for in
    /// another way, nothing is sent.
    pub shown_micro_usd: Option<u64>,
    /// What `on_plan` of the offer was. Left out, it is false.
    #[serde(default)]
    #[cfg_attr(test, ts(optional))]
    pub shown_on_plan: Option<bool>,
    /// What `credits` of the offer was. Left out, it is `no`: whoever was not told of
    /// usage credits has not said yes to them.
    #[serde(default)]
    #[cfg_attr(test, ts(optional))]
    pub shown_credits: Option<UsageCredits>,
}

/// The answer of `handoff.draft`, once it is over. Half a brief is never given
/// out: what is missing could be what must not be done.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "outcome", rename_all = "snake_case")]
#[cfg_attr(test, derive(TS), ts(export, export_to = "handoff.ts"))]
pub enum HandoffDrafted {
    Draft(HandoffDraft),
    Unfinished(UnfinishedHandoffDraft),
}

/// A brief that an agent proposes. It is stored nowhere and starts nothing. The user
/// can change it and pass it to `handoff.preview` as text.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(test, derive(TS), ts(export, export_to = "handoff.ts"))]
pub struct HandoffDraft {
    pub agent_id: String,
    /// Never empty. An agent has written it from what others said, so show it as
    /// text.
    pub text: String,
    /// What the agent wrote at the end and is not in the text. Say so: the user can't
    /// see it. Null when all of it is there.
    pub taken_off: Option<DraftTakenOff>,
    /// As in [`HandoffDraftOffer`].
    pub messages: u32,
    pub left_out: u32,
    /// The ids of all messages that it was made from, also of those in threads that came
    /// back, so these can be more than `messages`. The text can repeat each of them. Keep
    /// the ids with it, and it goes in the same step when one of them is deleted for good:
    /// see `unsent.keep`.
    pub made_from: Vec<String>,
    /// What was read for something in the conversation, by any agent, so that the text
    /// can repeat it. What was read itself is not there to write from.
    pub marks: PlanDocumentMarks,
    /// As with a reply.
    pub cost: Option<Cost>,
}

/// What an agent put at the end of a brief that has no place in one, because the
/// tasks and the decisions of the plan come below it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
#[cfg_attr(test, derive(TS), ts(export, export_to = "handoff.ts"))]
pub enum DraftTakenOff {
    /// A list of tasks.
    Tasks,
    /// A question for the user, with answers.
    Question,
}

/// There is no brief. What the user had stays as it was.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(test, derive(TS), ts(export, export_to = "handoff.ts"))]
pub struct UnfinishedHandoffDraft {
    pub agent_id: String,
    pub why: WhyUnfinished,
    /// Only with `failed`, and null there too when nobody can say.
    pub problem: Option<ProviderProblem>,
    /// What it counts as all the same. After most stops the provider has not said
    /// how much it was. Then it is `estimated`, the most it can have cost, so call
    /// it "up to". Null when it was free: nothing was sent, or the provider refused.
    pub cost: Option<Cost>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
#[cfg_attr(test, derive(TS), ts(export, export_to = "handoff.ts"))]
pub enum WhyUnfinished {
    /// The user has stopped it.
    Stopped,
    /// The agent wrote more than an answer can have.
    TooLong,
    /// The model did not want to.
    Declined,
    /// The model said nothing.
    Empty,
    /// The agent suggested tasks and wrote no brief above them.
    OnlyTasks,
    /// The agent asked the user something instead.
    OnlyQuestion,
    /// The provider did not get to the end.
    Failed,
}

/// Parameters of `handoff.draft_stop`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
#[cfg_attr(test, derive(TS), ts(export, export_to = "handoff.ts"))]
pub struct StopHandoffDraft {
    /// The `id` of the one that is meant. Nothing happens when that is over, also when
    /// another one is being written from the same conversation by now.
    pub draft_id: String,
}

/// A draft that is being written. There is one at a time of a conversation.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(test, derive(TS), ts(export, export_to = "handoff.ts"))]
pub struct HandoffDraftRunning {
    /// Every draft has another one.
    pub id: String,
    pub agent_id: String,
    /// The provider of that agent.
    pub provider: String,
    /// The most it can cost, as the user was shown it.
    pub shown_micro_usd: Option<u64>,
    pub on_plan: bool,
    /// Usage credits pay, and not the plan.
    pub on_credits: bool,
}

/// The payload of the live message `handoff.drafting`. It is sent when a draft
/// begins and when it is over, and never again.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(test, derive(TS), ts(export, export_to = "handoff.ts"))]
pub struct HandoffDrafting {
    pub session_id: String,
    /// Null for the main line.
    pub thread_id: Option<String>,
    /// Null when it is over.
    pub running: Option<HandoffDraftRunning>,
}

#[cfg(test)]
mod tests {
    use serde_json::{Value, json};

    use super::*;

    /// Another kind beside it must not change these bytes.
    #[test]
    fn brief_source_is_an_enum() {
        let source = |value: Value| serde_json::from_value::<BriefSource>(value);
        let golden = include_str!("../golden/brief_source.txt");
        let text = BriefSource::Text(BriefText {
            text: "Add a button that exports the list.".to_owned(),
        });
        let bytes = serde_json::to_string(&text).expect("writes");
        assert_eq!(format!("{bytes}\n"), golden);
        let read = source(serde_json::from_str(golden).expect("reads"));
        assert_eq!(read.expect("is one"), text);
        for (value, version) in [
            (json!({"kind": "document", "id": "x"}), None),
            (
                json!({"kind": "document", "id": "x", "version": 3}),
                Some(3),
            ),
        ] {
            let id = "x".to_owned();
            let document = BriefSource::Document(BriefDocument { id, version });
            assert_eq!(source(value).expect("is one"), document);
        }
        // One that is not known is no mistake in the form, so that it gets a code.
        for later in [
            json!({"kind": "ticket", "id": "x"}),
            json!({"kind": "", "text": "Do it."}),
        ] {
            assert_eq!(source(later).expect("is one"), BriefSource::Unknown);
        }
        for bad in [
            json!("Do it."),
            json!({"text": "Do it."}),
            json!({"kind": "text"}),
            json!({"kind": "text", "text": "Do it.", "version": 3}),
            json!({"kind": "document"}),
            json!({"kind": "document", "id": "x", "version": "3"}),
            // What it says comes from the engine, and never from whoever asks.
            json!({"kind": "document", "id": "x", "text": "Do it."}),
            json!({"kind": "document", "id": "x", "title": "Do it"}),
        ] {
            assert!(source(bad.clone()).is_err(), "{bad}");
        }
    }

    #[test]
    fn nobody_leaves_tasks_out_by_saying_nothing() {
        let preview = |value| serde_json::from_value::<PreviewHandoff>(value);
        let least = json!({"session_id": "x", "tasks": {"kind": "none"}});
        let least = preview(least).expect("reads");
        assert_eq!(
            (&least.tasks, least.placement, &least.brief_source),
            (&HandoffTasks::None, HandoffPlacement::Project, &None)
        );
        for bad in [
            json!({"session_id": "x"}),
            json!({"session_id": "x", "tasks": null}),
            json!({"session_id": "x", "tasks": {"kind": "confirmed"}}),
            json!({"session_id": "x", "tasks": {"kind": "without_open"}}),
            json!({"session_id": "x", "tasks": {"kind": "all"}}),
            json!({"session_id": "x", "tasks": {"kind": "none"}, "placement": "elsewhere"}),
            json!({"session_id": "x", "tasks": {"kind": "none"}, "text": "Do it."}),
        ] {
            assert!(preview(bad.clone()).is_err(), "{bad}");
        }
    }

    /// Whoever starts says which preview, and nothing about what it says.
    #[test]
    fn a_start_has_nothing_of_its_own() {
        let start = |value| serde_json::from_value::<StartHandoff>(value);
        let good = json!({"preview_id": "x", "cols": 80, "rows": 24});
        assert!(start(good.clone()).is_ok());
        for more in ["text", "brief_source", "tool", "tasks", "placement"] {
            let mut bad = good.clone();
            bad[more] = "x".into();
            assert!(start(bad).is_err(), "{more}");
        }
    }

    #[test]
    fn what_became_of_a_build_with_its_own_folder() {
        let failed = SeparateBuild {
            folder_id: "x".to_owned(),
            build: SeparateBuildState::SetupFailed { failure: None },
        };
        assert_eq!(
            serde_json::to_value(failed).expect("writes"),
            json!({"folder_id": "x", "build": {"state": "setup_failed", "failure": null}})
        );
    }
}
