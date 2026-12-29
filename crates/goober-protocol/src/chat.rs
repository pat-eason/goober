//! Messages, the replies to them, and what they cost.
//!
//! Amounts of money are whole millionths of a US dollar. Codes are stable and
//! for programs; a client has its own words for each.

use serde::{Deserialize, Serialize};
#[cfg(test)]
use ts_rs::TS;

use crate::decisions::{DecisionNotice, DecisionsPurged};
use crate::plan_documents::ReplyDocument;
use crate::reading::{ReplyReading, ReplySoFar};
use crate::skills::{MessageSkill, SkillRef};
use crate::thread_merge::MergeNotice;
use crate::workspace::{Session, StoredText};

/// The most a client may send here.
pub struct ChatLimits;

impl ChatLimits {
    /// Code points of a message.
    pub const MESSAGE: usize = 100_000;
    /// The largest spending limit: a million dollars.
    pub const MICRO_USD: u64 = 1_000_000 * 1_000_000;
    /// The largest limit for requests to plans.
    pub const PLAN_REQUESTS: u64 = 100_000;
    /// The highest price for a million tokens: a million dollars.
    pub const RATE: u64 = 1_000_000 * 1_000_000;
    /// Messages in one answer of `message.list`. There can be fewer, because
    /// their text has to fit too.
    pub const PAGE: u32 = 200;
    /// Characters of the id a client gives a message.
    pub const CLIENT_ID: usize = 64;
}

// Messages --------------------------------------------------------------------

/// Parameters of `session.send_message`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
#[cfg_attr(test, derive(TS), ts(export, export_to = "chat.ts"))]
pub struct SendMessage {
    pub session_id: String,
    /// A thread of this session. Left out for the main line.
    #[serde(default)]
    #[cfg_attr(test, ts(optional))]
    pub thread_id: Option<String>,
    /// `@handle` asks that agent. Without one the lead agent replies.
    pub text: String,
    /// An id the client chose for this message, such as a random UUID with its
    /// dashes: up to `CHAT_LIMITS.clientId` ASCII letters, digits and `-`, and
    /// not 32 or more hex digits alone, which look like a hash. A message sent
    /// again with the same one in this session is not stored again, and the
    /// answer is the message that was stored the first time, as it is now.
    /// Sent with another text or into another thread it is refused.
    #[serde(default)]
    #[cfg_attr(test, ts(optional))]
    pub client_id: Option<String>,
    /// A skill that the user chose. The text has to begin with a slash and its name,
    /// and what comes after that is what the skill is given. The engine reads it now
    /// and keeps what it read with the message. Without this a text that begins like
    /// that is a text and nothing else.
    #[serde(default)]
    #[cfg_attr(test, ts(optional))]
    pub skill: Option<SkillRef>,
}

/// One message of a conversation.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(test, derive(TS), ts(export, export_to = "chat.ts"))]
pub struct Message {
    pub id: String,
    pub session_id: String,
    /// Null in the main line of the session.
    pub thread_id: Option<String>,
    /// The burst it started, or belongs to.
    pub burst_id: Option<String>,
    /// `chat`, `review`, `system` for one from the app, `merge` for what came out
    /// of a thread, `handoff` for a note that a session starts with, or
    /// `decision` when Goober tells the agents what the user decided.
    pub kind: String,
    /// `user`, `agent`, `assistant` or `system`.
    pub author: String,
    /// Set when an agent wrote it.
    pub agent_id: Option<String>,
    /// While the message is streaming, the text so far. Null when there is none:
    /// the reply ended before its first word.
    pub body: Option<StoredText>,
    /// `queued`, `streaming`, `complete` or `interrupted`.
    pub state: String,
    /// What a message from the app is about: `profile` (the user changed the
    /// text about themselves) or `halted` (an agent was not asked again).
    pub note: Option<String>,
    /// How it ended. Null when the model was simply done.
    pub end: Option<ReplyEnd>,
    /// `length_limit` when the reply stopped at the longest one allowed and is
    /// short all the same, as with a model that thinks first.
    pub short_reason: Option<String>,
    /// How much of its room the conversation took when the agent was asked.
    pub context: Option<ContextSize>,
    /// Null for a message that cost nothing, and until a reply has ended.
    pub cost: Option<Cost>,
    /// The assistant wrote it and the user approved it.
    pub via_assistant: bool,
    /// Milliseconds since 1970.
    pub created_at: i64,
    /// Where it stands: messages are read in this order. Null while it waits for
    /// its turn.
    pub place: Option<u64>,
    /// For the kinds `merge` and `handoff`: which thread it came out of.
    pub merge: Option<MergeNotice>,
    /// For the kind `decision`: what was decided. Null once that message was
    /// deleted.
    pub decision: Option<DecisionNotice>,
    /// What the agent has read of the project's files for this reply. Left out
    /// when it read nothing.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(test, ts(optional))]
    pub reading: Option<ReplyReading>,
    /// Files were read in the same burst before this was written, by this agent
    /// or by one before it. So it can hold what somebody has put into a file, and
    /// no link in it opens without a question. Left out when it is false.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    #[cfg_attr(test, ts(as = "Option<bool>", optional))]
    pub after_reading: bool,
    /// The plan documents that the agent has written in for this reply, in the
    /// order in which it began with them. That goes by what is stored, and not by
    /// what the agent says about it. Left out when there are none.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    #[cfg_attr(test, ts(as = "Option<Vec<ReplyDocument>>", optional))]
    pub documents: Vec<ReplyDocument>,
    /// The skill that the user sent with it. `message.skill` has its text. Left out
    /// when there is none, and once the message was deleted.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(test, ts(optional))]
    pub skill: Option<MessageSkill>,
    /// While it is streaming: which text of this reply `body` is, as in
    /// `message.delta`. Left out for the first.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(test, ts(optional))]
    pub round: Option<u32>,
}

/// Why a reply ended early, or did not come.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(test, derive(TS), ts(export, export_to = "chat.ts"))]
pub struct ReplyEnd {
    /// `max_tokens`, `context_window`, `refusal` or `other` for a complete one.
    /// `stopped`, `engine_stopped`, `too_long`, `context_full`, `reading_off`,
    /// `documents_off`, `agent_changed`, `sign_in_changed` or the code of a provider's
    /// error for an interrupted one, such as a
    /// [`PlanTrouble`](crate::claude_plan::PlanTrouble) or a
    /// [`ChatGptTrouble`](crate::chatgpt_tokens::ChatGptTrouble).
    pub code: String,
    /// The provider's HTTP status, where that is what the error was about.
    pub status: Option<u16>,
    /// When the provider will take another request, in milliseconds since 1970.
    pub retry_at: Option<i64>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(test, derive(TS), ts(export, export_to = "chat.ts"))]
pub struct ContextSize {
    /// About how many tokens.
    pub tokens: u64,
    /// How many there can be. Null for a model nobody knows.
    pub window: Option<u64>,
    /// Time to suggest a new session.
    pub nearly_full: bool,
}

/// What something cost.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(test, derive(TS), ts(export, export_to = "chat.ts"))]
pub struct Cost {
    /// Null when the model has no price or it was for a plan.
    pub micro_usd: Option<u64>,
    /// `measured`; `estimated`, when the amount is the most it can have been;
    /// `unknown`, when the model has no price, or when it was for a plan and can have
    /// been paid for in another way; `plan`, when a monthly plan of the user's has paid,
    /// so that there is no amount for one reply; or `plan_or_credits`, when it was one
    /// of the two and the provider doesn't say which, as with a ChatGPT plan. Nothing
    /// is missing then, so it is not among the `unpriced`.
    pub basis: String,
}

/// Parameters of `message.list`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
#[cfg_attr(test, derive(TS), ts(export, export_to = "chat.ts"))]
pub struct ListMessages {
    pub session_id: String,
    /// A thread of this session. The answer has its own messages. For what it
    /// begins with ask for the line it branched from, `before` the place after
    /// its `fork_place`. Left out for the main line.
    #[serde(default)]
    #[cfg_attr(test, ts(optional))]
    pub thread_id: Option<String>,
    /// Only what has a smaller `place`, such as the `earlier` of the page after
    /// this one.
    #[serde(default)]
    #[cfg_attr(test, ts(optional))]
    pub before: Option<u64>,
    /// At most and by default `CHAT_LIMITS.page`.
    #[serde(default)]
    #[cfg_attr(test, ts(optional))]
    pub limit: Option<u32>,
}

/// The end of the main line or of a thread, or with `before` an earlier part of
/// it, as it is after the event `seq`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(test, derive(TS), ts(export, export_to = "chat.ts"))]
pub struct MessagePage {
    pub seq: u64,
    /// In reading order, the oldest first.
    pub messages: Vec<Message>,
    /// Pass it as `before` to get the part before this one. Null at the start.
    pub earlier: Option<u64>,
    /// Those that wait for their turn, oldest first. No agent has seen them.
    /// They come with the end of the conversation only.
    pub waiting: Vec<Message>,
    /// The burst that is going on, if there is one.
    pub burst: Option<Burst>,
}

/// The payload of the live message `message.delta`: the next piece of a reply.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(test, derive(TS), ts(export, export_to = "chat.ts"))]
pub struct MessageDelta {
    pub session_id: String,
    /// Null in the main line of the session.
    pub thread_id: Option<String>,
    pub message_id: String,
    /// Which text of the reply it belongs to, from 0. An agent that reads files
    /// can say something before it looks, and what it says after that is a new
    /// text with a higher number. That one takes the place of the text before,
    /// which was for the way there and is not kept.
    pub round: u32,
    /// Where the piece belongs: how much of the same text comes before it,
    /// counted as JavaScript counts the `length` of a string.
    pub at: u64,
    pub text: String,
}

// Who reads it ----------------------------------------------------------------

/// Parameters of `session.add_agent`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
#[cfg_attr(test, derive(TS), ts(export, export_to = "chat.ts"))]
pub struct AddSessionAgent {
    pub session_id: String,
    pub agent_id: String,
}

/// The answer of `session.add_agent`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(test, derive(TS), ts(export, export_to = "chat.ts"))]
pub struct SessionAgentAdded {
    pub session: Session,
    /// The agent reads everything that was said in the session so far, and
    /// through a provider that has not been sent any of it. Say so before it
    /// answers. Null when its provider has been sent this session before, or
    /// nothing of it has gone to any provider yet.
    pub provider_changed: Option<ProviderChanged>,
}

/// A provider that gets to read a conversation for the first time.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(test, derive(TS), ts(export, export_to = "chat.ts"))]
pub struct ProviderChanged {
    /// The provider of the agent that was added, such as `fireworks`.
    pub provider: String,
    /// Those that were sent some of the session before, by name.
    pub before: Vec<String>,
}

// Bursts ----------------------------------------------------------------------

/// One message of the user's and the replies it leads to.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(test, derive(TS), ts(export, export_to = "chat.ts"))]
pub struct Burst {
    pub id: String,
    pub session_id: String,
    pub thread_id: Option<String>,
    pub message_id: Option<String>,
    /// `running`, `waiting` for an answer to `question`, `finished`, `stopped`,
    /// or `interrupted` when the engine ended first.
    pub state: String,
    /// How many replies agents asked each other for. Known once it has ended.
    pub hops: u32,
    pub question: Option<Question>,
    /// The agent whose reply waits for its turn on a plan, where only a few are
    /// written at once. Nobody has to do anything, and nothing is counted for it
    /// yet. `burst.stop` ends this too.
    pub waits_for_place: Option<String>,
}

/// The payload of the live message `burst.place`: a reply waits for its turn on a
/// plan from now on, or not any more. It is in [`Burst`] as `waits_for_place`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(test, derive(TS), ts(export, export_to = "chat.ts"))]
pub struct BurstPlace {
    pub session_id: String,
    /// Null in the main line of the session.
    pub thread_id: Option<String>,
    pub burst_id: String,
    /// Whose reply waits. Null once none does.
    pub agent_id: Option<String>,
}

/// A request that was not sent, and why. `burst.continue` tries it again,
/// `burst.stop` gives up.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(test, derive(TS), ts(export, export_to = "chat.ts"))]
pub struct Question {
    /// Names this question in `burst.continue`.
    pub id: u64,
    /// `ask_to_continue` asks for permission to spend, and
    /// `plan_ask_to_continue` for more requests to a plan. With the others
    /// something has to change first: `daily_stop`, `price_unknown`,
    /// `limits_not_set`, `no_key`, `plan_daily_stop`, `plan_limits_not_set`,
    /// `plan_used_up`, a [`PlanTrouble`](crate::claude_plan::PlanTrouble), a
    /// [`ChatGptTrouble`](crate::chatgpt_tokens::ChatGptTrouble), or a code of the
    /// Keychain. Of those `plan_usage_credits` asks for permission too.
    pub code: String,
    /// For `ask_to_continue`: `limit`, or `overrun` when the last reply cost
    /// more than expected, or `unpriced` when an earlier cost is not known.
    pub reason: Option<String>,
    /// Whose reply it is about.
    pub agent_id: Option<String>,
    /// The most that a yes allows: what the request can cost, or with `reply` all
    /// the rest of that reply.
    pub reserve_micro_usd: Option<u64>,
    /// Spent so far, in this burst or for `daily_stop` today.
    pub spent_micro_usd: Option<u64>,
    pub limit_micro_usd: Option<u64>,
    /// For a reply that can take several requests, because its agent reads files.
    /// Left out for any other.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(test, ts(optional))]
    pub reply: Option<ReplySoFar>,
    /// For `plan_ask_to_continue`, `plan_daily_stop`, `plan_used_up` and
    /// `plan_usage_credits`. There is no amount of money then.
    pub plan: Option<PlanQuestion>,
}

/// What a question about a plan is about. A plan is counted in requests: a reply
/// is one, and one more for each time that the agent looks something up on the
/// way.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(test, derive(TS), ts(export, export_to = "chat.ts"))]
pub struct PlanQuestion {
    /// Requests so far, in this burst or for `plan_daily_stop` today.
    pub used: Option<u64>,
    /// The limit that the user has chosen.
    pub limit: Option<u64>,
    /// For `plan_ask_to_continue`: how many more a yes allows, in this burst and
    /// for all of its agents.
    pub more: Option<u64>,
    /// For `plan_used_up` and `plan_usage_credits`: when the plan can be used again,
    /// in milliseconds since 1970, UTC. Null when nobody has said so.
    pub resets_at: Option<i64>,
}

/// Parameters of `burst.continue` and `burst.answer_now`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
#[cfg_attr(test, derive(TS), ts(export, export_to = "chat.ts"))]
pub struct ContinueBurst {
    pub id: String,
    /// The `id` of the question the user was shown. A yes is good for one
    /// request, or with a `reply` in the question for the rest of that one, and
    /// up to the amount in that question. With a `plan` it is good for as many
    /// requests as that says, whichever agent of the burst makes them.
    pub question: u64,
}

// Limits and prices -----------------------------------------------------------

/// `"off"`, or an amount.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
#[cfg_attr(test, derive(TS), ts(export, export_to = "chat.ts"))]
pub enum SpendLimit {
    Off,
    MicroUsd(u64),
}

/// The answer of `limits.get` and `limits.set`. Null means that the user has
/// never chosen, and nothing is sent that costs money until they have chosen
/// both.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(test, derive(TS), ts(export, export_to = "chat.ts"))]
pub struct SpendLimits {
    /// A burst that could cost more asks first.
    pub burst_ask: Option<SpendLimit>,
    /// Nothing is sent that could bring the day above this.
    pub daily_stop: Option<SpendLimit>,
}

/// Parameters of `limits.set`. What is left out stays as it is.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields, default)]
#[cfg_attr(test, derive(TS), ts(export, export_to = "chat.ts", optional_fields))]
pub struct SetLimits {
    pub burst_ask: Option<SpendLimit>,
    pub daily_stop: Option<SpendLimit>,
}

/// `"off"`, or a number of requests.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
#[cfg_attr(test, derive(TS), ts(export, export_to = "chat.ts"))]
pub enum PlanLimit {
    Off,
    Requests(u64),
}

/// The answer of `limits.get_plan` and `limits.set_plan`: the limits for what a
/// monthly plan of the user's pays for. Null means that the user has never
/// chosen, and nothing is sent to a plan until they have chosen both. They have
/// nothing to do with the limits in dollars.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(test, derive(TS), ts(export, export_to = "chat.ts"))]
pub struct PlanLimits {
    /// A burst that has sent this many asks before the next one.
    pub burst_ask: Option<PlanLimit>,
    /// Nothing is sent to a plan any more once the day has had this many.
    pub daily_stop: Option<PlanLimit>,
}

/// Parameters of `limits.set_plan`. What is left out stays as it is.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields, default)]
#[cfg_attr(test, derive(TS), ts(export, export_to = "chat.ts", optional_fields))]
pub struct SetPlanLimits {
    pub burst_ask: Option<PlanLimit>,
    pub daily_stop: Option<PlanLimit>,
}

/// A model of a provider.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
#[cfg_attr(test, derive(TS), ts(export, export_to = "chat.ts"))]
pub struct ModelName {
    /// `anthropic`, `openai`, `fireworks`, `litellm`, `claude_plan` or `chatgpt`.
    pub provider: String,
    pub model: String,
}

/// Millionths of a US dollar for a million tokens: a price page's `$0.375` is
/// 375000.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(test, derive(TS), ts(export, export_to = "chat.ts"))]
pub struct ModelRates {
    pub input: u64,
    pub cache_read: u64,
    pub cache_write: u64,
    pub output: u64,
}

/// The answer of `price.get` and `price.set`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(test, derive(TS), ts(export, export_to = "chat.ts"))]
pub struct ModelPrice {
    pub provider: String,
    pub model: String,
    /// Null when nobody knows. Then the model can only be used with both
    /// spending limits off.
    pub rates: Option<ModelRates>,
    /// The user entered it, rather than it coming with Goober.
    pub entered: bool,
    /// How many tokens a prompt can have.
    pub context: Option<u64>,
}

/// Parameters of `price.set`. A cache price that is left out becomes the
/// dearest the provider has.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
#[cfg_attr(test, derive(TS), ts(export, export_to = "chat.ts"))]
pub struct SetPrice {
    pub provider: String,
    pub model: String,
    pub input: u64,
    pub output: u64,
    #[serde(default)]
    #[cfg_attr(test, ts(optional))]
    pub cache_read: Option<u64>,
    #[serde(default)]
    #[cfg_attr(test, ts(optional))]
    pub cache_write: Option<u64>,
}

/// The answer of `usage.today`: what the engine spent on this calendar day, or
/// may have.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(test, derive(TS), ts(export, export_to = "chat.ts"))]
pub struct UsageToday {
    pub spent_micro_usd: u64,
    /// Set aside for requests that are under way.
    pub reserved_micro_usd: u64,
    /// Requests whose cost nobody knows, so it is in neither amount: to a model
    /// without a price, or to a plan that may not have paid for them. One to a plan
    /// that is under way is not here yet.
    pub unpriced: u64,
    /// All requests to plans. Some of them can be in `unpriced` as well.
    pub plan_requests: u64,
}

/// The answer of `usage.session`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(test, derive(TS), ts(export, export_to = "chat.ts"))]
pub struct UsageSession {
    /// Includes the most that requests under way can cost.
    pub cost_micro_usd: u64,
    /// Requests whose cost nobody knows, so it is not in the amount.
    pub unpriced: u64,
    /// All requests to plans. Some of them can be in `unpriced` as well. Their tokens
    /// are below.
    pub plan_requests: u64,
    pub input_tokens: u64,
    pub output_tokens: u64,
    pub cache_read_tokens: u64,
    pub cache_write_tokens: u64,
}

/// The answer of `provider.test`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(test, derive(TS), ts(export, export_to = "chat.ts"))]
pub struct ProviderTest {
    /// Null when the provider took the key and the model.
    pub problem: Option<ProviderProblem>,
}

/// What went wrong at a provider. Never holds words of the provider's.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(test, derive(TS), ts(export, export_to = "chat.ts"))]
pub struct ProviderProblem {
    /// `auth` when the key was refused. That none is stored is the error
    /// `no_key` instead.
    pub code: String,
    pub status: Option<u16>,
    /// How long the provider asked to wait.
    pub retry_after_ms: Option<u64>,
}

// Deleting --------------------------------------------------------------------

/// Parameters of `message.purge` and `session.purge`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
#[cfg_attr(test, derive(TS), ts(export, export_to = "chat.ts"))]
pub struct PurgeText {
    pub id: String,
    /// Delete the messages, the tasks and the decisions in
    /// [`ChatPurge::copies`] as well, wherever they are.
    #[serde(default)]
    #[cfg_attr(test, ts(optional, as = "Option<bool>"))]
    pub copies: bool,
}

/// The answer of `message.purge` and `session.purge`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(test, derive(TS), ts(export, export_to = "chat.ts"))]
pub struct ChatPurge {
    /// False while a file still holds some of the text. Nothing shows it any
    /// more, and the engine keeps trying. Ask again to learn whether it is done.
    pub finished: bool,
    /// Why it is not finished.
    pub blocked_by: Option<String>,
    /// Texts that were made from what is gone now and can repeat it. They are
    /// still there.
    pub copies: Vec<TextCopy>,
    /// What became of the tasks that were made from it.
    pub tasks: TasksPurged,
    /// The same for decisions.
    pub decisions: DecisionsPurged,
}

/// Suggestions go with the message that they were made from. What the user
/// accepted stays, and is one of the copies.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(test, derive(TS), ts(export, export_to = "chat.ts"))]
pub struct TasksPurged {
    /// Suggestions that waited for the user and are gone now.
    pub suggestions: u32,
    /// Tasks that are still there with what they say.
    pub kept: u32,
    /// Only for a session: tasks that were in its plan and are in no plan now,
    /// also those that came from elsewhere or that the user added.
    pub left_without_plan: u32,
}

/// A text that was made from a conversation.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(test, derive(TS), ts(export, export_to = "chat.ts"))]
pub struct TextCopy {
    /// The kind of message, such as `merge` or `handoff`, or `brief` for the
    /// instructions of a coding run. `thread` when a message was deleted that
    /// showed a whole thread: what was said is still in there. `task` for one
    /// that the user accepted, or that an agent wrote that had read it.
    /// `decided` for a question that the user decided, `undecided` for one that
    /// has no answer that counts, and `decision` for a message that told agents
    /// of either. `document` for a plan document that was written in it, and
    /// `comment` for one of the user's on a change that was sent with it. These two
    /// stay also with the copies.
    pub kind: String,
    /// The message, the coding run, the thread, the task, the decision, the
    /// document or the comment.
    pub id: String,
    pub session_id: Option<String>,
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn limits_on_the_wire() {
        let limits = SpendLimits {
            burst_ask: Some(SpendLimit::MicroUsd(2_000_000)),
            daily_stop: Some(SpendLimit::Off),
        };
        let wire = json!({"burst_ask": {"micro_usd": 2_000_000}, "daily_stop": "off"});
        assert_eq!(serde_json::to_value(limits).expect("serialize"), wire);
        let set: SetLimits = serde_json::from_value(wire).expect("parse");
        assert_eq!(
            (set.burst_ask, set.daily_stop),
            (limits.burst_ask, limits.daily_stop)
        );
        for bad in ["-1", "1.5", "\"1\"", "null"] {
            let text = format!("{{\"burst_ask\": {{\"micro_usd\": {bad}}}}}");
            assert!(serde_json::from_str::<SetLimits>(&text).is_err(), "{bad}");
        }
    }
}
