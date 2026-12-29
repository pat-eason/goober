//! The decision inbox: everything that waits for the user, in one list.
//!
//! [`InboxRow`] is what anybody may read who acts for the user. It has ids,
//! numbers, times and Goober's own words. What an agent, a task or a tool wrote
//! is in [`InboxItem`] only, which is for the app's own screen.

use serde::{Deserialize, Serialize};
#[cfg(test)]
use ts_rs::TS;

use crate::agents::{CodingQuestion, CodingStep};
use crate::chat::Question;
use crate::decisions::Decision;
use crate::project_workspace::SetupFailure;
use crate::tasks::SuggestionKind;

/// The most that the inbox gives and takes.
pub struct InboxLimits;

impl InboxLimits {
    /// Items in one answer. The rest is counted.
    pub const ITEMS: usize = 500;
    /// How far ahead something can be put off, in days.
    pub const LATER_DAYS: i64 = 7;
    /// Messages that are quoted beside a question, one of each agent.
    pub const QUOTES: u32 = 2;
    /// Characters of a message that is quoted.
    pub const QUOTE: usize = 280;
    /// Suggested tasks that are named.
    pub const TASKS: u32 = 3;
    /// Characters of a question with all its answers and the reason, as they
    /// are shown. One that is longer is answered where there is room for it.
    /// That is all that a question, five answers and a reason can have, so only
    /// hidden characters that are written out make one too long.
    pub const DECISION: usize = 1_500;
    pub const NEWS: u32 = 50;
}

/// What waits. The list is closed: a kind is added here, and the engine does not
/// compile until it has a class, words and a version.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
#[cfg_attr(test, derive(TS), ts(export, export_to = "inbox.ts"))]
pub enum InboxKind {
    /// A coding run wants a permission or an answer.
    RunAsks,
    /// Agents want to spend more than the user is asked for, or to send more
    /// requests to a plan.
    BurstAsks,
    /// Agents have come to the limit of the day, in dollars or in requests.
    BurstDayLimit,
    /// The plan that agents answer on is used up.
    PlanUsedUp,
    /// Agents miss something, such as a key.
    BurstHeld,
    SetupFailed,
    FolderMissing,
    /// The limit of the day is reached, and no agent waits for it.
    DayLimit,
    /// A question of a plan that the user has not decided.
    DecisionOpen,
    /// All that wait in the plan of one session.
    TasksSuggested,
    /// A run ended its turn with an error, and nobody has looked.
    RunFailed,
    /// The program of a run ended in the middle of its work.
    RunCutOff,
    /// A run is done, and nobody has looked.
    RunFinished,
    /// The assistant or an outside tool wants a yes. It ends by itself.
    Request,
}

impl InboxKind {
    pub const ALL: [Self; 14] = [
        Self::RunAsks,
        Self::BurstAsks,
        Self::BurstDayLimit,
        Self::PlanUsedUp,
        Self::BurstHeld,
        Self::SetupFailed,
        Self::FolderMissing,
        Self::DayLimit,
        Self::DecisionOpen,
        Self::TasksSuggested,
        Self::RunFailed,
        Self::RunCutOff,
        Self::RunFinished,
        Self::Request,
    ];

    /// As in JSON.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::RunAsks => "run_asks",
            Self::BurstAsks => "burst_asks",
            Self::BurstDayLimit => "burst_day_limit",
            Self::PlanUsedUp => "plan_used_up",
            Self::BurstHeld => "burst_held",
            Self::SetupFailed => "setup_failed",
            Self::FolderMissing => "folder_missing",
            Self::DayLimit => "day_limit",
            Self::DecisionOpen => "decision_open",
            Self::TasksSuggested => "tasks_suggested",
            Self::RunFailed => "run_failed",
            Self::RunCutOff => "run_cut_off",
            Self::RunFinished => "run_finished",
            Self::Request => "request",
        }
    }
}

/// One item, without a word that somebody else wrote.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(test, derive(TS), ts(export, export_to = "inbox.ts"))]
pub struct InboxRow {
    /// Stays the same as long as the item is there.
    pub id: String,
    /// Another one as soon as anything has changed that the user decides on. It
    /// says nothing else, and is only good for being sent back.
    pub version: String,
    pub kind: InboxKind,
    /// 1 has stopped work that was going on, 2 stops planning, 3 is the rest.
    pub class: u8,
    /// In Goober's words, the same for all of its kind.
    pub title: String,
    /// What waits because of it, in Goober's words as well.
    pub waits: String,
    /// Milliseconds since 1970, UTC.
    pub since: i64,
    /// Null for something that is about all of Goober.
    pub project_id: Option<String>,
    /// How many suggested tasks. Null for everything else.
    pub count: Option<u32>,
    /// Set while it is put off. It does not count then.
    pub later: Option<InboxLater>,
}

/// Until when an item is put off.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(test, derive(TS), ts(export, export_to = "inbox.ts"))]
pub struct InboxLater {
    /// When the user put it off. Milliseconds since 1970, UTC, as is `until`.
    pub since: i64,
    /// Null when it comes back once it changes, and not before.
    pub until: Option<i64>,
}

/// The value of the answer of `inbox.list`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(test, derive(TS), ts(export, export_to = "inbox.ts"))]
pub struct InboxList {
    pub count: InboxCount,
    /// In their order. Those that are put off come after all others.
    pub rows: Vec<InboxRow>,
}

/// The value of the answer of `inbox.count`.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(test, derive(TS), ts(export, export_to = "inbox.ts"))]
pub struct InboxCount {
    /// All that wait and are not put off.
    pub open: u32,
    /// How many of those have stopped work that was going on.
    pub stopped: u32,
    /// Those that are put off.
    pub later: u32,
}

/// The value of the answer of `inbox.items`, and of every method that changes
/// something here. For the app's own screen only.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(test, derive(TS), ts(export, export_to = "inbox.ts"))]
pub struct Inbox {
    pub count: InboxCount,
    /// In their order. At most `INBOX_LIMITS.items` together with `later`;
    /// `count` has all of them.
    pub items: Vec<InboxItem>,
    /// Those that are put off, in the same order.
    pub later: Vec<InboxItem>,
}

/// One item with all that the user needs. Texts are plain: characters that hide
/// or reorder text are written out, like `<U+202E>`. An agent, a tool or a file
/// can have written them, so show them as theirs.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(test, derive(TS), ts(export, export_to = "inbox.ts"))]
pub struct InboxItem {
    #[serde(flatten)]
    pub row: InboxRow,
    pub about: InboxAbout,
    pub names: InboxNames,
    /// Something that Goober has to say about this one.
    pub note: Option<String>,
    pub detail: InboxDetail,
    /// The last message of each of the other agents in this conversation, the
    /// newest first. Not part of the question.
    pub context: Vec<InboxQuote>,
    /// What can be answered here. Empty when the user has to go to `open`.
    pub answers: Vec<InboxOffer>,
    pub open: InboxOpen,
    /// How it can be put off. Null when it cannot.
    pub can_wait: Option<InboxWait>,
}

/// The ids of what an item is about. Null for what it has nothing to do with.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(test, derive(TS), ts(export, export_to = "inbox.ts"))]
pub struct InboxAbout {
    pub workspace_id: Option<String>,
    pub session_id: Option<String>,
    /// Null in the main line of the session.
    pub thread_id: Option<String>,
    pub burst_id: Option<String>,
    pub agent_id: Option<String>,
    pub run_id: Option<String>,
    /// While its program runs.
    pub terminal_id: Option<String>,
    /// The id of the coding tool, as in a coding run.
    pub tool: Option<String>,
    pub decision_id: Option<String>,
}

/// One line each. Null without a name, and for one that was deleted.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(test, derive(TS), ts(export, export_to = "inbox.ts"))]
pub struct InboxNames {
    pub project: Option<String>,
    pub session: Option<String>,
    pub thread: Option<String>,
    pub agent: Option<String>,
}

/// What is there to decide: `{"question": {...}}` and so on.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
#[cfg_attr(test, derive(TS), ts(export, export_to = "inbox.ts"))]
pub enum InboxDetail {
    /// What a coding run asks. It is answered in its terminal.
    Question(InboxQuestion),
    /// What agents want to spend, or what they miss.
    Spending(Box<InboxSpending>),
    Setup(InboxSetup),
    Folder(InboxFolder),
    Day(InboxDay),
    /// A question of a plan, with every answer and the reason in full, and who
    /// wrote each. When `answers` is empty, there is no room for it here.
    Decision(Box<Decision>),
    Tasks(InboxTasks),
    Run(InboxRun),
    Request(InboxRequest),
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(test, derive(TS), ts(export, export_to = "inbox.ts"))]
pub struct InboxQuestion {
    /// Its parts are null when the tool did not say what it asks.
    pub question: CodingQuestion,
    pub last_step: Option<CodingStep>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(test, derive(TS), ts(export, export_to = "inbox.ts"))]
pub struct InboxSpending {
    pub question: Question,
    /// Replies that this round has had so far.
    pub replies: u32,
    /// What all conversations have cost today.
    pub today_micro_usd: u64,
    /// The limit of the day. Null when the user has turned it off or has not
    /// chosen one.
    pub day_limit_micro_usd: Option<u64>,
    /// The same in requests, when the question is about a plan. The two amounts
    /// above have nothing to do with it then.
    pub plan_today: Option<InboxPlanToday>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(test, derive(TS), ts(export, export_to = "inbox.ts"))]
pub struct InboxPlanToday {
    /// What all conversations have sent to plans today.
    pub requests: u64,
    /// The limit of the day. Null when the user has turned it off or has not
    /// chosen one.
    pub limit: Option<u64>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(test, derive(TS), ts(export, export_to = "inbox.ts"))]
pub struct InboxSetup {
    /// All of it, exactly as it would run. Null when the repository has none.
    pub command: Option<String>,
    /// The files that are copied before, by their paths in the main checkout.
    pub copy_files: Vec<String>,
    pub failure: Option<SetupFailure>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(test, derive(TS), ts(export, export_to = "inbox.ts"))]
pub struct InboxFolder {
    /// Where it was. Null once that was deleted.
    pub path: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(test, derive(TS), ts(export, export_to = "inbox.ts"))]
pub struct InboxDay {
    pub spent_micro_usd: u64,
    pub limit_micro_usd: u64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(test, derive(TS), ts(export, export_to = "inbox.ts"))]
pub struct InboxTasks {
    /// The oldest ones, at most `INBOX_LIMITS.tasks`. The row says how many
    /// there are.
    pub first: Vec<InboxTask>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(test, derive(TS), ts(export, export_to = "inbox.ts"))]
pub struct InboxTask {
    /// Null for one that was deleted.
    pub title: Option<String>,
    pub change: SuggestionKind,
    /// The name of the agent that suggests it.
    pub agent: Option<String>,
    /// As in `Task`.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    #[cfg_attr(test, ts(as = "Option<bool>", optional))]
    pub after_reading: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(test, derive(TS), ts(export, export_to = "inbox.ts"))]
pub struct InboxRun {
    /// It was asking something when its program ended. What that was is not
    /// kept anywhere.
    pub question_lost: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(test, derive(TS), ts(export, export_to = "inbox.ts"))]
pub struct InboxRequest {
    /// What the outside tool is called. Null for the assistant.
    pub from: Option<String>,
    /// Then it is over. Milliseconds since 1970, UTC.
    pub expires_at: i64,
}

/// The beginning of a message that an agent wrote.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(test, derive(TS), ts(export, export_to = "inbox.ts"))]
pub struct InboxQuote {
    pub agent_id: String,
    pub agent: Option<String>,
    pub text: String,
    /// It goes on in the conversation.
    pub cut: bool,
}

/// What the user can say to an item here.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
#[cfg_attr(test, derive(TS), ts(export, export_to = "inbox.ts"))]
pub enum InboxAnswer {
    /// Send the reply that waits, or ask once more whether it may be sent.
    GoOn,
    /// End the burst.
    Stop,
    RunSetupAgain,
    /// Decide for the answer at this position: `{"choose": 2}`.
    Choose(u32),
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(test, derive(TS), ts(export, export_to = "inbox.ts"))]
pub struct InboxOffer {
    pub answer: InboxAnswer,
    /// For its button.
    pub label: String,
    /// What happens then.
    pub does: String,
}

/// Where the user can see all of it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(test, derive(TS), ts(export, export_to = "inbox.ts"))]
pub struct InboxOpen {
    pub place: InboxPlace,
    /// For its button.
    pub label: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
#[cfg_attr(test, derive(TS), ts(export, export_to = "inbox.ts"))]
pub enum InboxPlace {
    /// The tab of the coding run.
    Run,
    /// The session, or the thread when there is one.
    Chat,
    /// The plan of the session. Without a session, the tasks of the project.
    Plan,
    /// The decision, in the plan that it is in.
    Decision,
    Project,
    /// The spending limits in the settings.
    Limits,
    /// Where the assistant or the outside tool asks.
    Request,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
#[cfg_attr(test, derive(TS), ts(export, export_to = "inbox.ts"))]
pub enum InboxWait {
    /// Until a time.
    Time,
    /// Until a time, or until it changes: that happens without the user.
    TimeOrChange,
}

/// Parameters of `inbox.answer`. One item, and there is no way to name more.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
#[cfg_attr(test, derive(TS), ts(export, export_to = "inbox.ts"))]
pub struct AnswerInboxItem {
    pub id: String,
    /// The one that the user was shown.
    pub version: String,
    /// One of its `answers`.
    pub answer: InboxAnswer,
    /// The agent that is to reply to a chosen answer, as for `decisions.answer`.
    /// No other answer takes one.
    #[serde(default)]
    #[cfg_attr(test, ts(optional))]
    pub go_on_with: Option<String>,
}

/// Parameters of `inbox.later`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
#[cfg_attr(test, derive(TS), ts(export, export_to = "inbox.ts"))]
pub struct PutOffInboxItem {
    pub id: String,
    pub version: String,
    /// Milliseconds since 1970, UTC, at most `INBOX_LIMITS.laterDays` ahead.
    /// Null for until it changes.
    pub until: Option<i64>,
}

/// Parameters of `inbox.unlater`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
#[cfg_attr(test, derive(TS), ts(export, export_to = "inbox.ts"))]
pub struct TakeBackInboxItem {
    pub id: String,
    pub version: String,
}

/// The value of the answer of `inbox.news`: what is good to know and needs no
/// answer. It is counted nowhere.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(test, derive(TS), ts(export, export_to = "inbox.ts"))]
pub struct InboxNewsList {
    /// The newest first, at most `INBOX_LIMITS.news`.
    pub news: Vec<InboxNews>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(test, derive(TS), ts(export, export_to = "inbox.ts"))]
pub struct InboxNews {
    pub id: String,
    pub kind: InboxNewsKind,
    /// In Goober's words. That of a request has the name of the tool in it.
    pub title: String,
    /// Milliseconds since 1970, UTC.
    pub at: i64,
    pub project_id: Option<String>,
    pub about: InboxAbout,
    pub names: InboxNames,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
#[cfg_attr(test, derive(TS), ts(export, export_to = "inbox.ts"))]
pub enum InboxNewsKind {
    /// A run was done, and the user has looked at it.
    RunFinished,
    ThreadMerged,
    /// Nobody has answered a request in time.
    RequestEnded,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn kinds_have_the_names_of_the_wire() {
        for kind in InboxKind::ALL {
            let json = serde_json::to_value(kind).expect("writes");
            assert_eq!(json, kind.as_str());
        }
        assert!(InboxKind::ALL.is_sorted(), "in the order of the source");
    }

    #[test]
    fn an_answer_is_about_one_item() {
        let one = serde_json::json!({"id": "a", "version": "b", "answer": "stop"});
        assert!(serde_json::from_value::<AnswerInboxItem>(one.clone()).is_ok());
        for more in [
            serde_json::json!({"ids": ["a", "c"]}),
            serde_json::json!({"id": ["a", "c"]}),
            serde_json::json!({"all": true}),
        ] {
            let mut params = one.clone();
            for (field, value) in more.as_object().expect("an object") {
                params[field] = value.clone();
            }
            assert!(serde_json::from_value::<AnswerInboxItem>(params).is_err());
        }
    }
}
