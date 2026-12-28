//! What the program says, one line of JSON after the other.
//!
//! A line is one message, and nothing inside of a text is ever read as one. The
//! names of its fields are in the documentation of the program's own SDK, under
//! "Message types", and those about limits in the texts of version 2.1.358.
//!
//! What counts is short:
//! 1. The message `system` with the subtype `init` says how the program is set up.
//!    It has to come before any answer, and to say that no key pays and that there
//!    are no tools and no servers but those of Goober's. If it says which mode it is
//!    in, that has to be the one that Goober asked for.
//! 2. `stream_event` has the pieces of the answer. They are the only text, and the
//!    only calls. The whole answer comes once more in `assistant`, which is not added
//!    again. The program also writes such messages itself, for example that a limit is
//!    reached, and those are errors.
//! 3. `rate_limit_event` says how much is left of the plan, and who pays. What it
//!    leaves out nobody knows: that a request is allowed is no word about money.
//! 4. `result` is the last one. The reply is complete when that is a good one and
//!    the program then ends well.
//!
//! An answer that was cut because it is as long as one can be is the end by itself.
//! The program would ask its model to go on, whatever it was told about how many
//! answers it may ask for.
//!
//! An agent that has tools gets an answer for each round. One that asks for something
//! is the end of a request, as it is for every other provider, and the program waits
//! until [`Reading::goes_on`]. `control_request` is how it fetches what the calls have
//! brought: see `channel`. It can begin to while the model still writes the next call.
//!
//! Everything else that is not about a tool is skipped, so that a later version of
//! the program can say more than this one.

use std::collections::VecDeque;
use std::hash::{DefaultHasher, Hash, Hasher};
use std::time::{Duration, SystemTime};

use serde_json::{Value, json};

use super::channel::{self, Channel, Strange};
use super::writing::AT;
use super::{Ending, News};
use crate::provider::anthropic::Events;
use crate::provider::http::Decoder;
use crate::provider::{Chunk, PlanFault, ProviderError, ProviderRequest, StopReason};
use crate::rounds::{Asked, Round};

/// Moments below this are in seconds since 1970, and in milliseconds from there
/// on. In seconds it is a day in the year 5138.
const SECONDS_BELOW: u64 = 100_000_000_000;

/// The mode that Goober starts it in. It refuses every tool by itself that it was not
/// allowed by name. In another one it would ask somebody, or nobody at all.
const MODE: &str = "dontAsk";

pub(super) struct Reading {
    /// Reads the pieces of an answer.
    events: Events,
    /// The same as it was before the first one.
    fresh: ProviderRequest,
    /// Stands for the rounds that the program knows about.
    rounds: u64,
    /// What the last answer has asked for, until the program gets that.
    asked: Option<Asked>,
    /// None when the agent has no tools.
    channel: Option<Channel>,
    /// The call that is being written.
    call: Option<Written>,
    /// The model has asked for something, although it was told that this is over.
    is_uninvited: bool,
    /// The program has the conversation.
    is_told: bool,
    /// It has said how it is set up, and that was as it should be.
    is_checked: bool,
    answer: Answer,
    opening: Opening,
    /// What a message that the program wrote itself was about.
    trouble: Option<Trouble>,
    /// The plan has refused this, until then.
    refused: Option<Option<SystemTime>>,
    /// That was the end of it, and the model never began.
    is_turned_away: bool,
    /// The model has worked on it, whatever came of that.
    has_worked: bool,
    /// It is known that something beside the plan pays.
    on_credits: bool,
    /// It has said who pays, or that nothing is left.
    knows_limits: bool,
    has_result: bool,
    /// The answer has ended because it could be no longer.
    is_cut: bool,
    /// The answer asks for something in words that are no JSON.
    is_garbled: bool,
    /// The program has made another request that nobody let it make, or was about to.
    is_beyond: bool,
    chunks: VecDeque<Chunk>,
    news: Vec<News>,
}

/// The answer of the model's. There is one for each request.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Answer {
    NotBegun,
    Begun {
        has_text: bool,
    },
    /// It has asked for something, and the program waits.
    Asked,
    Done(StopReason),
}

/// What becomes of an event of the answer.
enum Asks {
    /// It goes on as it is.
    Nothing,
    /// Nothing goes on before the call is complete.
    Later,
    Instead(Vec<Value>),
}

/// What a model asks for, while it is written.
struct Written {
    /// Which piece of the answer it is.
    index: Option<u64>,
    /// How long the arguments can be.
    most: usize,
    arguments: String,
}

/// Two that differ are never taken for the same in one reply. It is for nothing else.
fn mark(rounds: &[Round]) -> u64 {
    let mut hasher = DefaultHasher::new();
    rounds.hash(&mut hasher);
    hasher.finish()
}

/// Kinds of errors, as the program calls them.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Trouble {
    SignIn,
    Billing,
    RateLimit,
    Overloaded,
    Model,
    Server,
    Request,
    /// The conversation is longer than the model reads. The program counts that by
    /// itself, and then it asks nobody. Or the company says so.
    TooLong,
    Unknown,
}

impl Trouble {
    /// The program has a code of its own for this one, and only that counts.
    fn is_too_long(message: &Value) -> bool {
        message.get("api_error").and_then(Value::as_str) == Some("prompt_too_long")
    }

    fn named(name: &str) -> Self {
        match name {
            "authentication_failed" | "oauth_org_not_allowed" | "account_on_hold" => Self::SignIn,
            "billing_error" => Self::Billing,
            "rate_limit" => Self::RateLimit,
            "overloaded" => Self::Overloaded,
            "model_not_found" => Self::Model,
            "server_error" => Self::Server,
            "invalid_request" => Self::Request,
            _ => Self::Unknown,
        }
    }

    fn of_status(status: u16) -> Self {
        match status {
            401 | 403 => Self::SignIn,
            402 => Self::Billing,
            429 => Self::RateLimit,
            529 => Self::Overloaded,
            500..=599 => Self::Server,
            400..=499 => Self::Request,
            _ => Self::Unknown,
        }
    }
}

impl Reading {
    pub(super) fn new(request: &ProviderRequest) -> Self {
        // Only whether it has tools matters for reading, and that takes no copy of
        // the conversation.
        let mut fresh = ProviderRequest::new(String::new(), Vec::new(), Vec::new(), Vec::new());
        fresh.tools = request.tools.filter(|offer| !offer.closed);
        Self {
            events: Events::new(&fresh),
            rounds: mark(&request.rounds),
            asked: None,
            channel: fresh.tools.map(|offer| Channel::new(offer.set)),
            fresh,
            call: None,
            is_uninvited: false,
            is_told: false,
            is_checked: false,
            answer: Answer::NotBegun,
            opening: Opening::new(request.me.as_deref()),
            trouble: None,
            refused: None,
            is_turned_away: false,
            has_worked: false,
            on_credits: false,
            knows_limits: false,
            has_result: false,
            is_cut: false,
            is_garbled: false,
            is_beyond: false,
            chunks: VecDeque::new(),
            news: Vec::new(),
        }
    }

    /// The program gets the conversation now.
    pub(super) fn told(&mut self) {
        self.is_told = true;
    }

    /// Whether this is the request before with one more round, for what the last answer
    /// has asked for. A program can't forget anything, so with a round that was cut
    /// down since then it is another one.
    pub(super) fn waits_for(&self, request: &ProviderRequest) -> bool {
        let Some((last, before)) = request.rounds.split_last() else {
            return false;
        };
        let asked = self.asked.as_ref();
        asked.is_some_and(|it| last.is_of(it)) && self.rounds == mark(before)
    }

    /// What the last answer asked for is done, and the program can have it. After that
    /// comes the next answer. Only for one that it [waits for](Self::waits_for).
    pub(super) fn goes_on(&mut self, request: &ProviderRequest) -> Result<(), ProviderError> {
        let (Some(channel), Answer::Asked) = (&mut self.channel, self.answer) else {
            return Err(ProviderError::Interrupted);
        };
        channel.answers(request)?;
        self.asked = None;
        self.rounds = mark(&request.rounds);
        self.fresh.tools = request.tools;
        self.opening = Opening::new(request.me.as_deref());
        self.answer = Answer::NotBegun;
        // Nothing has come of this one yet.
        self.has_worked = false;
        Ok(())
    }

    /// What the program gets now, beside the conversation.
    pub(super) fn lines(&mut self) -> Vec<String> {
        let channel = self.channel.as_mut();
        channel.map(Channel::lines).unwrap_or_default()
    }

    pub(super) fn is_checked(&self) -> bool {
        self.is_checked
    }

    /// As far as this one knows. Before the program has said how it is set up nobody
    /// does. One that the plan has refused can only have been paid for in another way,
    /// unless nothing was answered: then there was nothing to pay for.
    pub(super) fn is_paid_by_plan(&self) -> bool {
        self.is_checked && (self.refused.is_none() || self.is_turned_away)
    }

    /// Whether the model has worked on the request that is open now.
    pub(super) fn has_worked(&self) -> bool {
        self.has_worked
    }

    /// Whether it has said the last thing that matters.
    pub(super) fn has_result(&self) -> bool {
        self.has_result
    }

    /// Whether the reply is over though the program goes on.
    pub(super) fn is_cut(&self) -> bool {
        self.is_cut
    }

    /// Whether the program can have made another request than those it was let to.
    pub(super) fn is_beyond(&self) -> bool {
        self.is_beyond
    }

    /// Something was wrong with what it has said.
    pub(super) fn is_wrong(&mut self) {
        // Nobody had let it go on, so that can be of another request.
        self.is_beyond |= self.answer == Answer::Asked;
    }

    /// The other one is counted as one that somebody has asked for.
    pub(super) fn counts_as_asked(&mut self) {
        self.is_beyond = false;
    }

    /// Whether the program can begin: it knows which tools there are, or there are none.
    pub(super) fn knows_tools(&self) -> bool {
        self.channel.as_ref().is_none_or(Channel::has_told_tools)
    }

    pub(super) fn chunk(&mut self) -> Option<Chunk> {
        self.chunks.pop_front()
    }

    pub(super) fn news(&mut self) -> Vec<News> {
        std::mem::take(&mut self.news)
    }

    pub(super) fn line(&mut self, line: &[u8]) -> Result<(), ProviderError> {
        if line.iter().all(u8::is_ascii_whitespace) {
            return Ok(());
        }
        let message: Value =
            serde_json::from_slice(line).map_err(|_| ProviderError::BadResponse)?;
        let text = |name| {
            message
                .get(name)
                .and_then(Value::as_str)
                .unwrap_or_default()
        };
        let parent = message.get("parent_tool_use_id").filter(|it| !it.is_null());
        // It says every 30 seconds that a call still waits. It gives that sign of life an
        // id of its own then, and the call is what it belongs to.
        if text("type") == "tool_progress" {
            let call = parent.map_or(text("tool_use_id"), |it| it.as_str().unwrap_or_default());
            return match &self.channel {
                Some(channel) if channel.knows(call) => Ok(()),
                Some(_) => Err(Strange.into()),
                None => Err(ProviderError::BadResponse),
            };
        }
        // From an agent that the program would have started for a tool.
        if parent.is_some() {
            return Err(ProviderError::BadResponse);
        }
        match (text("type"), text("subtype")) {
            // It makes the conversation shorter, which takes requests of its own, and what
            // comes after that answers something else. It was told not to.
            ("system", about) if about.contains("compact") || text("status") == "compacting" => {
                self.is_beyond = true;
                Err(Strange.into())
            }
            ("system", "init") => self.is_set_up(&message),
            ("system", about) if about.starts_with("hook") => {
                Err(ProviderError::Plan(PlanFault::NotClean))
            }
            ("system", about) if about.starts_with("task") || about == "permission_denied" => {
                Err(ProviderError::BadResponse)
            }
            ("rate_limit_event", _) => {
                self.limits(message.get("rate_limit_info"));
                Ok(())
            }
            ("result", how) => self.result(&message, how),
            ("assistant", _) => self.whole(&message),
            ("stream_event", _) => {
                self.needs_check()?;
                self.piece(message.get("event").unwrap_or(&Value::Null))
            }
            (kind, _) => {
                let Some(channel) = &mut self.channel else {
                    // It has none, and nothing to ask Goober for.
                    let is_fine = !kind.contains("tool")
                        && kind != "control_request"
                        && !(kind == "user" && has_tool(&message));
                    return is_fine.then_some(()).ok_or(ProviderError::BadResponse);
                };
                match kind {
                    "control_request" => {
                        let may_call = match self.answer {
                            Answer::NotBegun => channel.has_answers(),
                            Answer::Begun { .. } | Answer::Asked => true,
                            Answer::Done(_) => false,
                        };
                        channel.asks(&message, may_call)?;
                    }
                    "control_response" => channel.is_answered(&message)?,
                    "user" if has_tool(&message) => channel.brings(&message)?,
                    _ if kind.contains("tool") || kind.starts_with("control") => {
                        return Err(Strange.into());
                    }
                    _ => {}
                }
                Ok(())
            }
        }
    }

    /// A line that came behind the one that has ended the reply. Only what it says
    /// about the plan counts, and nothing that is wrong with it.
    pub(super) fn line_after_the_end(&mut self, line: &[u8]) {
        let message = serde_json::from_slice::<Value>(line).unwrap_or_default();
        self.limits(message.get("rate_limit_info"));
    }

    /// Whether the reply is complete, now that the program has ended.
    pub(super) fn ended(&mut self, how: Ending) -> Result<(), ProviderError> {
        match (how, self.answer) {
            // Whatever it has said about itself. With a part of an answer it cannot be
            // true.
            (Ending::Unread { organization }, Answer::NotBegun) => {
                Err(ProviderError::Plan(match organization {
                    true => PlanFault::NotAllowed,
                    false => PlanFault::Unfit,
                }))
            }
            // With tools it has read a line of Goober's by then, and nothing that anybody
            // has written.
            _ if !self.is_told => Err(ProviderError::Plan(PlanFault::Unfit)),
            (Ending::Good, Answer::Done(reason)) if self.has_result => {
                self.chunks.push_back(Chunk::Done(reason));
                Ok(())
            }
            _ => Err(ProviderError::Interrupted),
        }
    }

    /// How the program is set up. What is missing is as bad as what is wrong. When it
    /// says so again, only the last time counts.
    fn is_set_up(&mut self, message: &Value) -> Result<(), ProviderError> {
        self.is_checked = false;
        if message.get("apiKeySource").and_then(Value::as_str) != Some("none") {
            return Err(self.key());
        }
        let list = |name| message.get(name).and_then(Value::as_array);
        let is_ours = match (list("tools"), list("mcp_servers")) {
            (Some(tools), Some(servers)) => match &self.channel {
                Some(channel) => channel.is_all(tools, servers),
                None => tools.is_empty() && servers.is_empty(),
            },
            _ => false,
        };
        // Not every version may say these two.
        let plugins = list("plugins").is_none_or(Vec::is_empty);
        let mode = message.get("permissionMode");
        let mode = mode.is_none_or(|it| it.as_str() == Some(MODE));
        if !(is_ours && plugins && mode) {
            return Err(ProviderError::Plan(PlanFault::NotClean));
        }
        self.is_checked = true;
        Ok(())
    }

    /// An answer without a word before it about how it is paid for.
    fn needs_check(&self) -> Result<(), ProviderError> {
        match self.is_checked {
            true => Ok(()),
            false => Err(self.key()),
        }
    }

    fn key(&self) -> ProviderError {
        ProviderError::Plan(match self.is_told {
            true => PlanFault::PaidByKey,
            false => PlanFault::PaysByKey,
        })
    }

    fn limits(&mut self, info: Option<&Value>) {
        let Some(info) = info else {
            return;
        };
        let is = |name| info.get(name).and_then(Value::as_bool);
        let credits = [is("isUsingOverage"), is("overageInUse")];
        // There is another one for when credits have usage again, which says nothing
        // about the plan.
        let resets_at = info.get("resetsAt").and_then(moment);
        let status = info.get("status").and_then(Value::as_str);
        // Before the status, which can say of either that all is well.
        let news = if credits.contains(&Some(true)) {
            self.on_credits = true;
            News::Credits { resets_at }
        } else if status == Some("rejected") {
            self.refused = Some(resets_at);
            News::UsedUp { resets_at }
        } else if status.is_some_and(|it| it.starts_with("allowed"))
            && credits.contains(&Some(false))
        {
            self.refused = None;
            self.on_credits = false;
            News::Fine
        } else {
            // That it is allowed does not say who pays.
            return;
        };
        self.knows_limits = true;
        self.news.push(news);
    }

    /// The model works on it. When the plan has refused this, something else pays.
    fn works(&mut self) {
        self.has_worked = true;
        if let Some(resets_at) = self.refused
            && !self.on_credits
        {
            self.on_credits = true;
            self.news.push(News::Credits { resets_at });
        }
    }

    /// One event of the answer, as the model's company sends it.
    fn piece(&mut self, event: &Value) -> Result<(), ProviderError> {
        let kind = event.get("type").and_then(Value::as_str);
        // Also when it should not begin now.
        if kind == Some("message_start") {
            self.works();
        }
        match (kind, self.answer) {
            (Some("message_start"), Answer::NotBegun | Answer::Begun { has_text: false }) => {
                // The second one is another try of the program's, after one that
                // brought nothing.
                self.events = Events::new(&self.fresh);
                self.answer = Answer::Begun { has_text: false };
                self.call = None;
                (self.is_uninvited, self.is_garbled) = (false, false);
                if let Some(channel) = &mut self.channel {
                    channel.begins()?;
                }
            }
            // A second answer, which takes a second request.
            (Some("message_start"), _) => {
                self.is_beyond = true;
                return Err(ProviderError::BadResponse);
            }
            (Some("ping"), _) => return Ok(()),
            (_, Answer::Begun { .. }) => {}
            _ => return Err(ProviderError::BadResponse),
        }
        let mut chunks = VecDeque::new();
        match self.asks(event)? {
            Asks::Nothing => self.events.event(event, &mut chunks),
            Asks::Later => {}
            Asks::Instead(events) => {
                for event in &events {
                    self.events.event(event, &mut chunks);
                }
            }
        }
        for chunk in chunks {
            match chunk {
                Chunk::Text(text) => {
                    self.answer = Answer::Begun { has_text: true };
                    let text = self.opening.next(&text);
                    self.add(text);
                }
                Chunk::Usage(_) => self.chunks.push_back(chunk),
                // The end of this request. The program waits for the next one.
                Chunk::Asks(asked) => {
                    if self.is_garbled {
                        // The program doesn't: it tells its model to try again.
                        self.is_beyond = true;
                        return Err(ProviderError::Plan(PlanFault::Garbled));
                    }
                    let text = self.opening.end();
                    self.add(text);
                    self.answer = Answer::Asked;
                    self.asked = Some(asked.clone());
                    self.chunks.push_back(Chunk::Asks(asked));
                }
                Chunk::Done(StopReason::ToolUse) if self.answer == Answer::Asked => {
                    self.chunks.push_back(chunk);
                }
                Chunk::Done(StopReason::ToolUse) => return Err(ProviderError::BadResponse),
                // Beside these two it is not the end of the reply: that is what the
                // program says it is.
                Chunk::Done(reason) => {
                    let text = self.opening.end();
                    self.add(text);
                    self.answer = Answer::Done(reason);
                    if matches!(reason, StopReason::MaxTokens | StopReason::ContextWindow) {
                        // Also with a call in it, which can be cut as well. The next
                        // request comes within milliseconds.
                        (self.is_cut, self.is_beyond) = (true, true);
                        self.is_answered();
                        self.chunks.push_back(chunk);
                    } else if self.is_uninvited {
                        // The program waits for something that it does not get. What
                        // the model has written beside that is its answer.
                        self.is_beyond |= self.is_garbled;
                        self.chunks.push_back(chunk);
                    } else if let Some(channel) = &self.channel {
                        channel.ends()?;
                    }
                }
                Chunk::Error(error) => return Err(self.on_a_plan(error)),
            }
        }
        Ok(())
    }

    /// What an event says about a call. What the model asks for has the program's names
    /// in it, and is written in pieces that mean something only together. So it goes on
    /// as Goober knows it, once all of it is there.
    fn asks(&mut self, event: &Value) -> Result<Asks, ProviderError> {
        let text = |at| {
            let text = event.pointer(at).and_then(Value::as_str);
            text.unwrap_or_default()
        };
        let index = event.get("index").and_then(Value::as_u64);
        let Some(channel) = &self.channel else {
            // It has none to ask for.
            let is_about_tools = ["/content_block/type", "/delta/stop_reason"]
                .iter()
                .any(|at| text(at).contains("tool"));
            return match is_about_tools {
                true => Err(ProviderError::BadResponse),
                false => Ok(Asks::Nothing),
            };
        };
        match text("/type") {
            "content_block_start" if text("/content_block/type") == "tool_use" => {
                let tool = channel.tool(text("/content_block/name"));
                let tool = tool.ok_or(ProviderError::BadResponse)?;
                if self.call.is_some() {
                    return Err(ProviderError::BadResponse);
                }
                self.is_uninvited |= self.fresh.tools.is_some_and(|offer| offer.closed);
                self.call = Some(Written {
                    index,
                    most: tool.argument_limit(),
                    arguments: String::new(),
                });
                let mut event = event.clone();
                event["content_block"]["name"] = json!(tool.name());
                Ok(Asks::Instead(vec![event]))
            }
            "content_block_delta" if text("/delta/type") == "input_json_delta" => {
                let call = self.call.as_mut().filter(|it| it.index == index);
                let call = call.ok_or(ProviderError::BadResponse)?;
                let piece = text("/delta/partial_json");
                if call.arguments.len() + piece.len() > call.most {
                    return Err(ProviderError::BadResponse);
                }
                call.arguments.push_str(piece);
                Ok(Asks::Later)
            }
            "content_block_stop" => {
                let Some(call) = self.call.take() else {
                    return Ok(Asks::Nothing);
                };
                if call.index != index {
                    return Err(ProviderError::BadResponse);
                }
                // One without a word asks for all that there is.
                let arguments = match serde_json::from_str(&call.arguments) {
                    Ok(it) => channel::plain(&it),
                    Err(_) => {
                        self.is_garbled |= !call.arguments.trim().is_empty();
                        call.arguments
                    }
                };
                let delta = json!({"type": "input_json_delta", "partial_json": arguments});
                let all = json!({"type": "content_block_delta", "index": index, "delta": delta});
                Ok(Asks::Instead(vec![all, event.clone()]))
            }
            _ => Ok(Asks::Nothing),
        }
    }

    fn add(&mut self, text: String) {
        if !text.is_empty() {
            self.chunks.push_back(Chunk::Text(text));
        }
    }

    /// The whole answer, or something that the program wrote in the place of one.
    /// No text is taken from here.
    fn whole(&mut self, message: &Value) -> Result<(), ProviderError> {
        self.limits(message.get("rate_limit_info"));
        let error = message.get("error").and_then(Value::as_str);
        let is_flagged = ["is_api_error_message", "isApiErrorMessage"]
            .iter()
            .any(|name| message.get(name).and_then(Value::as_bool) == Some(true));
        let model = message.pointer("/message/model").and_then(Value::as_str);
        if Trouble::is_too_long(message) {
            self.trouble = Some(Trouble::TooLong);
        } else if let Some(name) = error {
            self.trouble = Some(Trouble::named(name));
        } else if is_flagged || model == Some("<synthetic>") {
            self.trouble.get_or_insert(Trouble::Unknown);
        } else {
            self.needs_check()?;
            // It can come without any piece before it.
            if !self.has_worked {
                self.works();
            }
            if has_tool(message) && !self.asks_for_ours(message) {
                return Err(ProviderError::BadResponse);
            }
        }
        Ok(())
    }

    /// Whether all that a complete message asks for is one of the tools that there are.
    /// What the calls are is known from the pieces.
    fn asks_for_ours(&self, message: &Value) -> bool {
        let Some(channel) = &self.channel else {
            return false;
        };
        let blocks = message
            .pointer("/message/content")
            .and_then(Value::as_array);
        blocks.into_iter().flatten().all(|block| {
            let text = |name| block.get(name).and_then(Value::as_str).unwrap_or_default();
            match text("type") {
                "tool_use" => channel.tool(text("name")).is_some(),
                other => !other.contains("tool"),
            }
        })
    }

    fn result(&mut self, message: &Value, how: &str) -> Result<(), ProviderError> {
        self.limits(message.get("rate_limit_info"));
        let is_error = message.get("is_error").and_then(Value::as_bool) != Some(false);
        if is_error || how != "success" || self.trouble.is_some() {
            let error = self.why(message);
            if let ProviderError::PlanUsedUp { resets_at } = error {
                self.is_turned_away = !self.has_worked;
                if self.refused.is_none() {
                    self.news.push(News::UsedUp { resets_at });
                }
            }
            return Err(error);
        }
        self.needs_check()?;
        let Answer::Done(_) = self.answer else {
            return Err(ProviderError::BadResponse);
        };
        self.has_result = true;
        self.is_answered();
        Ok(())
    }

    /// All of it is there. Also when the plan has refused it only after the model had
    /// begun.
    fn is_answered(&mut self) {
        self.works();
        if !self.knows_limits {
            self.news.push(News::Answered);
        }
    }

    /// What went wrong, by the kind and the number that the program gives. Its
    /// words are not looked at.
    fn why(&self, message: &Value) -> ProviderError {
        let status = message.get("api_error_status").and_then(Value::as_u64);
        let status = status.and_then(|it| u16::try_from(it).ok());
        let too_long = Trouble::is_too_long(message).then_some(Trouble::TooLong);
        let trouble = too_long
            .or(self.trouble)
            .filter(|it| *it != Trouble::Unknown)
            .or(status.map(Trouble::of_status))
            .unwrap_or(Trouble::Unknown);
        let used_up = |resets_at| ProviderError::PlanUsedUp { resets_at };
        match trouble {
            Trouble::SignIn => ProviderError::Plan(PlanFault::SignedOut),
            Trouble::Billing => used_up(self.refused.flatten()),
            Trouble::RateLimit => match self.refused {
                Some(resets_at) => used_up(resets_at),
                None => ProviderError::RateLimited { retry_after: None },
            },
            Trouble::Overloaded => ProviderError::Overloaded { retry_after: None },
            Trouble::Model => ProviderError::ModelNotFound,
            Trouble::Server => ProviderError::Server {
                status: status.filter(|it| *it >= 500).unwrap_or(500),
            },
            Trouble::Request => ProviderError::Rejected {
                status: status.filter(|it| *it < 500).unwrap_or(400),
            },
            Trouble::TooLong => ProviderError::ContextFull,
            Trouble::Unknown => match self.refused {
                Some(resets_at) => used_up(resets_at),
                None => ProviderError::BadResponse,
            },
        }
    }

    /// The same error means something else when no key is there.
    fn on_a_plan(&self, error: ProviderError) -> ProviderError {
        match (error, self.refused) {
            (ProviderError::Auth, _) => ProviderError::Plan(PlanFault::SignedOut),
            (ProviderError::Billing, refused) => ProviderError::PlanUsedUp {
                resets_at: refused.flatten(),
            },
            (ProviderError::RateLimited { .. }, Some(resets_at)) => {
                ProviderError::PlanUsedUp { resets_at }
            }
            (other, _) => other,
        }
    }
}

/// Whether a complete message asks for a tool or has what one brought.
fn has_tool(message: &Value) -> bool {
    let content = message
        .pointer("/message/content")
        .and_then(Value::as_array);
    content.is_some_and(|blocks| {
        let kinds = blocks.iter().filter_map(|it| it.get("type")?.as_str());
        kinds.into_iter().any(|kind| kind.contains("tool"))
    })
}

/// A moment, in whichever of the two ways it is written.
fn moment(it: &Value) -> Option<SystemTime> {
    let number = it.as_u64().or_else(|| {
        let number = it.as_f64().filter(|it| (0.0..1e15).contains(it))?;
        // In range, and a part of a second does not matter.
        #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
        Some(number as u64)
    })?;
    let since = match number {
        0 => return None,
        it if it < SECONDS_BELOW => Duration::from_secs(it),
        it => Duration::from_millis(it),
    };
    SystemTime::UNIX_EPOCH.checked_add(since)
}

/// The beginning of the answer. An agent that sees its own messages with its tag
/// sometimes begins the next one with it, and the tag is no part of what it says.
/// So the first characters wait as long as they could be the tag.
struct Opening {
    /// None once it is known whether the answer begins with it.
    tag: Option<String>,
    held: String,
    /// It did, and nothing but blanks has come after it.
    is_blank: bool,
}

impl Opening {
    fn new(tag: Option<&str>) -> Self {
        Self {
            tag: tag.map(|it| it.trim_end().to_owned()),
            held: String::new(),
            is_blank: false,
        }
    }

    /// What can be passed on, with ordinary at signs in it. The agent was shown the
    /// other ones, and may write them itself.
    fn next(&mut self, piece: &str) -> String {
        let mut text = piece.replace(AT, "@");
        if let Some(tag) = &self.tag {
            self.held.push_str(&text);
            if tag.starts_with(&self.held) {
                return String::new();
            }
            text = std::mem::take(&mut self.held);
            if let Some(rest) = text.strip_prefix(tag.as_str()) {
                text = rest.to_owned();
                self.is_blank = true;
            }
            self.tag = None;
        }
        if self.is_blank {
            text = text.trim_start_matches(' ').to_owned();
            self.is_blank = text.is_empty();
        }
        text
    }

    /// The answer was shorter than that. All of the tag alone is no answer.
    fn end(&mut self) -> String {
        let held = std::mem::take(&mut self.held);
        let is_tag = self.tag.take().is_some_and(|tag| tag == held);
        if is_tag { String::new() } else { held }
    }
}
