//! Asking a model for a reply.

use std::fmt;
use std::future::Future;
use std::pin::Pin;
use std::time::{Duration, SystemTime};

use goober_secrets::Secret;
use serde::Deserialize;

use crate::abilities;
use crate::context::{Block, DEFAULT_MAX_TOKENS, Role};
use crate::documents::{self, Listed};
use crate::rounds::{Asked, Round};
use crate::spend::Pays;
use crate::tools::{Offer, Support, ToolSet};

mod address;
mod anthropic;
mod chatgpt;
mod claude_plan;
mod compatible;
#[cfg(any(test, feature = "fake-provider"))]
mod fake;
mod http;
mod litellm;
#[cfg(test)]
mod round_tests;
mod sse;
#[cfg(test)]
mod stub;

pub use address::{Address, AddressError};
pub use anthropic::Anthropic;
pub use chatgpt::{ChatGpt, ChatGptFault, ChatGptPlan, PlanModel, PlanModels, SignIn};
pub use claude_plan::{ClaudePlan, Ending, Heard, Launcher, News, Offered, Order, Talk};
pub use compatible::{Fireworks, OpenAi};
#[cfg(any(test, feature = "fake-provider"))]
pub use fake::{FakeProvider, OpenReply, Seen};
pub use litellm::{LiteLlm, ModelList};
#[cfg(test)]
pub(crate) use stub::{Answer, Stub};

/// Whom Goober can talk to: three companies, a proxy of the user's own, and two of
/// the companies through a plan that the user pays for by the month.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ProviderId {
    Anthropic,
    OpenAi,
    Fireworks,
    LiteLlm,
    #[serde(rename = "claude_plan")]
    ClaudePlan,
    /// OpenAI, with the user's sign-in. No key belongs to it.
    ChatGpt,
}

impl ProviderId {
    pub const ALL: [Self; 6] = [
        Self::Anthropic,
        Self::OpenAi,
        Self::Fireworks,
        Self::LiteLlm,
        Self::ClaudePlan,
        Self::ChatGpt,
    ];

    /// Those that are asked over HTTP, with a key of the user's.
    pub const WITH_KEY: [Self; 4] = [
        Self::Anthropic,
        Self::OpenAi,
        Self::Fireworks,
        Self::LiteLlm,
    ];

    /// Those with an address that is the same for everybody, and prices that
    /// can be looked up.
    pub const COMPANIES: [Self; 3] = [Self::Anthropic, Self::OpenAi, Self::Fireworks];

    /// Stable name, as stored and as used in the price table.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Anthropic => "anthropic",
            Self::OpenAi => "openai",
            Self::Fireworks => "fireworks",
            Self::LiteLlm => "litellm",
            Self::ClaudePlan => "claude_plan",
            Self::ChatGpt => "chatgpt",
        }
    }

    /// How its requests are paid for. Everything about limits goes by this, and
    /// never by who it is.
    pub fn pays(self) -> Pays {
        match self {
            Self::Anthropic | Self::OpenAi | Self::Fireworks | Self::LiteLlm => Pays::Money,
            Self::ClaudePlan | Self::ChatGpt => Pays::Plan,
        }
    }

    /// Whether the user has credits beside the plan that can pay as well, and nobody
    /// says which of the two did. A key never pays for it.
    pub fn plan_or_credits(self) -> bool {
        self == Self::ChatGpt
    }

    /// Whether one program answers for all of a reply. It is started for that and for
    /// nothing else, so what has failed is never asked for in another way.
    pub fn is_a_program(self) -> bool {
        self == Self::ClaudePlan
    }

    /// Whether the tokens it reports are taken as they are. A proxy can report
    /// anything, and a number that no request could reach would use up the
    /// limit of the day for every other provider too. What a program on this
    /// computer says is no better, and what a plan's answers say is not described
    /// anywhere.
    pub(crate) fn counts_truly(self) -> bool {
        match self {
            Self::Anthropic | Self::OpenAi | Self::Fireworks => true,
            Self::LiteLlm | Self::ClaudePlan | Self::ChatGpt => false,
        }
    }

    pub fn from_name(name: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|id| id.as_str() == name)
    }
}

/// What to ask a model.
///
/// Made from a [`Render`](crate::context::Render). Without
/// [`offering`](Self::offering) it has no tools: the agent takes text and gives
/// text.
#[derive(Debug, Clone)]
pub struct ProviderRequest {
    /// The tag of the agent that is asked.
    pub(crate) me: Option<String>,
    pub(crate) model: String,
    pub(crate) system: Vec<String>,
    pub(crate) blocks: Vec<Block>,
    /// The last block is Goober's list of plan documents. It is no part of the
    /// conversation, and another request has another one.
    pub(crate) has_list: bool,
    /// Indexes of the blocks to cache up to, in order.
    pub(crate) breakpoints: Vec<usize>,
    /// A proxy is told of them too, because the model behind it is Anthropic's.
    pub(crate) marked: bool,
    pub(crate) max_tokens: u32,
    pub(crate) tools: Option<Offer>,
    /// What the agent did for this reply so far. It comes after the
    /// conversation.
    pub(crate) rounds: Vec<Round>,
}

/// The most places that Anthropic takes to cache up to.
const MOST_BREAKPOINTS: usize = 4;

/// Up to where a request is cached: indexes of its blocks and of its rounds.
#[derive(Debug, PartialEq, Eq, Default)]
pub(crate) struct Marks {
    pub(crate) blocks: Vec<usize>,
    pub(crate) rounds: Vec<usize>,
}

impl ProviderRequest {
    pub(crate) fn new(
        model: String,
        system: Vec<String>,
        blocks: Vec<Block>,
        breakpoints: Vec<usize>,
    ) -> Self {
        Self {
            me: None,
            model,
            system,
            blocks,
            has_list: false,
            breakpoints,
            marked: false,
            max_tokens: DEFAULT_MAX_TOKENS,
            tools: None,
            rounds: Vec::new(),
        }
    }

    /// Lets the agent use tools, unless it is known that its model can't. If the
    /// first request of a reply is refused, it goes out once more without them.
    ///
    /// The tools stay the same for the whole reply, like the system text.
    #[must_use]
    pub fn offering(mut self, set: ToolSet, support: Support) -> Self {
        self.tools = match support {
            Support::No => None,
            Support::Yes | Support::Unknown => Some(Offer { set, closed: false }),
        };
        self
    }

    /// Puts the list of the plan documents that there are after the conversation.
    /// Only for an agent that was [offered](Self::offering) the tools for them,
    /// and nothing changes for another one, or when there are none.
    ///
    /// It stays the same for the whole reply. What the agent changes in the
    /// meantime it is told by the answer to that.
    #[must_use]
    pub fn listing(mut self, documents: &[Listed]) -> Self {
        let offered = self.tools.is_some_and(|offer| offer.set.has_documents());
        if offered
            && !self.has_list
            && let Some(text) = documents::block(documents)
        {
            // After the places to cache up to were chosen, so none is behind it.
            let role = Role::User;
            self.blocks.push(Block { role, text });
            self.has_list = true;
        }
        self
    }

    /// The request that goes on after a round.
    #[must_use]
    pub fn after(mut self, round: Round) -> Self {
        self.rounds.push(round);
        self
    }

    /// The same without what the agent read last, for a request that is too
    /// long. None when nothing is left of what it read. What it wrote stays, see
    /// [`Round::without_read`].
    #[must_use]
    pub fn without_the_last_read(mut self) -> Option<Self> {
        let at = self.rounds.iter().rposition(Round::has_read)?;
        let rest = self.rounds.remove(at).without_read();
        self.rounds.splice(at..at, rest);
        Some(self)
    }

    /// The same without anything that the agent read, for a request that is kept
    /// for a long time.
    #[must_use]
    pub fn without_all_read(mut self) -> Self {
        let rounds = std::mem::take(&mut self.rounds);
        self.rounds = rounds.into_iter().filter_map(Round::without_read).collect();
        self
    }

    /// Whether it brings along what the agent has looked at or written for this
    /// reply, and what it thought about it.
    pub fn has_rounds(&self) -> bool {
        !self.rounds.is_empty()
    }

    /// Whether the agent has written something for this reply.
    pub fn has_written(&self) -> bool {
        self.rounds.iter().any(Round::has_written)
    }

    /// Asks for the answer now: the agent has the same tools, may use none of
    /// them and is told so. For the last request of a reply. Without tools
    /// nothing changes.
    #[must_use]
    pub fn last(mut self) -> Self {
        if let Some(offer) = &mut self.tools {
            offer.closed = true;
        }
        self
    }

    /// Whether the agent can ask for something.
    pub fn has_tools(&self) -> bool {
        self.tools.is_some_and(|offer| !offer.closed)
    }

    pub(crate) fn is_last(&self) -> bool {
        self.tools.is_some_and(|offer| offer.closed)
    }

    /// Whether it is worth sending once more without tools after this error. The
    /// words of the refusal don't matter: each proxy has others. Only for the
    /// first request of a reply, because a later one refers to calls.
    ///
    /// Also when the model is said to be missing: a router says so when nobody who
    /// runs the model takes tools. If it is really missing, that shows the second
    /// time, and neither try costs anything.
    ///
    /// Also for a model that has used tools before. Some want something back
    /// with every later message that Goober does not keep, and refuse only then.
    pub(crate) fn can_do_without_tools(&self, error: ProviderError) -> bool {
        let refused = matches!(
            error,
            ProviderError::Rejected { status: 400 | 422 }
                | ProviderError::ModelNotFound
                | ProviderError::ChatGpt(ChatGptFault::Unsupported)
        );
        refused && self.tools.is_some() && self.rounds.is_empty()
    }

    /// Whether it is worth sending once more without marks after this error. Also
    /// for a later request of a reply, because what an agent read is marked in
    /// another way than what somebody said. Like for tools, the words of the refusal
    /// don't matter.
    pub(crate) fn can_do_without_marks(&self, error: ProviderError) -> bool {
        self.marked && matches!(error, ProviderError::Rejected { status: 400 | 422 })
    }

    /// Makes it one that never had tools. What the agent is told matches what it
    /// has, also then, and it gets no list of documents that it can't open.
    pub(crate) fn take_back_tools(&mut self) {
        self.tools = None;
        abilities::take_back(&mut self.system);
        if self.has_list {
            self.blocks.pop();
            self.has_list = false;
        }
    }

    /// Where Anthropic is to cache up to: the end of the last round, for the next
    /// request, and the end of what the last request had, to find it. The rest
    /// is for what the conversation has by itself, and its end before the others.
    ///
    /// None in the last request. Nothing cached before fits it, because it
    /// allows no calls, and nobody reads what it would leave behind. Writing
    /// that costs twice as much as reading it once.
    pub(crate) fn marks(&self) -> Marks {
        if self.is_last() {
            return Marks::default();
        }
        let rounds = self.rounds.len();
        let of_rounds = rounds.saturating_sub(2)..rounds;
        let left = MOST_BREAKPOINTS - of_rounds.len();
        let skipped = self.breakpoints.len().saturating_sub(left);
        Marks {
            blocks: self.breakpoints[skipped..].to_vec(),
            rounds: of_rounds.collect(),
        }
    }

    /// The longest reply to pay for, thinking included. At least one token.
    #[must_use]
    pub fn max_tokens(mut self, max_tokens: u32) -> Self {
        self.max_tokens = max_tokens.max(1);
        self
    }

    pub fn model(&self) -> &str {
        &self.model
    }
}

/// How many tokens a reply took. None where the provider has not said, which is
/// not the same as none.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Usage {
    /// Neither read from a cache nor written to one.
    pub input_tokens: Option<u64>,
    pub cache_read_tokens: Option<u64>,
    pub cache_write_tokens: Option<u64>,
    /// Thinking included.
    pub output_tokens: Option<u64>,
    /// The provider was held to one region, which can cost more.
    pub regional: bool,
}

impl Usage {
    /// The whole prompt. No prompt is empty, so a provider that reports nothing
    /// for it has not reported it.
    pub fn prompt_tokens(&self) -> Option<u64> {
        let total = self
            .input_tokens?
            .saturating_add(self.cache_read_tokens?)
            .saturating_add(self.cache_write_tokens?);
        (total > 0).then_some(total)
    }
}

/// Why a reply ended.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StopReason {
    /// The model was done.
    EndTurn,
    /// It reached the longest reply asked for. With a model that thinks first,
    /// the text can be short or missing.
    MaxTokens,
    /// It reached the end of what it can read and write.
    ContextWindow,
    /// The model or the provider declined.
    Refusal,
    /// It waits for what it asked for. See [`Chunk::Asks`].
    ToolUse,
    Other,
}

/// A piece of a reply, in the order it arrives. [`Chunk::Done`] or
/// [`Chunk::Error`] is always the last one.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Chunk {
    Text(String),
    /// What is known of the usage so far. A later one replaces it.
    Usage(Usage),
    /// What the model wants before it goes on. Comes once and only when the
    /// answer is complete, right before it is done with
    /// [`StopReason::ToolUse`]. The text before it was for the way there.
    Asks(Asked),
    Done(StopReason),
    Error(ProviderError),
}

/// Why a provider gave no reply, or no complete one.
///
/// An error can be logged and shown. So it holds nothing a provider sent except
/// the status and the time to wait: a provider's own message can quote the
/// request, with the conversation and the key in it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ProviderError {
    /// Too many requests. `retry_after` is what the provider asked for.
    RateLimited { retry_after: Option<Duration> },
    /// The provider has too much to do.
    Overloaded { retry_after: Option<Duration> },
    /// The key was refused.
    Auth,
    /// The account is out of credit or over a limit of its own.
    Billing,
    /// The user's plan is used up, until then. None when the provider has not
    /// said until when. Asking again before that is in vain, so nothing does.
    PlanUsedUp { resets_at: Option<SystemTime> },
    /// The program that answers for the user's plan did not do what it has to.
    Plan(PlanFault),
    /// The user's ChatGPT plan gave no reply, or no complete one.
    ChatGpt(ChatGptFault),
    /// The conversation is longer than the model can read.
    ContextFull,
    /// The provider does not know the model, or not for this account.
    ModelNotFound,
    /// The request was refused for another reason.
    Rejected { status: u16 },
    /// The provider failed.
    Server { status: u16 },
    /// The provider sent us to another address, which is never followed.
    Redirected { status: u16 },
    /// No connection, so nothing was sent.
    Unreachable,
    /// The connection broke after the request was sent.
    Interrupted,
    /// Nothing arrived for too long after the request was sent.
    TimedOut,
    /// The answer made no sense.
    BadResponse,
    /// The key holds characters that no key has.
    BadKey,
}

/// What was wrong with the program that answers for a plan. The user can do
/// something about each of them, and nobody can do anything else until then.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PlanFault {
    /// It could not be started.
    NotStarted,
    /// It is another file each time that Goober looks.
    KeepsChanging,
    /// Its sign-in is not there any more, or is not accepted.
    SignedOut,
    /// A key pays and not the plan. It had read nothing by then.
    PaysByKey,
    /// The same, and it had the conversation. So a key may have paid for it.
    PaidByKey,
    /// It had tools, servers or hooks, though it was told to have none.
    NotClean,
    /// It ended before it read anything, and the settings of the user's organization
    /// don't allow how Goober starts it.
    NotAllowed,
    /// It ended before it read anything. So it does not take what Goober passes to
    /// it.
    Unfit,
    /// It asks for Goober's tools in another way than the one that Goober knows. By
    /// then it can have had the conversation.
    Strange,
    /// The model has asked for something in words that are none. The program tells it so
    /// by itself and lets it try again, without asking Goober.
    Garbled,
}

impl PlanFault {
    pub const ALL: [Self; 10] = [
        Self::NotStarted,
        Self::KeepsChanging,
        Self::SignedOut,
        Self::PaysByKey,
        Self::PaidByKey,
        Self::NotClean,
        Self::NotAllowed,
        Self::Unfit,
        Self::Strange,
        Self::Garbled,
    ];

    /// Stable machine-readable code. A question to the user has the same one.
    pub fn code(self) -> &'static str {
        match self {
            Self::NotStarted => "plan_tool_silent",
            Self::KeepsChanging => "plan_tool_not_safe",
            Self::SignedOut => "plan_signed_out",
            Self::PaysByKey => "plan_pays_by_key",
            Self::PaidByKey => "plan_paid_by_key",
            Self::NotClean => "plan_tool_not_clean",
            Self::NotAllowed => "plan_tool_not_allowed",
            // For the user it is the same: another version of the program is needed.
            Self::Unfit | Self::Strange => "plan_tool_unfit",
            // No other version helps. The next try can.
            Self::Garbled => "plan_call_unreadable",
        }
    }

    /// Whether it says that the program had not read the conversation, also when it
    /// comes after that was sent.
    pub(crate) fn is_unread(self) -> bool {
        matches!(self, Self::NotAllowed | Self::Unfit)
    }
}

/// What an error says about money.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Billed {
    No,
    /// The model may have worked, so the request may cost something.
    Maybe,
}

impl ProviderError {
    /// Stable machine-readable code.
    pub fn code(&self) -> &'static str {
        match self {
            Self::RateLimited { .. } => "rate_limited",
            Self::Overloaded { .. } => "overloaded",
            Self::Auth => "auth",
            Self::Billing => "billing",
            Self::PlanUsedUp { .. } => "plan_used_up",
            Self::Plan(fault) => fault.code(),
            Self::ChatGpt(fault) => fault.code(),
            Self::ContextFull => "context_full",
            Self::ModelNotFound => "model_not_found",
            Self::Rejected { .. } => "rejected",
            Self::Server { .. } => "provider_failed",
            Self::Redirected { .. } => "redirected",
            Self::Unreachable => "unreachable",
            Self::Interrupted => "interrupted",
            Self::TimedOut => "timed_out",
            Self::BadResponse => "bad_response",
            Self::BadKey => "bad_key",
        }
    }

    /// Only a clear refusal, or a request that never left, is free for sure.
    pub(crate) fn billed(&self) -> Billed {
        match self {
            Self::Plan(PlanFault::PaidByKey) => Billed::Maybe,
            // Those that come once the reply has begun count all the same.
            Self::Plan(_) => Billed::No,
            // Those say that the request was with OpenAI by then.
            Self::ChatGpt(
                ChatGptFault::Ended(_) | ChatGptFault::Failed | ChatGptFault::Incomplete,
            ) => Billed::Maybe,
            Self::ChatGpt(_) => Billed::No,
            Self::RateLimited { .. }
            | Self::Overloaded { .. }
            | Self::Auth
            | Self::Billing
            | Self::PlanUsedUp { .. }
            | Self::ContextFull
            | Self::ModelNotFound
            | Self::Rejected { .. }
            | Self::Redirected { .. }
            | Self::Unreachable
            | Self::BadKey => Billed::No,
            Self::Server { .. } | Self::Interrupted | Self::TimedOut | Self::BadResponse => {
                Billed::Maybe
            }
        }
    }
}

impl fmt::Display for ProviderError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.code())?;
        match self {
            Self::RateLimited { retry_after } | Self::Overloaded { retry_after } => retry_after
                .map_or(Ok(()), |wait| {
                    write!(f, ": retry after {}s", wait.as_secs())
                }),
            Self::Rejected { status } | Self::Server { status } | Self::Redirected { status } => {
                write!(f, ": status {status}")
            }
            _ => Ok(()),
        }
    }
}

impl std::error::Error for ProviderError {}

pub type BoxFuture<'a, T> = Pin<Box<dyn Future<Output = T> + Send + 'a>>;

/// A company's chat API.
///
/// Use [`Call`](crate::call::Call) to send a request, which keeps to the
/// spending limits. This trait alone does not.
pub trait ChatProvider: Send + Sync {
    fn id(&self) -> ProviderId;

    /// Sends the request and returns once the reply begins.
    ///
    /// Tries again up to two times, but only after an answer or a failure that
    /// cannot have cost anything. So of all the requests this sends, at most
    /// one is paid for. Once a reply has begun nothing is sent again.
    ///
    /// Dropping the future or the stream closes the connection.
    fn stream<'a>(
        &'a self,
        request: &ProviderRequest,
        key: &'a Secret,
    ) -> BoxFuture<'a, Result<ChatStream, ProviderError>>;

    /// Whether this has all of the reply so far and waits for what the last round has
    /// brought. Only a program does that. The request goes to this very one then, and
    /// to no other. If not, the next one gets everything from the start.
    fn waits_for(&self, _request: &ProviderRequest) -> bool {
        false
    }

    /// Reads on while it waits. Returns only when it does not wait any more although
    /// nobody has let it go on. It is ended then, and so is the reply. One that had to
    /// wait for too long is only ended: this never returns then, and [`waits_for`] says
    /// no.
    ///
    /// Nothing is lost when the future is dropped before it is ready.
    ///
    /// [`waits_for`]: Self::waits_for
    fn strays(&self) -> BoxFuture<'_, Strayed> {
        Box::pin(std::future::pending())
    }
}

/// What came of something that was to wait and did not.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Strayed {
    /// How the reply ends for that.
    pub error: ProviderError,
    /// Requests that it can have made by itself.
    pub further: u64,
    /// Whether it is known that a plan has paid for those.
    pub on_plan: bool,
}

/// A reply as it arrives.
pub struct ChatStream(Source);

enum Source {
    Http(Box<http::HttpStream>),
    Program(Box<claude_plan::PlanStream>),
    SignedIn(Box<chatgpt::PlanStream>),
    #[cfg(any(test, feature = "fake-provider"))]
    Fake(fake::FakeStream),
}

impl ChatStream {
    /// None after [`Chunk::Done`] or [`Chunk::Error`]. Nothing is lost when the
    /// future is dropped before it is ready.
    pub async fn next(&mut self) -> Option<Chunk> {
        match &mut self.0 {
            Source::Http(stream) => stream.next().await,
            Source::Program(stream) => stream.next().await,
            Source::SignedIn(stream) => stream.next().await,
            #[cfg(any(test, feature = "fake-provider"))]
            Source::Fake(stream) => stream.next().await,
        }
    }

    /// For a provider that a plan pays for: whether it is known that the plan has
    /// paid for this one. Asked when nobody wants more of it, at its end or before.
    pub(crate) fn on_plan(&mut self) -> bool {
        match &mut self.0 {
            // None of those that answer like this has a plan.
            Source::Http(_) => false,
            Source::Program(stream) => stream.on_plan(),
            Source::SignedIn(stream) => stream.on_plan(),
            #[cfg(any(test, feature = "fake-provider"))]
            Source::Fake(stream) => stream.on_plan,
        }
    }

    /// Whether a model may have begun on this one, whatever became of it. Beside what
    /// the chunks show: they have no word of what a model only thinks.
    pub(crate) fn may_have_begun(&self) -> bool {
        match &self.0 {
            Source::Http(stream) => stream.may_have_begun(),
            Source::SignedIn(stream) => stream.may_have_begun(),
            Source::Program(stream) => stream.may_have_begun(),
            #[cfg(any(test, feature = "fake-provider"))]
            Source::Fake(_) => false,
        }
    }

    /// Requests that whoever answers can have made by itself, beyond this one. Asked
    /// after [`on_plan`](Self::on_plan), which takes in what is left.
    pub(crate) fn further(&self) -> u64 {
        match &self.0 {
            Source::Program(stream) => stream.further(),
            _ => 0,
        }
    }
}

impl fmt::Debug for ChatStream {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("ChatStream")
    }
}
