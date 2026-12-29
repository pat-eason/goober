//! Confirming the tasks of a build, and what a run was started with.

use serde::{Deserialize, Serialize};
#[cfg(test)]
use ts_rs::TS;

use crate::tasks::{OutsideScope, Task, TaskState};
use crate::workspace::StoredText;

/// Parameters of `tasks.review`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
#[cfg_attr(test, derive(TS), ts(export, export_to = "tasks_confirm.ts"))]
pub struct ReviewTasks {
    pub project_id: String,
    /// The session whose plan is to be built. What is confirmed is good for this
    /// one only.
    pub session_id: String,
    /// The id of the coding tool that is to be started, as coding runs have it.
    /// What is confirmed is good for this one only.
    pub tool: String,
}

/// What the user has to see before a build: the open tasks in the plan of one
/// session as they are now.
///
/// It never changes under its id. After `tasks.leave_out` there is another one,
/// and this one is over.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(test, derive(TS), ts(export, export_to = "tasks_confirm.ts"))]
pub struct TaskReview {
    pub review_id: String,
    pub project_id: String,
    /// Whose plan it is.
    pub session_id: String,
    /// Which coding tool it is for. Show its name.
    pub tool: String,
    /// What is in the build, in the order in which it is sent.
    pub tasks: Vec<ReviewedTask>,
    /// "Not this time". They stay open.
    pub left_out: Vec<Task>,
    /// Their threads were let go. They are not in the build either.
    pub set_aside: Vec<Task>,
    /// Suggestions in this plan that nobody has accepted yet. They are not in it.
    pub waiting: u32,
    /// Open tasks of the project that are not in this plan. This build does not
    /// get them.
    pub outside_scope: OutsideScope,
    /// The part of the text with the tasks, to the letter as the coding tool gets
    /// it. Null when there is a `problem`.
    pub text: Option<String>,
    /// Why this cannot be confirmed: `no_tasks`, `too_many_tasks`,
    /// `task_text_deleted` or `handoff_too_large`.
    pub problem: Option<String>,
    /// What is different from what was shown before. Empty when nothing was.
    pub changes: Vec<TaskChange>,
    /// Milliseconds from now until it can no longer be confirmed.
    pub expires_in_ms: u64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(test, derive(TS), ts(export, export_to = "tasks_confirm.ts"))]
pub struct ReviewedTask {
    pub task: Task,
    /// The line that stands above it in the text.
    pub label: String,
    /// The tasks that it comes after and that are not in this build. The coding
    /// tool is not told of them, so the user has to be. One that is done is not
    /// here.
    pub after_not_in_build: Vec<NotInBuild>,
    /// Compared with the last time that the user confirmed something in this plan.
    pub since_last: SinceLast,
    /// The user has seen exactly this text in a review with which nothing was
    /// started: it was over, something else has changed, it was for another tool,
    /// or the build did not start. It need not be shown as new.
    pub seen: bool,
}

/// A task that another one comes after and that is not in the same build.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(test, derive(TS), ts(export, export_to = "tasks_confirm.ts"))]
pub struct NotInBuild {
    pub task_id: String,
    pub number: u32,
    pub why: WhyNotInBuild,
    /// `asked` is asked for and not known to be done.
    pub state: TaskState,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
#[cfg_attr(test, derive(TS), ts(export, export_to = "tasks_confirm.ts"))]
pub enum WhyNotInBuild {
    /// "Not this time".
    LeftOut,
    /// Its thread was let go.
    SetAside,
    /// It is in the plan of another session.
    OtherPlan,
    /// It is in no plan.
    NoPlan,
    /// It is in this plan, and a coding tool was asked for it before.
    Asked,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
#[cfg_attr(test, derive(TS), ts(export, export_to = "tasks_confirm.ts"))]
pub enum SinceLast {
    /// It was not there, or nothing was ever confirmed.
    New,
    /// It has another text.
    Changed,
    Same,
}

/// What is different about one task.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(test, derive(TS), ts(export, export_to = "tasks_confirm.ts"))]
pub struct TaskChange {
    pub task_id: String,
    pub number: u32,
    pub what: TaskChangeKind,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
#[cfg_attr(test, derive(TS), ts(export, export_to = "tasks_confirm.ts"))]
pub enum TaskChangeKind {
    /// It is in the build now and was not.
    Added,
    /// The other way round: it was dropped, marked as done, left out or deleted.
    Removed,
    /// It is in another plan now, or in none, so it is not in the build either.
    MovedOut,
    Text,
    /// It stands after other tasks than before.
    Order,
    /// It comes after other tasks than before.
    Dependencies,
}

/// Parameters of `tasks.leave_out`. Answers with another review.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
#[cfg_attr(test, derive(TS), ts(export, export_to = "tasks_confirm.ts"))]
pub struct LeaveOutTask {
    pub review_id: String,
    pub task_id: String,
    /// False puts it back into the build.
    pub leave_out: bool,
}

/// Parameters of `tasks.confirm`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
#[cfg_attr(test, derive(TS), ts(export, export_to = "tasks_confirm.ts"))]
pub struct ConfirmTasks {
    pub review_id: String,
    /// The id of every task in the review that was on screen to its last line.
    /// It has to be each of them, and there is no short way to say so.
    pub items_seen: Vec<String>,
}

/// The answer of `tasks.confirm`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "outcome", rename_all = "snake_case")]
#[cfg_attr(test, derive(TS), ts(export, export_to = "tasks_confirm.ts"))]
pub enum TasksConfirmed {
    Confirmed(TaskConfirmation),
    /// Something is not what was shown, so nothing was confirmed. Its `changes`
    /// say what, and tasks that are the same are `seen`.
    TasksChanged(Box<TaskReview>),
}

/// Good for one build of the plan of this session, and for no other.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(test, derive(TS), ts(export, export_to = "tasks_confirm.ts"))]
pub struct TaskConfirmation {
    pub confirmation_id: String,
    pub project_id: String,
    pub session_id: String,
    pub tool: String,
    pub tasks: u32,
    pub left_out: u32,
    pub expires_in_ms: u64,
}

/// What a coding run was started with, for `tasks.of_run`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(test, derive(TS), ts(export, export_to = "tasks_confirm.ts"))]
pub struct RunTasks {
    pub run_id: String,
    /// Null for a run that was not started by a handoff.
    pub kickoff: Option<RunKickoff>,
    /// The plans that it got after its start, the last one first. Not those that wait,
    /// which are in `handoff.sends`.
    pub sent: Vec<SentKickoff>,
}

/// A plan that a run got when it was open already.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(test, derive(TS), ts(export, export_to = "tasks_confirm.ts"))]
pub struct SentKickoff {
    pub send_id: String,
    /// The session whose plan it was. The run can be of another one.
    pub session_id: String,
    /// Milliseconds since 1970, UTC.
    pub sent_at: i64,
    pub kickoff: RunKickoff,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(test, derive(TS), ts(export, export_to = "tasks_confirm.ts"))]
pub struct RunKickoff {
    pub start: KickoffStart,
    /// The user wanted it without a task list.
    pub skipped: bool,
    /// How many open tasks of the plan the user left out of it. They stayed open.
    pub left_out: u32,
    /// All that it was given, to the letter, with a placeholder for what was deleted
    /// since. Null when it cannot be told to the letter: a later Goober has written
    /// it, or an earlier one that did not write down in which order the `decisions`
    /// stood.
    pub text: Option<String>,
    /// The plan document that was the brief. Null for a run with another brief or
    /// with none.
    pub document: Option<RunDocument>,
    /// How many decisions it was given beside the tasks.
    pub decisions: u32,
    /// Some of it was deleted.
    pub purged: bool,
    pub tasks: Vec<AskedTask>,
}

/// The version of a plan document that a run was given. The document can have a newer
/// one by now.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(test, derive(TS), ts(export, export_to = "tasks_confirm.ts"))]
pub struct RunDocument {
    pub id: String,
    pub version: u32,
    /// What it was called then.
    pub title: StoredText,
}

/// Whether the coding tool has begun.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
#[cfg_attr(test, derive(TS), ts(export, export_to = "tasks_confirm.ts"))]
pub enum KickoffStart {
    Starting,
    /// The tasks were asked for.
    Started,
    /// The engine ended at that very moment. It may have begun or not, so the
    /// tasks are still open.
    Unknown,
}

/// What a run was asked to do, in the version that it was given. The task itself
/// can say something else by now.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(test, derive(TS), ts(export, export_to = "tasks_confirm.ts"))]
pub struct AskedTask {
    pub task_id: String,
    pub number: u32,
    pub revision: u32,
    pub title: StoredText,
    pub details: Option<StoredText>,
    pub done_when: Option<StoredText>,
    /// What the task is now.
    pub state: TaskState,
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn nobody_confirms_without_saying_what_they_saw() {
        let confirm = |value| serde_json::from_value::<ConfirmTasks>(value);
        assert!(confirm(json!({"review_id": "x", "items_seen": []})).is_ok());
        for bad in [
            json!({"review_id": "x"}),
            json!({"review_id": "x", "items_seen": "all"}),
            json!({"review_id": "x", "items_seen": [], "all": true}),
        ] {
            assert!(confirm(bad.clone()).is_err(), "{bad}");
        }
    }
}
