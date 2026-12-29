//! The questions that come up while people and agents plan, and what the user
//! chose.
//!
//! A decision has a number. Everywhere that somebody reads it, it is "Decision
//! 3": `#3` is a task.
//!
//! In every text here a character that nobody sees is written out, as
//! `<U+202E>`. Show it as plain text, and say who wrote it: an agent can have.

use serde::{Deserialize, Serialize};
#[cfg(test)]
use ts_rs::TS;

use crate::inbox::InboxLater;
use crate::tasks::{OutsideScope, PlanScope};
use crate::tasks_confirm::KickoffStart;
use crate::threads::ThreadStatus;
use crate::workspace::StoredText;

/// What becomes of a question.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
#[cfg_attr(test, derive(TS), ts(export, export_to = "decisions.ts"))]
pub enum DecisionState {
    /// It waits for the user.
    Open,
    /// The user chose an answer. Nothing else can.
    Decided,
    /// It needs none any more.
    Dropped,
}

impl DecisionState {
    /// As it is stored.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Open => "open",
            Self::Decided => "decided",
            Self::Dropped => "dropped",
        }
    }

    pub fn from_name(name: &str) -> Option<Self> {
        let all = [Self::Open, Self::Decided, Self::Dropped];
        all.into_iter().find(|it| it.as_str() == name)
    }
}

/// A question with its answers, as it is now.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(test, derive(TS), ts(export, export_to = "decisions.ts"))]
pub struct Decision {
    pub id: String,
    pub project_id: String,
    /// What people call it, as in "Decision 3". No other decision of the
    /// project ever has it.
    pub number: u32,
    pub state: DecisionState,
    /// Goes up with every change of a text. Pass it along with an answer, so
    /// that nothing is decided that the user has not seen.
    pub revision: u32,
    /// One line, as each of the texts here.
    pub question: StoredText,
    /// Who asked. That is who wrote the message, and not whom it names.
    pub asked_by: DecisionWriter,
    /// Two to four from whoever asked, and maybe one after them that the user has
    /// written instead.
    pub answers: Vec<DecisionAnswer>,
    /// What the writer would take, and why. Goober cannot tell whether it is
    /// true.
    pub opinion: Option<DecisionOpinion>,
    /// Something in the texts was written out because nobody would see it.
    pub has_hidden: bool,
    /// The position of the answer that the user chose, and when that was. For a
    /// dropped one it is the answer that counted before, and counts no longer.
    pub decided: Option<Decided>,
    /// The session in whose plan it is. The user can move it. Null for none.
    pub plan_session_id: Option<String>,
    /// Where it was asked, which stays the same when it is moved. Null when that
    /// was outside of a conversation.
    pub session_id: Option<String>,
    pub thread_id: Option<String>,
    /// What that thread is now.
    pub thread_status: Option<ThreadStatus>,
    /// The message that asked. Null when it was no message.
    pub message_id: Option<String>,
    /// The thread was let go. No build is given it until the user wants that, or
    /// has the thread back. See `decisions.restore`.
    pub set_aside: bool,
    /// Which conversation has been told how it is now: what was decided, or that
    /// no answer counts any more. Null while none has, as when its session is
    /// closed or nobody was ever told of an answer, and when that message was
    /// deleted. Then it is not told again.
    pub told: Option<DecisionTold>,
    /// Until when an open one is put off in the inbox. It does not wait then.
    pub later: Option<InboxLater>,
    /// The builds that were given it, the newest first and at most 20.
    pub builds: Vec<DecisionBuild>,
    /// Milliseconds since 1970, UTC.
    pub created_at: i64,
    /// An agent asked it after it or another one had read files in the same
    /// burst, so it can hold what somebody has put into a file. Choosing takes a
    /// click then and no key. No change of the texts takes that away. Left out
    /// when it is false.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    #[cfg_attr(test, ts(as = "Option<bool>", optional))]
    pub after_reading: bool,
}

/// Who wrote something.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(test, derive(TS), ts(export, export_to = "decisions.ts"))]
pub struct DecisionWriter {
    pub kind: DecisionWriterKind,
    /// For an agent.
    pub agent_id: Option<String>,
    /// For a connected tool, unless it has no pairing.
    pub pairing_id: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
#[cfg_attr(test, derive(TS), ts(export, export_to = "decisions.ts"))]
pub enum DecisionWriterKind {
    User,
    Agent,
    Assistant,
    /// A tool that is connected to Goober.
    Outside,
}

impl DecisionWriterKind {
    /// As it is stored.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::User => "user",
            Self::Agent => "agent",
            Self::Assistant => "assistant",
            Self::Outside => "outside",
        }
    }

    pub fn from_name(name: &str) -> Option<Self> {
        let all = [Self::User, Self::Agent, Self::Assistant, Self::Outside];
        all.into_iter().find(|it| it.as_str() == name)
    }
}

/// One of the answers to choose from.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(test, derive(TS), ts(export, export_to = "decisions.ts"))]
pub struct DecisionAnswer {
    /// Counted from 1.
    pub position: u32,
    pub text: StoredText,
    pub written_by: DecisionWriter,
    /// Whose idea the writer says that it is. Nobody has checked that, so show
    /// it as what the writer says, and never with the picture of the other one:
    /// "Written by Finch, who says it is Margo's idea".
    pub named_agent_id: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(test, derive(TS), ts(export, export_to = "decisions.ts"))]
pub struct DecisionOpinion {
    /// The position of the answer.
    pub take: u32,
    pub why: Option<StoredText>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(test, derive(TS), ts(export, export_to = "decisions.ts"))]
pub struct Decided {
    /// The position of the answer.
    pub position: u32,
    /// Milliseconds since 1970, UTC.
    pub at: i64,
}

/// The message that told the agents.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(test, derive(TS), ts(export, export_to = "decisions.ts"))]
pub struct DecisionTold {
    pub message_id: String,
    /// Whose agents know it. Say "The agents in" and the name of this session,
    /// and not "every agent here": others may not.
    pub session_id: String,
    pub thread_id: Option<String>,
    /// Those who take part there. Nobody was asked to reply.
    pub agent_ids: Vec<String>,
    /// It has its turn after what is being written there.
    pub waits: bool,
}

/// A build that was given a decision.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(test, derive(TS), ts(export, export_to = "decisions.ts"))]
pub struct DecisionBuild {
    pub run_id: String,
    /// Where the build was started from. A decision that was moved can have
    /// builds of other sessions, and that stays in their record.
    pub session_id: Option<String>,
    /// Only one that is `started` was really told. With `unknown` nobody knows.
    pub start: KickoffStart,
}

/// Parameters of `decisions.list`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
#[cfg_attr(test, derive(TS), ts(export, export_to = "decisions.ts"))]
pub struct ListDecisions {
    pub project_id: String,
    pub scope: PlanScope,
}

/// The answer of `decisions.list`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(test, derive(TS), ts(export, export_to = "decisions.ts"))]
pub struct DecisionList {
    /// The oldest first. At most `LIMITS.page`.
    pub open: Vec<Decision>,
    /// How many there are for `decisions.past` with the same scope.
    pub decided: u32,
    pub dropped: u32,
    /// Open ones of the project that are not in this scope.
    pub outside_scope: OutsideScope,
}

/// Parameters of `decisions.past`, what changed last first.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
#[cfg_attr(test, derive(TS), ts(export, export_to = "decisions.ts"))]
pub struct ListPastDecisions {
    pub project_id: String,
    pub scope: PlanScope,
    pub state: PastDecisionState,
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
#[cfg_attr(test, derive(TS), ts(export, export_to = "decisions.ts"))]
pub enum PastDecisionState {
    Decided,
    Dropped,
}

/// Parameters of `decisions.reply_price`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
#[cfg_attr(test, derive(TS), ts(export, export_to = "decisions.ts"))]
pub struct PriceReply {
    pub decision_id: String,
    /// Who would go on, as in `go_on_with`.
    pub agent_id: String,
}

/// What it costs when an agent goes on with an answer: all requests of that one
/// reply together, however much it reads for it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(test, derive(TS), ts(export, export_to = "decisions.ts"))]
pub struct ReplyPrice {
    /// A monthly plan of the user's pays for it, so there is no amount.
    pub on_plan: bool,
    /// Millionths of a dollar. Null on a plan, and when nobody knows the price of
    /// the model.
    pub most_micro_usd: Option<u64>,
    /// The user is asked again before more than this is spent. Null when the reply
    /// can't come to that, or without such a limit.
    pub asks_at_micro_usd: Option<u64>,
}

/// Parameters of `decisions.answer`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
#[cfg_attr(test, derive(TS), ts(export, export_to = "decisions.ts"))]
pub struct AnswerDecision {
    pub decision_id: String,
    /// The one that the user was shown.
    pub revision: u32,
    /// Which of its answers. Either this or `own_text`, and never both.
    #[serde(default)]
    #[cfg_attr(test, ts(optional))]
    pub position: Option<u32>,
    /// What the user has written instead, in one line of at most 200 characters.
    /// It becomes the last answer of a new revision, and is chosen with that.
    #[serde(default)]
    #[cfg_attr(test, ts(optional))]
    pub own_text: Option<String>,
    /// The agent that is to reply to it, by its id. That costs money, as every
    /// reply does. Without it nobody replies.
    #[serde(default)]
    #[cfg_attr(test, ts(optional))]
    pub go_on_with: Option<String>,
}

/// Parameters of `decisions.move`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
#[cfg_attr(test, derive(TS), ts(export, export_to = "decisions.ts"))]
pub struct MoveDecision {
    pub decision_id: String,
    /// The one that the user has seen.
    pub revision: u32,
    /// The plan that the user has seen it in. Null for none.
    #[serde(deserialize_with = "Option::deserialize")]
    pub from_session: Option<String>,
    /// Null for none.
    #[serde(deserialize_with = "Option::deserialize")]
    pub to_session: Option<String>,
}

/// Parameters of `decisions.blocks`, in the order in which the messages were
/// written.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
#[cfg_attr(test, derive(TS), ts(export, export_to = "decisions.ts"))]
pub struct ListDecisionBlocks {
    /// With all its threads.
    pub session_id: String,
    #[serde(default)]
    #[cfg_attr(test, ts(optional))]
    pub after: Option<u64>,
    #[serde(default)]
    #[cfg_attr(test, ts(optional))]
    pub limit: Option<u32>,
}

/// A message of an agent that asked something at its end, and what became of
/// it. For the line below the message.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(test, derive(TS), ts(export, export_to = "decisions.ts"))]
pub struct DecisionBlock {
    pub message_id: String,
    pub thread_id: Option<String>,
    pub outcome: DecisionOutcome,
    /// In Goober's words. This is the only place that says it.
    pub says: String,
    /// The one that the message asked, or that the project had already.
    pub decision: Option<DecisionRef>,
    /// For a question that the project had already: the answers in this message
    /// that the decision does not have. They were not added to it.
    pub other_answers: Vec<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
#[cfg_attr(test, derive(TS), ts(export, export_to = "decisions.ts"))]
pub enum DecisionOutcome {
    Raised,
    /// It is not in the form that Goober reads, or names somebody who is not an
    /// agent of the session.
    Unreadable,
    /// The message has a list of tasks as well.
    TwoKinds,
    /// The project had this question before, whatever became of it.
    Repeated,
    /// As many are open in the project as can be.
    ProjectFull,
    /// As many are open of this agent as can be.
    AgentFull,
    /// The agent has asked enough until the user writes something again.
    AgentWaits,
}

impl DecisionOutcome {
    pub const ALL: [Self; 7] = [
        Self::Raised,
        Self::Unreadable,
        Self::TwoKinds,
        Self::Repeated,
        Self::ProjectFull,
        Self::AgentFull,
        Self::AgentWaits,
    ];

    /// As it is stored.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Raised => "raised",
            Self::Unreadable => "unreadable",
            Self::TwoKinds => "two_kinds",
            Self::Repeated => "repeated",
            Self::ProjectFull => "project_full",
            Self::AgentFull => "agent_full",
            Self::AgentWaits => "agent_waits",
        }
    }

    pub fn from_name(name: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|it| it.as_str() == name)
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(test, derive(TS), ts(export, export_to = "decisions.ts"))]
pub struct DecisionRef {
    pub id: String,
    pub number: u32,
    pub state: DecisionState,
}

/// The answer of `decisions.for_handoff`: what a build from the plan of a
/// session is told. Nothing else of a decision goes to a coding tool: no answer
/// that was not chosen, no reason and no opinion.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(test, derive(TS), ts(export, export_to = "decisions.ts"))]
pub struct HandoffDecisions {
    /// What was decided last first.
    pub decided: Vec<HandoffDecided>,
    /// The oldest first. The coding tool is told not to choose.
    pub open: Vec<HandoffOpen>,
    /// Decided ones that are left out because there are more than 40.
    pub left_out: u32,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(test, derive(TS), ts(export, export_to = "decisions.ts"))]
pub struct HandoffDecided {
    pub id: String,
    pub number: u32,
    pub revision: u32,
    pub question: String,
    pub asked_by: DecisionWriter,
    /// The one that the user chose.
    pub answer: String,
    pub answer_by: DecisionWriter,
    /// Its position, for the record of the build.
    pub position: u32,
    /// As in [`Decision`].
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    #[cfg_attr(test, ts(as = "Option<bool>", optional))]
    pub after_reading: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(test, derive(TS), ts(export, export_to = "decisions.ts"))]
pub struct HandoffOpen {
    pub id: String,
    pub number: u32,
    pub revision: u32,
    pub question: String,
    pub asked_by: DecisionWriter,
    /// As in [`Decision`].
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    #[cfg_attr(test, ts(as = "Option<bool>", optional))]
    pub after_reading: bool,
}

/// The answer of `decisions.of_run`: what a build was given, by number.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(test, derive(TS), ts(export, export_to = "decisions.ts"))]
pub struct RunDecisions {
    /// Whether the coding tool has begun, and with that been told of these. With
    /// `unknown` nobody knows. Null for a run that was given none.
    pub start: Option<KickoffStart>,
    pub decisions: Vec<RunDecision>,
    /// Those of the plans that it got after its start, the last one first. One without
    /// decisions is not in it.
    pub sent: Vec<SentDecisions>,
}

/// What stood in a plan that a run got when it was open already.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(test, derive(TS), ts(export, export_to = "decisions.ts"))]
pub struct SentDecisions {
    pub send_id: String,
    pub start: KickoffStart,
    pub decisions: Vec<RunDecision>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(test, derive(TS), ts(export, export_to = "decisions.ts"))]
pub struct RunDecision {
    pub id: String,
    pub number: u32,
    /// What it said when the build was given it.
    pub question: StoredText,
    /// The answer that the build was given. Null when it was open then.
    pub answer: Option<StoredText>,
    pub then: DecisionThen,
    /// The answer that it has now. Null when it has none.
    pub answer_now: Option<StoredText>,
    pub since: DecisionSince,
    /// The same in Goober's words. Null when nothing has changed.
    pub says: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
#[cfg_attr(test, derive(TS), ts(export, export_to = "decisions.ts"))]
pub enum DecisionThen {
    Open,
    Decided,
}

/// How a decision is now, seen from a build that was given it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
#[cfg_attr(test, derive(TS), ts(export, export_to = "decisions.ts"))]
pub enum DecisionSince {
    /// As it was.
    Same,
    /// It was open then and is decided now.
    Decided,
    /// Anything else.
    Changed,
}

/// For the message of the kind `decision` that tells the agents. Its `body` is
/// what they are told, to the letter.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(test, derive(TS), ts(export, export_to = "decisions.ts"))]
pub struct DecisionNotice {
    pub decision_id: String,
    pub number: u32,
    /// What the user did then. A later message can say something else, and only
    /// the last one about a decision counts.
    pub said: DecisionSaid,
    /// As it was when the agents were told, also if it has changed since.
    pub question: StoredText,
    pub asked_by: DecisionWriter,
    /// The one that the user chose. Null when no answer counts any more.
    pub answer: Option<StoredText>,
    pub answer_by: Option<DecisionWriter>,
    /// The agent that the user has asked to go on with it. Null when they have
    /// only told the agents.
    pub goes_on_with: Option<String>,
}

/// What a message tells the agents about a decision.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
#[cfg_attr(test, derive(TS), ts(export, export_to = "decisions.ts"))]
pub enum DecisionSaid {
    /// The user has chosen this answer.
    Decided,
    /// This one counts now, and the one that they were told before no longer.
    Changed,
    /// The answer that they were told no longer counts, and there is none.
    Reopened,
    /// The same, and the question needs none any more.
    Dropped,
}

impl DecisionSaid {
    /// As it is stored.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Decided => "decided",
            Self::Changed => "changed",
            Self::Reopened => "reopened",
            Self::Dropped => "dropped",
        }
    }

    pub fn from_name(name: &str) -> Option<Self> {
        let all = [Self::Decided, Self::Changed, Self::Reopened, Self::Dropped];
        all.into_iter().find(|it| it.as_str() == name)
    }
}

/// Parameters of `project.set_decisions_suggest`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
#[cfg_attr(test, derive(TS), ts(export, export_to = "decisions.ts"))]
pub struct SetDecisionsSuggest {
    pub id: String,
    pub decisions_suggest: bool,
}

/// What a purge did to decisions. One without an answer that counts goes with the
/// message that asked. What the user decided stays, and is one of the copies. So
/// does one that a deleted message only told of.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(test, derive(TS), ts(export, export_to = "decisions.ts"))]
pub struct DecisionsPurged {
    /// Open ones that are dropped now, with everything they said.
    pub dropped: u32,
    /// Decided ones that are still there with what they say.
    pub kept: u32,
    /// Only for a session: decisions that were in its plan and are in no plan
    /// now.
    pub left_without_plan: u32,
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn the_stored_names_are_those_on_the_wire() {
        for name in ["open", "decided", "dropped"] {
            let state = DecisionState::from_name(name).expect("a state");
            assert_eq!(serde_json::to_value(state).expect("writes"), name);
            assert_eq!(state.as_str(), name);
        }
        for name in ["user", "agent", "assistant", "outside"] {
            let kind = DecisionWriterKind::from_name(name).expect("a kind");
            assert_eq!(serde_json::to_value(kind).expect("writes"), name);
            assert_eq!(kind.as_str(), name);
        }
        for name in ["decided", "changed", "reopened", "dropped"] {
            let said = DecisionSaid::from_name(name).expect("what was said");
            assert_eq!(serde_json::to_value(said).expect("writes"), name);
            assert_eq!(said.as_str(), name);
        }
        for outcome in DecisionOutcome::ALL {
            let name = outcome.as_str();
            assert_eq!(serde_json::to_value(outcome).expect("writes"), name);
            assert_eq!(DecisionOutcome::from_name(name), Some(outcome));
        }
    }

    #[test]
    fn a_move_says_from_where_and_to_where() {
        let read = |value| serde_json::from_value::<MoveDecision>(value);
        let whole =
            json!({"decision_id": "d", "revision": 1, "from_session": null, "to_session": null});
        assert!(read(whole.clone()).is_ok());
        for part in ["decision_id", "revision", "from_session", "to_session"] {
            let mut without = whole.clone();
            without.as_object_mut().expect("an object").remove(part);
            assert!(read(without).is_err(), "{part}");
        }
    }

    #[test]
    fn an_answer_names_what_was_shown() {
        let read = |value| serde_json::from_value::<AnswerDecision>(value);
        let whole = json!({"decision_id": "d", "revision": 1, "position": 2});
        let answer = read(whole.clone()).expect("reads");
        assert_eq!((answer.go_on_with, answer.own_text), (None, None));
        for part in ["decision_id", "revision"] {
            let mut without = whole.clone();
            without.as_object_mut().expect("an object").remove(part);
            assert!(read(without).is_err(), "{part}");
        }
        let own = json!({"decision_id": "d", "revision": 1, "own_text": "Neither"});
        assert_eq!(read(own).expect("reads").position, None);
        // Nobody can say whose words they are, or why.
        for more in ["answer", "text", "why", "actor", "written_by"] {
            let mut with = whole.clone();
            with[more] = json!("x");
            assert!(read(with).is_err(), "{more}");
        }
    }
}
