//! The tasks that a project keeps while people and agents plan, and in whose
//! plan each of them is.

use serde::{Deserialize, Serialize};
#[cfg(test)]
use ts_rs::TS;

use crate::chat::ProviderProblem;
use crate::threads::{Thread, ThreadStatus};
use crate::workspace::StoredText;

/// What becomes of a task.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
#[cfg_attr(test, derive(TS), ts(export, export_to = "tasks.ts"))]
pub enum TaskState {
    /// A suggestion that waits for the user. It is no task yet.
    Suggested,
    /// On the list.
    Open,
    /// Given to a coding tool. Nobody knows what came of it.
    Asked,
    /// The user said so. Nothing else can.
    Done,
    /// Taken off the list. A suggestion that was skipped is this too.
    Dropped,
}

impl TaskState {
    /// As it is stored.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Suggested => "suggested",
            Self::Open => "open",
            Self::Asked => "asked",
            Self::Done => "done",
            Self::Dropped => "dropped",
        }
    }

    pub fn from_name(name: &str) -> Option<Self> {
        let all = [
            Self::Suggested,
            Self::Open,
            Self::Asked,
            Self::Done,
            Self::Dropped,
        ];
        all.into_iter().find(|it| it.as_str() == name)
    }
}

/// Which tasks of a project. Every session has a plan of its own, and a task is
/// in one of them or in none.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
#[cfg_attr(test, derive(TS), ts(export, export_to = "tasks.ts"))]
pub enum PlanScope {
    /// Those in the plan of the session with this id.
    Session(String),
    /// Those in no session's plan.
    None,
    /// All of them. Each says in which plan it is.
    All,
}

/// Open tasks of the project that are not in what was asked for. Without those
/// that are set aside.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(test, derive(TS), ts(export, export_to = "tasks.ts"))]
pub struct OutsideScope {
    /// In the plans of other sessions.
    pub other_sessions: u32,
    /// In no plan. No build can get them until the user has moved them into one.
    pub no_session: u32,
}

/// A task, or a suggestion of one, as it is now.
///
/// In every text here a character that nobody sees is written out, as
/// `<U+202E>`. So what is shown is all there is, and an edit of it stores what
/// the user saw. Show it as plain text: anybody can have written it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(test, derive(TS), ts(export, export_to = "tasks.ts"))]
pub struct Task {
    pub id: String,
    pub project_id: String,
    /// What people call it, as `#3`. It stays the same wherever the task stands
    /// in the list, and no other task of the project ever has it.
    pub number: u32,
    pub state: TaskState,
    /// Goes up with every change of the text. Pass it along with a command, so
    /// that nothing is done to a text that the user has not seen.
    pub revision: u32,
    /// One line.
    pub title: StoredText,
    pub details: Option<StoredText>,
    /// How to tell that it is done. Say so when it is null.
    pub done_when: Option<StoredText>,
    /// Something in the text was written out because nobody would see it.
    pub has_hidden: bool,
    /// Who wrote the text as it is now.
    pub source: TaskSource,
    /// The session whose plan it is in. The user can move it. Null when it is in
    /// none.
    pub plan_session_id: Option<String>,
    /// Where it came up, which stays the same when the text is changed or the
    /// task is moved. Null when the user added it outside of a conversation.
    pub session_id: Option<String>,
    pub thread_id: Option<String>,
    /// What that thread is now. A task can come from one that is not over.
    pub thread_status: Option<ThreadStatus>,
    /// The thread was let go, so the task is left out of a build until the user
    /// wants it back. See `tasks.restore`.
    pub set_aside: bool,
    /// Null for what the user added. It stays there when the suggestion was
    /// accepted or skipped.
    pub suggestion: Option<Suggestion>,
    /// The ids of the tasks that this one comes after, in whatever plan they are.
    pub after: Vec<String>,
    /// Those of `after` that are not in the same plan. Say "in another plan".
    pub after_elsewhere: Vec<TaskElsewhere>,
    /// The numbers of other tasks and suggestions whose title is the same, but
    /// for capitals and spaces.
    pub same_title: Vec<u32>,
    /// The same for titles that only look alike, such as with a letter of
    /// another script. One of the two can be there to mislead.
    pub similar_title: Vec<u32>,
    /// Milliseconds since 1970, UTC.
    pub created_at: i64,
    /// When the user marked it as done.
    pub done_at: Option<i64>,
    /// An agent wrote it after it or another one had read files in the same
    /// burst, so it can hold what somebody has put into a file. No change of the
    /// text takes that away. Left out when it is false.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    #[cfg_attr(test, ts(as = "Option<bool>", optional))]
    pub after_reading: bool,
}

/// A task in another plan than the one that is shown. Without what it says.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(test, derive(TS), ts(export, export_to = "tasks.ts"))]
pub struct TaskElsewhere {
    pub task_id: String,
    pub number: u32,
    pub state: TaskState,
    /// Null when it is in no plan.
    pub plan_session_id: Option<String>,
}

/// Who wrote a text of a task.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(test, derive(TS), ts(export, export_to = "tasks.ts"))]
pub struct TaskSource {
    pub kind: TaskWriter,
    /// Null for the user.
    pub agent_id: Option<String>,
    pub session_id: Option<String>,
    pub thread_id: Option<String>,
    pub message_id: Option<String>,
    /// The message was deleted for good. What was made from it is still here.
    pub message_purged: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
#[cfg_attr(test, derive(TS), ts(export, export_to = "tasks.ts"))]
pub enum TaskWriter {
    User,
    /// An agent, in a message.
    Message,
    /// An agent that compared the list with a conversation.
    Draft,
}

impl TaskWriter {
    /// As it is stored.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::User => "user",
            Self::Message => "message",
            Self::Draft => "draft",
        }
    }

    pub fn from_name(name: &str) -> Option<Self> {
        let all = [Self::User, Self::Message, Self::Draft];
        all.into_iter().find(|it| it.as_str() == name)
    }
}

/// What a suggestion is for.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(test, derive(TS), ts(export, export_to = "tasks.ts"))]
pub struct Suggestion {
    pub kind: SuggestionKind,
    /// The task to replace or to drop. Null for a new one.
    pub target: Option<SuggestionTarget>,
    /// The agent wanted to change the task with this number and could not,
    /// because it was not open or in another plan. So this is a new one.
    pub named_number: Option<u32>,
    /// The task with that number is in another plan. Say that, and not that it
    /// cannot be changed.
    pub named_elsewhere: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
#[cfg_attr(test, derive(TS), ts(export, export_to = "tasks.ts"))]
pub enum SuggestionKind {
    Add,
    /// The target gets the text of this one.
    Replace,
    /// The target goes off the list. `title` says why.
    Drop,
}

impl SuggestionKind {
    /// As it is stored.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Add => "add",
            Self::Replace => "replace",
            Self::Drop => "drop",
        }
    }

    pub fn from_name(name: &str) -> Option<Self> {
        let all = [Self::Add, Self::Replace, Self::Drop];
        all.into_iter().find(|it| it.as_str() == name)
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(test, derive(TS), ts(export, export_to = "tasks.ts"))]
pub struct SuggestionTarget {
    pub task_id: String,
    pub number: u32,
    /// The version that the agent was shown. When the task has another one by
    /// now, say so.
    pub revision: u32,
    /// The user has moved the task to another plan since. Then the suggestion
    /// can only be skipped.
    pub elsewhere: bool,
}

/// Parameters of `tasks.list`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
#[cfg_attr(test, derive(TS), ts(export, export_to = "tasks.ts"))]
pub struct ListTasks {
    pub project_id: String,
    pub scope: PlanScope,
}

/// The answer of `tasks.list`: everything in the scope that is not over.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(test, derive(TS), ts(export, export_to = "tasks.ts"))]
pub struct TaskList {
    /// `open` and `asked`, in the order of the list.
    pub tasks: Vec<Task>,
    /// `suggested`, oldest first.
    pub suggestions: Vec<Task>,
    /// How many there are for `tasks.past` with the same scope.
    pub done: u32,
    pub dropped: u32,
    /// What the project has beside this.
    pub outside_scope: OutsideScope,
}

/// Parameters of `tasks.past`, the latest first.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
#[cfg_attr(test, derive(TS), ts(export, export_to = "tasks.ts"))]
pub struct ListPastTasks {
    pub project_id: String,
    pub scope: PlanScope,
    pub state: PastState,
    /// The `next` of the page before this one.
    #[serde(default)]
    #[cfg_attr(test, ts(optional))]
    pub after: Option<u64>,
    /// At most and by default `LIMITS.page`.
    #[serde(default)]
    #[cfg_attr(test, ts(optional))]
    pub limit: Option<u32>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
#[cfg_attr(test, derive(TS), ts(export, export_to = "tasks.ts"))]
pub enum PastState {
    Done,
    Dropped,
}

/// What a task said at some time. Never changed.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(test, derive(TS), ts(export, export_to = "tasks.ts"))]
pub struct TaskVersion {
    pub revision: u32,
    pub title: StoredText,
    pub details: Option<StoredText>,
    pub done_when: Option<StoredText>,
    pub has_hidden: bool,
    pub source: TaskSource,
    pub created_at: i64,
}

/// Parameters of `tasks.versions`, the latest first.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
#[cfg_attr(test, derive(TS), ts(export, export_to = "tasks.ts"))]
pub struct ListTaskVersions {
    pub task_id: String,
    #[serde(default)]
    #[cfg_attr(test, ts(optional))]
    pub after: Option<u64>,
    #[serde(default)]
    #[cfg_attr(test, ts(optional))]
    pub limit: Option<u32>,
}

/// Parameters of `tasks.blocks`, in the order in which the messages were
/// written.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
#[cfg_attr(test, derive(TS), ts(export, export_to = "tasks.ts"))]
pub struct ListTaskBlocks {
    /// With all its threads.
    pub session_id: String,
    #[serde(default)]
    #[cfg_attr(test, ts(optional))]
    pub after: Option<u64>,
    #[serde(default)]
    #[cfg_attr(test, ts(optional))]
    pub limit: Option<u32>,
}

/// What came of the list of tasks at the end of a message.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(test, derive(TS), ts(export, export_to = "tasks.ts"))]
pub struct TaskBlock {
    pub message_id: String,
    pub thread_id: Option<String>,
    /// The suggestions that were made of it, whatever became of them.
    pub tasks: Vec<SuggestedTask>,
    pub counts: SuggestionCounts,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(test, derive(TS), ts(export, export_to = "tasks.ts"))]
pub struct SuggestedTask {
    pub id: String,
    pub number: u32,
    pub state: TaskState,
}

/// What became of the lines that an agent wrote.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(test, derive(TS), ts(export, export_to = "tasks.ts"))]
pub struct SuggestionCounts {
    pub suggested: u32,
    /// The project has or had the same already.
    pub repeated: u32,
    /// Not in the form that is read.
    pub skipped: u32,
    /// More than can wait at once.
    pub over: u32,
}

/// Parameters of `tasks.add`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
#[cfg_attr(test, derive(TS), ts(export, export_to = "tasks.ts"))]
pub struct AddTask {
    pub project_id: String,
    /// The session whose plan it goes into. Null for none.
    #[serde(default)]
    #[cfg_attr(test, ts(optional))]
    pub session_id: Option<String>,
    /// One line of at most `TASK_LIMITS.title` characters.
    pub title: String,
    /// Empty for none. At most `TASK_LIMITS.details`.
    #[serde(default)]
    #[cfg_attr(test, ts(as = "Option<String>", optional))]
    pub details: String,
    /// Empty for none. At most `TASK_LIMITS.doneWhen`.
    #[serde(default)]
    #[cfg_attr(test, ts(as = "Option<String>", optional))]
    pub done_when: String,
}

/// Parameters of `tasks.edit`. All of the new text. A task that was asked for
/// or marked as done is open again then, also when the text is the same.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
#[cfg_attr(test, derive(TS), ts(export, export_to = "tasks.ts"))]
pub struct EditTask {
    pub task_id: String,
    /// The one that the user has changed.
    pub revision: u32,
    pub title: String,
    pub details: String,
    pub done_when: String,
}

/// Parameters of `tasks.accept`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
#[cfg_attr(test, derive(TS), ts(export, export_to = "tasks.ts"))]
pub struct AcceptSuggestion {
    pub task_id: String,
    /// The one that the user has seen all of.
    pub revision: u32,
    /// For a suggestion with a target: the revision of that task that the user
    /// has seen beside it.
    #[serde(default)]
    #[cfg_attr(test, ts(optional))]
    pub replaces_revision: Option<u32>,
}

/// Parameters of `tasks.drop` and `tasks.mark_done`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
#[cfg_attr(test, derive(TS), ts(export, export_to = "tasks.ts"))]
pub struct TaskAt {
    pub task_id: String,
    /// The one that the user has seen.
    pub revision: u32,
}

/// Parameters of `tasks.reorder`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
#[cfg_attr(test, derive(TS), ts(export, export_to = "tasks.ts"))]
pub struct ReorderTask {
    pub task_id: String,
    /// The task that it is to stand before. Null for the end of the list.
    pub before_task_id: Option<String>,
}

/// Parameters of `tasks.move`: from one plan to another of the same project. An
/// Undo is the same call by the user, the other way round.
///
/// Neither end can be left out, so that nothing moves by an omission.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
#[cfg_attr(test, derive(TS), ts(export, export_to = "tasks.ts"))]
pub struct MoveTask {
    pub task_id: String,
    /// The one that the user has seen.
    pub revision: u32,
    /// The plan that the user has seen it in. Null for none.
    #[serde(deserialize_with = "Option::deserialize")]
    pub from_session: Option<String>,
    /// Null for none.
    #[serde(deserialize_with = "Option::deserialize")]
    pub to_session: Option<String>,
}

/// Parameters of `tasks.set_deps`. Replaces the whole list.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
#[cfg_attr(test, derive(TS), ts(export, export_to = "tasks.ts"))]
pub struct SetTaskDeps {
    pub task_id: String,
    /// Each of them has to stand before it in the list.
    pub after: Vec<String>,
}

/// Parameters of `tasks.counts`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "of", rename_all = "snake_case")]
#[cfg_attr(test, derive(TS), ts(export, export_to = "tasks.ts"))]
pub enum CountTasks {
    Message { id: String },
    Session { id: String },
    Thread { id: String },
}

/// What was made from a message, a session or a thread.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(test, derive(TS), ts(export, export_to = "tasks.ts"))]
pub struct TaskCounts {
    /// Suggestions that wait for the user. They go when the message is deleted
    /// or the thread is let go.
    pub waiting: u32,
    /// Tasks that the user accepted and did not drop. They stay.
    pub accepted: u32,
    /// Those of them that are open. When the thread is let go they are set
    /// aside.
    pub open: u32,
    /// Those of `open` that are in another plan by now than that of the session
    /// they came up in, or in none. They are set aside there too.
    pub open_elsewhere: u32,
    /// Only for a session: the tasks in its plan that are not dropped, also those
    /// that came from elsewhere or that the user added. When what was said in the
    /// session is deleted they stay, and are in no plan.
    pub in_plan: u32,
}

/// Parameters of `project.set_tasks_suggest`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
#[cfg_attr(test, derive(TS), ts(export, export_to = "tasks.ts"))]
pub struct SetTasksSuggest {
    pub id: String,
    pub tasks_suggest: bool,
}

/// The answer of `project.tasks_suggest_price`. Changing the setting changes
/// what agents are told first, so each reads its open conversations again once.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(test, derive(TS), ts(export, export_to = "tasks.ts"))]
pub struct TasksSuggestPrice {
    /// Open sessions in which an agent has said something.
    pub sessions: u32,
    /// About what that costs in all. Null when one of the models has no price.
    pub micro_usd: Option<u64>,
    /// A plan pays for some of it or for all. That has no amount and is not in
    /// `micro_usd`. It takes no more requests, only more of the plan.
    pub on_plan: bool,
}

/// Parameters of `tasks.check.preview`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
#[cfg_attr(test, derive(TS), ts(export, export_to = "tasks.ts"))]
pub struct PreviewTaskCheck {
    pub session_id: String,
    /// Null for the main line.
    pub thread_id: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(test, derive(TS), ts(export, export_to = "tasks.ts"))]
pub struct TaskCheckPreview {
    /// Who would compare the list: the agent that spoke last. Null when none
    /// can, and then there is no check.
    pub agent_id: Option<String>,
    /// The most it can cost. Null for a model without a price, or when a plan
    /// pays.
    pub micro_usd: Option<u64>,
    /// A plan of the user's pays: it is one request and has no amount.
    pub on_plan: bool,
}

/// Parameters of `tasks.check`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
#[cfg_attr(test, derive(TS), ts(export, export_to = "tasks.ts"))]
pub struct CheckTasks {
    pub session_id: String,
    pub thread_id: Option<String>,
    /// The amount the user was shown, or null if the price was not known. If it
    /// could cost more by now, nothing is sent.
    pub shown_micro_usd: Option<u64>,
    /// What `on_plan` was. Left out, it is false.
    #[serde(default)]
    #[cfg_attr(test, ts(optional))]
    pub shown_on_plan: Option<bool>,
}

/// The answer of `tasks.check`. No task was changed.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(test, derive(TS), ts(export, export_to = "tasks.ts"))]
pub struct TaskCheck {
    pub agent_id: String,
    /// The agent answered in the form that it was asked for. With `problem`
    /// null this is false when it wrote something else or did not come to an
    /// end, and then nothing of it was taken.
    pub complete: bool,
    /// All zero when the list is right.
    pub counts: SuggestionCounts,
    pub problem: Option<ProviderProblem>,
}

/// The answer of `thread.restore`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(test, derive(TS), ts(export, export_to = "tasks.ts"))]
pub struct RestoredThread {
    /// Open again.
    pub thread: Thread,
    /// Where what comes out of it goes now: a thread, or null for the main line.
    pub into: Option<Thread>,
    /// The line it branched from is over, so that is further up.
    pub rerouted: bool,
    /// The tasks from it that are no longer set aside.
    pub tasks: u32,
    /// Those of them that are in another plan by now than that of this session,
    /// or in none.
    pub tasks_elsewhere: u32,
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn the_stored_names_are_those_on_the_wire() {
        for name in ["suggested", "open", "asked", "done", "dropped"] {
            let state = TaskState::from_name(name).expect("a state");
            assert_eq!(state.as_str(), name);
            assert_eq!(json!(state), name);
        }
        for name in ["user", "message", "draft"] {
            let writer = TaskWriter::from_name(name).expect("a writer");
            assert_eq!((writer.as_str(), json!(writer)), (name, json!(name)));
        }
        for name in ["add", "replace", "drop"] {
            let kind = SuggestionKind::from_name(name).expect("a kind");
            assert_eq!((kind.as_str(), json!(kind)), (name, json!(name)));
        }
        assert_eq!(TaskState::from_name("finished"), None);
    }

    #[test]
    fn a_plan_on_the_wire() {
        let scopes = [
            (PlanScope::Session("x".to_owned()), json!({"session": "x"})),
            (PlanScope::None, json!("none")),
            (PlanScope::All, json!("all")),
        ];
        for (scope, wire) in scopes {
            assert_eq!(json!(scope), wire);
            let list = json!({"project_id": "p", "scope": wire});
            let read = serde_json::from_value::<ListTasks>(list).expect("parses");
            assert_eq!(read.scope, scope);
        }
        // Whoever does not say which has not thought about it.
        for bad in [json!({"project_id": "p"}), json!({"id": "p"})] {
            assert!(serde_json::from_value::<ListTasks>(bad).is_err());
        }
    }

    #[test]
    fn a_move_says_from_where_and_to_where() {
        let read = |value| serde_json::from_value::<MoveTask>(value);
        let whole =
            json!({"task_id": "t", "revision": 1, "from_session": null, "to_session": null});
        assert!(read(whole.clone()).is_ok());
        for part in ["task_id", "revision", "from_session", "to_session"] {
            let mut without = whole.clone();
            without.as_object_mut().expect("an object").remove(part);
            assert!(read(without).is_err(), "{part}");
        }
    }

    #[test]
    fn what_to_count_on_the_wire() {
        let of = |value| serde_json::from_value::<CountTasks>(value);
        let one = of(json!({"of": "message", "id": "x"})).expect("parses");
        assert_eq!(one, CountTasks::Message { id: "x".to_owned() });
        assert!(of(json!({"of": "project", "id": "x"})).is_err());
    }
}
