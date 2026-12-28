//! OpenAI's models on the user's ChatGPT plan, with the sign-in that Goober keeps.
//!
//! It is OpenAI's Responses API, at an address that cannot be changed. What its pages
//! say about it, and what they leave open, is in `docs/CHATGPT.md`. Everything about
//! it is in this file, so that nobody else notices when OpenAI changes or ends it.
//!
//! **Who pays is never known.** OpenAI takes a request from the plan or from credits
//! that the account has, and no answer says which. So nothing here claims that the
//! plan has paid, but for one case: the plan has turned a request away before there
//! was any sign of the model. See [`Events::on_plan`].
//!
//! **Nothing is sent twice**, but for one other token after a 401, which says that
//! OpenAI has done nothing. A request that is refused for its tools goes out once more
//! without them, see [`Reply`](crate::call::Reply).
//!
//! **The tools are Goober's**, in the one form that OpenAI takes here: in a namespace.
//! It has tools of its own that would run there. None of them is asked for, and a reply
//! with a sign of one ends.

use std::collections::VecDeque;
use std::future::{Future, poll_fn};
use std::pin::pin;
use std::sync::Arc;
use std::task::Poll;
use std::time::Duration;

use goober_secrets::Secret;
use serde::Serialize;
use serde_json::Value;

use super::http::{Cause, Decoder, Http, HttpStream, SetupError};
use super::{
    BoxFuture, ChatProvider, ChatStream, Chunk, ProviderError, ProviderId, ProviderRequest, Source,
    StopReason, Usage,
};
use crate::context::Role;
use crate::rounds::{Gathering, Phase, Refused, Round, Step, Thinking};
use crate::tools::{self, Tool};

/// Whoever keeps the user's sign-in, for one request. The token that the request
/// begins with comes with the request, like a key.
pub trait SignIn: Send + Sync {
    /// OpenAI has answered 401 to the last token. Gives another one to try once more,
    /// or the code of why there is none.
    fn refused(&self) -> BoxFuture<'_, Result<Secret, &'static str>>;

    /// Returns once the user has signed out, with the code for that. What runs has to
    /// end then.
    fn signed_out(&self) -> BoxFuture<'static, &'static str>;
}

/// Why OpenAI gives no reply on the user's plan, or no complete one. The user can do
/// something about most of them, and that is never to look for another way to pay.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ChatGptFault {
    /// There is no token that OpenAI takes, with the code of whoever keeps the
    /// sign-in. OpenAI has done nothing.
    NoToken(&'static str),
    /// The user has signed out after the request was sent, with the same kind of code.
    Ended(&'static str),
    /// OpenAI can't say just now whether there is usage left.
    UsageUnknown,
    /// Not with this account.
    NotEligible,
    /// Not in this app, or not with what the user has allowed at the sign-in.
    NotAllowed,
    /// Not with this model, or not with something else in the request.
    Unsupported,
    /// Refused for a reason that nobody here knows. OpenAI may have changed
    /// something, or ended all of it.
    Unavailable,
    /// It broke off with an error of its own.
    Failed,
    /// It stopped before the reply was complete.
    Incomplete,
}

impl ChatGptFault {
    /// Those that come from OpenAI.
    pub const OF_OPENAI: [Self; 7] = [
        Self::UsageUnknown,
        Self::NotEligible,
        Self::NotAllowed,
        Self::Unsupported,
        Self::Unavailable,
        Self::Failed,
        Self::Incomplete,
    ];

    /// Stable machine-readable code. A question to the user has the same one.
    pub fn code(self) -> &'static str {
        match self {
            Self::NoToken(code) | Self::Ended(code) => code,
            Self::UsageUnknown => "chatgpt_usage_unknown",
            Self::NotEligible => "chatgpt_not_eligible",
            Self::NotAllowed => "chatgpt_not_allowed",
            Self::Unsupported => "chatgpt_unsupported",
            Self::Unavailable => "chatgpt_unavailable",
            Self::Failed => "chatgpt_failed",
            Self::Incomplete => "chatgpt_incomplete",
        }
    }

    /// Whether every other request on the plan would hear the same, until the user
    /// has done something or some time has gone by.
    pub fn holds(self) -> bool {
        !matches!(self, Self::Failed | Self::Incomplete)
    }
}

/// OpenAI's address for plans. One for all requests.
// Only an engine that is built for tests can have another one, and the tests of the
// whole workspace are built together with such an engine. So this example counts
// where that feature is off, as in `cargo test -p goober-chat`.
#[cfg_attr(
    not(feature = "fake-provider"),
    doc = "
```compile_fail,E0599
let provider = goober_chat::provider::ChatGpt::stub(([127, 0, 0, 1], 80).into());
```"
)]
#[derive(Clone)]
pub struct ChatGpt(Arc<Http>);

impl ChatGpt {
    /// How many models of a list are taken.
    pub const MOST_MODELS: usize = 1_000;

    pub fn new() -> Result<Self, SetupError> {
        Http::new(ProviderId::ChatGpt).map(|http| Self(Arc::new(http)))
    }

    /// A server of a test on this machine in its place. An engine that is built for
    /// tests has this too: the sign-in is with such a server there as well.
    #[cfg(any(test, feature = "fake-provider"))]
    pub fn stub(address: std::net::SocketAddr) -> Self {
        Self(Arc::new(Http::chatgpt_on_this_mac(address)))
    }

    #[cfg(test)]
    fn at_most(self, time: Duration, bytes: usize) -> Self {
        let http = Arc::into_inner(self.0).expect("nobody else has it");
        Self(Arc::new(http.at_most(time, bytes)))
    }

    /// The way for one request, with the sign-in that it goes out with.
    pub fn signed_in<S: SignIn>(&self, sign_in: S) -> ChatGptPlan<S> {
        ChatGptPlan {
            http: Arc::clone(&self.0),
            sign_in,
        }
    }
}

/// The user's plan, for one request.
pub struct ChatGptPlan<S> {
    http: Arc<Http>,
    sign_in: S,
}

/// A model that OpenAI has for this account.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PlanModel {
    /// As OpenAI wrote it, so it can be anything.
    pub id: String,
    /// The same. None where there is none.
    pub name: Option<String>,
}

/// The models to choose from, in OpenAI's order.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct PlanModels {
    /// At most [`ChatGpt::MOST_MODELS`].
    pub models: Vec<PlanModel>,
    /// How many more there were, and entries without an id.
    pub left_out: usize,
}

impl<S: SignIn> ChatGptPlan<S> {
    /// Asks which models there are. It takes nothing from the plan.
    pub async fn models(&self, token: &Secret) -> Result<PlanModels, ProviderError> {
        let mut over = self.sign_in.signed_out();
        let asking = async {
            match self.http.list(token).await {
                Err(ProviderError::Auth) => {
                    let token = self.another().await?;
                    self.last(self.http.list(&token).await).await
                }
                first => first,
            }
        };
        let body = unless(&mut over, asking).await;
        list(&body.unwrap_or_else(|code| Err(ProviderError::ChatGpt(ChatGptFault::Ended(code))))?)
    }

    /// Another token after a 401.
    async fn another(&self) -> Result<Secret, ProviderError> {
        let no = |code| ProviderError::ChatGpt(ChatGptFault::NoToken(code));
        self.sign_in.refused().await.map_err(no)
    }

    /// What came of the second try. If that is a 401 too, the sign-in says what is
    /// wrong. There is no third one, also if it has yet another token.
    async fn last<T>(&self, got: Result<T, ProviderError>) -> Result<T, ProviderError> {
        match got {
            Err(ProviderError::Auth) => {
                self.another().await?;
                Err(ProviderError::ChatGpt(ChatGptFault::Unavailable))
            }
            got => got,
        }
    }
}

impl<S: SignIn> ChatProvider for ChatGptPlan<S> {
    fn id(&self) -> ProviderId {
        ProviderId::ChatGpt
    }

    /// `key` is the token. Nothing is tried again, but for a 401.
    fn stream<'a>(
        &'a self,
        request: &ProviderRequest,
        key: &'a Secret,
    ) -> BoxFuture<'a, Result<ChatStream, ProviderError>> {
        let body = body(request);
        let events = Box::new(Events::new(request));
        Box::pin(async move {
            let mut over = self.sign_in.signed_out();
            let asking = async {
                match self.http.send(body.clone(), key).await {
                    Err(ProviderError::Auth) => {
                        let token = self.another().await?;
                        self.last(self.http.send(body, &token).await).await
                    }
                    first => first,
                }
            };
            let begun = unless(&mut over, asking).await;
            let ended = |code| Err(ProviderError::ChatGpt(ChatGptFault::Ended(code)));
            let begun = begun.unwrap_or_else(ended)?;
            Ok(ChatStream(Source::SignedIn(Box::new(PlanStream {
                reply: HttpStream::new(begun, events),
                over,
                has_ended: false,
            }))))
        })
    }
}

/// What comes of `work`, or of `over` if that is first.
async fn unless<T>(
    over: &mut BoxFuture<'static, &'static str>,
    work: impl Future<Output = T>,
) -> Result<T, &'static str> {
    let mut work = pin!(work);
    poll_fn(|cx| {
        if let Poll::Ready(code) = over.as_mut().poll(cx) {
            return Poll::Ready(Err(code));
        }
        work.as_mut().poll(cx).map(Ok)
    })
    .await
}

/// A reply on its way in, for as long as the user is signed in.
pub(super) struct PlanStream {
    reply: HttpStream,
    over: BoxFuture<'static, &'static str>,
    has_ended: bool,
}

impl PlanStream {
    /// Nothing is lost when the future is dropped before it is ready.
    pub(super) async fn next(&mut self) -> Option<Chunk> {
        if self.has_ended {
            return None;
        }
        let chunk = match unless(&mut self.over, self.reply.next()).await {
            Ok(chunk) => chunk,
            Err(code) => Some(Chunk::Error(ProviderError::ChatGpt(ChatGptFault::Ended(
                code,
            )))),
        };
        self.has_ended = matches!(chunk, None | Some(Chunk::Done(_) | Chunk::Error(_)));
        chunk
    }

    pub(super) fn on_plan(&self) -> bool {
        self.reply.on_plan()
    }

    pub(super) fn may_have_begun(&self) -> bool {
        self.reply.may_have_begun()
    }
}

/// These and no other. Most of what else there is OpenAI refuses here.
#[derive(Serialize)]
struct Body<'a> {
    model: &'a str,
    /// OpenAI keeps answers for later use otherwise, and doesn't take that here.
    store: bool,
    stream: bool,
    /// What other APIs have as a system message.
    instructions: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    tools: Option<[Namespace; 1]>,
    /// Only sent to forbid them. Otherwise the model decides.
    #[serde(skip_serializing_if = "Option::is_none")]
    tool_choice: Option<&'static str>,
    /// The whole conversation, every time, and what the reply has so far.
    input: Vec<Item<'a>>,
}

/// Goober's tools, by a name that they are called with as well.
const NAMESPACE: &str = "goober";

/// OpenAI takes functions for a plan only like this.
#[derive(Serialize)]
struct Namespace {
    r#type: &'static str,
    name: &'static str,
    description: &'static str,
    tools: Vec<Function>,
}

#[derive(Serialize)]
struct Function {
    /// The only kind that runs here and not at OpenAI.
    r#type: &'static str,
    name: &'static str,
    description: &'static str,
    parameters: Value,
    /// OpenAI changes the parameters otherwise, so that none can be left out.
    strict: bool,
}

#[derive(Serialize)]
#[serde(untagged)]
enum Item<'a> {
    Text {
        role: &'static str,
        content: &'a str,
        #[serde(skip_serializing_if = "Option::is_none")]
        phase: Option<&'static str>,
    },
    /// What the model thought, which only OpenAI can read. It wants that back with the
    /// calls that came of it.
    Thought {
        r#type: &'static str,
        id: &'a str,
        /// Nobody has asked for one.
        summary: [(); 0],
        encrypted_content: &'a str,
    },
    Call {
        r#type: &'static str,
        call_id: &'a str,
        namespace: &'static str,
        name: &'static str,
        /// JSON in a text.
        arguments: String,
    },
    Answer {
        r#type: &'static str,
        call_id: &'a str,
        output: &'a str,
    },
}

impl<'a> Item<'a> {
    fn text(role: &'static str, content: &'a str) -> Self {
        Self::Text {
            role,
            content,
            phase: None,
        }
    }

    /// What the model wrote, in its order, and then what each call brought.
    fn of(round: &'a Round) -> impl Iterator<Item = Self> {
        let wrote = round.steps().iter().filter_map(|step| {
            Some(match step {
                Step::Text(text, phase) => Self::Text {
                    role: "assistant",
                    content: text,
                    phase: phase.map(Phase::as_str),
                },
                Step::Thinking(Thinking::Named { id, data }) => Self::Thought {
                    r#type: "reasoning",
                    id,
                    summary: [],
                    encrypted_content: data,
                },
                // Of other formats, and never read here.
                Step::Thinking(_) => return None,
                Step::Call(call) => Self::Call {
                    r#type: "function_call",
                    call_id: &call.id,
                    namespace: NAMESPACE,
                    name: call.tool.name(),
                    arguments: call.arguments().to_string(),
                },
            })
        });
        wrote.chain(round.calls().map(|(call, answer)| Self::Answer {
            r#type: "function_call_output",
            call_id: &call.id,
            output: &answer.text,
        }))
    }
}

fn body(request: &ProviderRequest) -> Vec<u8> {
    let told = request.is_last().then(tools::last);
    let conversation = request.blocks.iter().map(|block| {
        let role = match block.role {
            Role::User => "user",
            Role::Assistant => "assistant",
        };
        Item::text(role, &block.text)
    });
    let rounds = request.rounds.iter().flat_map(Item::of);
    let last = told.as_deref().map(|text| Item::text("user", text));
    let function = |(name, description, parameters)| Function {
        r#type: "function",
        name,
        description,
        parameters,
        strict: false,
    };
    let body = Body {
        model: &request.model,
        store: false,
        stream: true,
        instructions: request.system.join("\n\n"),
        tools: request.tools.map(|offer| {
            [Namespace {
                r#type: "namespace",
                name: NAMESPACE,
                description: "What the app that this conversation is in can do for you.",
                tools: offer.set.definitions().map(function).collect(),
            }]
        }),
        tool_choice: request.is_last().then_some("none"),
        input: conversation.chain(rounds).chain(last).collect(),
    };
    // Text and numbers in plain structs always have a JSON form.
    serde_json::to_vec(&body).unwrap_or_default()
}

/// The state of one reply.
struct Events {
    /// Something shows that the model is at work, or could be.
    may_have_begun: bool,
    /// OpenAI has said that there is no usage left for this.
    is_used_up: bool,
    has_refused: bool,
    /// The request had tools.
    has_tools: bool,
    gathering: Gathering,
    /// The call that is being written. They come one after the other.
    call: Option<usize>,
}

impl Events {
    fn new(request: &ProviderRequest) -> Self {
        Self {
            may_have_begun: false,
            is_used_up: false,
            has_refused: false,
            has_tools: request.tools.is_some(),
            gathering: Gathering::for_request(request, true),
            call: None,
        }
    }

    /// The beginning or the end of one part of the answer. At its end all of it is
    /// there once more, and only that is taken: what comes before can have less.
    fn item(&mut self, item: &Value, is_whole: bool) -> Result<(), Refused> {
        let text = |name| item.get(name).and_then(Value::as_str).unwrap_or_default();
        match (text("type"), is_whole) {
            ("message", false) => self.gathering.close(),
            ("message", true) => self.gathering.phase(Phase::of(text("phase"))),
            ("reasoning", false) => {}
            ("reasoning", true) => {
                let data = text("encrypted_content");
                self.gathering.named(text("id"), data)?;
            }
            ("function_call", _) if self.has_tools => {
                // One of another namespace is none of ours, whatever its name is.
                let is_ours = ["", NAMESPACE].contains(&text("namespace"));
                let name = if is_ours { text("name") } else { "" };
                if !is_whole {
                    // If there was another one, it stays without its end, and nothing
                    // comes of any of them.
                    self.call = Some(self.gathering.call(name)?);
                    return Ok(());
                }
                let at = self.call.take().ok_or(Refused)?;
                let begun = self.gathering.tool_of(at).map(Tool::name);
                if begun.is_some_and(|it| it != name) {
                    return Err(Refused);
                }
                self.gathering.id(at, text("call_id"))?;
                self.gathering.arguments(at, text("arguments"))?;
                if text("status") != "incomplete" {
                    self.gathering.complete(at);
                }
            }
            // A call by a model that was given no tools, or something that ran at
            // OpenAI. Nobody has asked for either.
            _ => return Err(Refused),
        }
        Ok(())
    }

    /// Look for a sign of the model, in every event and before anything else. What
    /// nobody here knows is one as well.
    fn watch(&mut self, kind: &str, event: &Value) {
        let says_nothing = matches!(
            kind,
            "response.created"
                | "response.queued"
                | "response.in_progress"
                | "response.failed"
                | "error"
        );
        let response = event.get("response").unwrap_or(&Value::Null);
        let has_none = |name: &str| response.get(name).is_none_or(is_nothing);
        self.may_have_begun |= !(says_nothing && has_none("output") && has_none("usage"));
    }

    fn fail(&mut self, error: &Value) -> Chunk {
        let error = in_stream(error);
        self.is_used_up |= matches!(error, ProviderError::PlanUsedUp { .. });
        Chunk::Error(error)
    }
}

/// Null, zero, or a list or an object with nothing else in it.
fn is_nothing(value: &Value) -> bool {
    match value {
        Value::Null => true,
        Value::Number(number) => number.as_u64() == Some(0),
        Value::Array(list) => list.is_empty(),
        Value::Object(fields) => fields.values().all(is_nothing),
        Value::Bool(_) | Value::String(_) => false,
    }
}

impl Decoder for Events {
    fn event(&mut self, event: &Value, out: &mut VecDeque<Chunk>) {
        let kind = event
            .get("type")
            .and_then(Value::as_str)
            .unwrap_or_default();
        self.watch(kind, event);
        let usage = || Some(Chunk::Usage(count(event.pointer("/response/usage")?)?));
        match kind {
            // Only pieces of an answer are text, and only if they are one.
            "response.output_text.delta" | "response.refusal.delta" => {
                let text = event
                    .get("delta")
                    .and_then(Value::as_str)
                    .unwrap_or_default();
                if text.is_empty() {
                    return;
                }
                self.has_refused |= kind == "response.refusal.delta";
                out.push_back(match self.gathering.text(text) {
                    Ok(()) => Chunk::Text(text.to_owned()),
                    Err(refused) => refused.into(),
                });
            }
            "response.output_item.added" | "response.output_item.done" => {
                let item = event.get("item").unwrap_or(&Value::Null);
                let is_whole = kind == "response.output_item.done";
                out.extend(self.item(item, is_whole).err().map(Chunk::from));
            }
            // The one end that is a success.
            "response.completed" => {
                out.extend(usage());
                out.extend(self.gathering.end(match self.has_refused {
                    true => StopReason::Refusal,
                    false => StopReason::EndTurn,
                }));
            }
            "response.incomplete" => {
                out.extend(usage());
                let fault = ChatGptFault::Incomplete;
                out.push_back(Chunk::Error(ProviderError::ChatGpt(fault)));
            }
            "response.failed" => {
                out.extend(usage());
                let error = event.pointer("/response/error").unwrap_or(&Value::Null);
                out.push_back(self.fail(error));
            }
            _ => match event.get("error").filter(|it| !it.is_null()) {
                Some(error) => out.push_back(self.fail(error)),
                None if kind == "error" => out.push_back(self.fail(event)),
                None => {}
            },
        }
    }

    /// Other streams of OpenAI's end like this. Here it is no end that says that all
    /// is well.
    fn word(&mut self, event: &str, out: &mut VecDeque<Chunk>) -> bool {
        // Nobody knows what else this is, so it can be a sign of anything.
        self.may_have_begun = true;
        let is_end = event.trim() == "[DONE]";
        if is_end {
            self.end(out);
        }
        is_end
    }

    fn end(&mut self, out: &mut VecDeque<Chunk>) {
        out.push_back(Chunk::Error(ProviderError::Interrupted));
    }

    fn may_have_begun(&self) -> bool {
        self.may_have_begun
    }

    /// It begins as not known. The plan has turned this away, and nothing in any event
    /// shows that the model had begun: that is all that is ever certain.
    fn on_plan(&self) -> bool {
        self.is_used_up && !self.may_have_begun
    }
}

/// The names are those of OpenAI's API. Its pages about plans don't say whether they
/// are there. None if the length of the prompt isn't told: then nothing is known.
fn count(usage: &Value) -> Option<Usage> {
    let at = |pointer: &str| usage.pointer(pointer).and_then(Value::as_u64);
    // The whole prompt, with the cached part in it.
    let prompt = at("/input_tokens")?;
    let read = at("/input_tokens_details/cached_tokens").unwrap_or(0);
    let read = read.min(prompt);
    Some(Usage {
        input_tokens: Some(prompt - read),
        cache_read_tokens: Some(read),
        cache_write_tokens: Some(0),
        output_tokens: at("/output_tokens"),
        regional: false,
    })
}

/// What a code of OpenAI's means, wherever it comes from. The codes are on its page
/// about errors.
fn by_code(error: &Value) -> Option<ProviderError> {
    let code = error.get("code").and_then(Value::as_str)?;
    Some(ProviderError::ChatGpt(match code {
        // No time is given for when there is some again, and this is not to say that
        // the whole plan is empty.
        "subscription_sharing_usage_limit_exceeded" => {
            return Some(ProviderError::PlanUsedUp { resets_at: None });
        }
        "subscription_sharing_usage_unavailable" | "subscription_sharing_user_unavailable" => {
            ChatGptFault::UsageUnknown
        }
        "subscription_sharing_user_not_eligible" => ChatGptFault::NotEligible,
        "subscription_sharing_route_not_supported" => ChatGptFault::NotAllowed,
        code if code.starts_with("chatpass_v2_") => ChatGptFault::NotAllowed,
        "subscription_sharing_unsupported_capability" => {
            let param = error.get("param").and_then(Value::as_str);
            let param = plain(param.unwrap_or_default());
            tracing::warn!(param, "a chatgpt plan does not take part of a request");
            ChatGptFault::Unsupported
        }
        "model_not_found" => return Some(ProviderError::ModelNotFound),
        _ => return None,
    }))
}

/// An answer other than a good one, before a reply begins.
pub(super) fn refusal(status: u16, retry_after: Option<Duration>, body: &Value) -> ProviderError {
    let error = body.get("error").unwrap_or(&Value::Null);
    if status == 401 {
        return ProviderError::Auth;
    }
    if let Some(error) = by_code(error) {
        return error;
    }
    match (status, Cause::of(body)) {
        (300..=399, _) => ProviderError::Redirected { status },
        (413, _) | (400..=499, Some(Cause::ContextFull)) => ProviderError::ContextFull,
        // By the name of what it doesn't take, which is `tools[0]` for example.
        (400, _) if text_of(error, "param").starts_with("tool") => {
            note_unknown(status, error);
            ProviderError::ChatGpt(ChatGptFault::Unsupported)
        }
        (408, _) => ProviderError::TimedOut,
        // Not when a code says that it is about money: waiting doesn't help then.
        (429, cause) if cause != Some(Cause::Billing) => ProviderError::RateLimited { retry_after },
        (503 | 529, _) => ProviderError::Overloaded { retry_after },
        (500..=599, _) => ProviderError::Server { status },
        _ => {
            note_unknown(status, error);
            ProviderError::ChatGpt(ChatGptFault::Unavailable)
        }
    }
}

/// An error inside of a reply that had begun. Nothing can be renewed by then.
fn in_stream(error: &Value) -> ProviderError {
    if let Some(error) = by_code(error) {
        return error;
    }
    let body = serde_json::json!({ "error": error });
    match Cause::of(&body) {
        Some(Cause::ContextFull) => ProviderError::ContextFull,
        Some(Cause::Overloaded) => ProviderError::Overloaded { retry_after: None },
        Some(Cause::RateLimited) => ProviderError::RateLimited { retry_after: None },
        _ => {
            note_unknown(200, error);
            ProviderError::ChatGpt(ChatGptFault::Failed)
        }
    }
}

fn text_of<'a>(error: &'a Value, name: &str) -> &'a str {
    error.get(name).and_then(Value::as_str).unwrap_or_default()
}

/// The one place where a word of OpenAI's own is kept, so that somebody can find out
/// what has changed. The user reads a sentence of ours.
fn note_unknown(status: u16, error: &Value) {
    let (code, param) = (
        plain(text_of(error, "code")),
        plain(text_of(error, "param")),
    );
    tracing::warn!(
        status,
        code,
        param,
        "chatgpt gave a reason that is not known"
    );
}

/// A code, if it can be nothing else. Anything longer or stranger could hold what
/// somebody wrote, or hide something from whoever reads the log.
fn plain(code: &str) -> &str {
    let is_fine = |it: u8| matches!(it, b'a'..=b'z' | b'0'..=b'9' | b'_' | b'.' | b'-');
    if (1..=64).contains(&code.len()) && code.bytes().all(is_fine) {
        code
    } else {
        "unknown"
    }
}

/// Reads `{"models": [{"slug", "display_name", "visibility"}]}`. That is all that
/// OpenAI's page says of it: there is no word about what else can be in there, about
/// other values of `visibility`, or about which one to start with.
fn list(body: &[u8]) -> Result<PlanModels, ProviderError> {
    let body: Value = serde_json::from_slice(body).map_err(|_| ProviderError::BadResponse)?;
    let all = body.get("models").and_then(Value::as_array);
    let all = all.ok_or(ProviderError::BadResponse)?;
    let mut found = PlanModels::default();
    for model in all {
        let text = |name| model.get(name).and_then(Value::as_str);
        // Those are not meant to be chosen.
        if model.is_object() && text("visibility") != Some("list") {
            continue;
        }
        match text("slug") {
            Some(id) if found.models.len() < ChatGpt::MOST_MODELS => {
                found.models.push(PlanModel {
                    id: id.to_owned(),
                    name: text("display_name").map(str::to_owned),
                });
            }
            _ => found.left_out += 1,
        }
    }
    Ok(found)
}

#[cfg(test)]
#[path = "chatgpt_tests.rs"]
mod tests;
