//! OpenAI's Chat Completions API, and Fireworks, which takes the same requests.

use std::collections::VecDeque;

use goober_secrets::Secret;
use serde::Serialize;
use serde_json::Value;

use super::http::{Decoder, Http, HttpStream, SetupError, in_stream, in_stream_of_a_proxy};
use super::{
    BoxFuture, ChatProvider, ChatStream, Chunk, Marks, ProviderError, ProviderId, ProviderRequest,
    Source, StopReason, Usage,
};
use crate::context::Role;
use crate::rounds::{Gathering, Refused, Round, Step, Thinking};
use crate::tools::{self, Tool};

/// Talks to OpenAI, at an address that cannot be changed.
///
/// ```compile_fail,E0599
/// let address = std::net::SocketAddr::from(([127, 0, 0, 1], 80));
/// let provider = goober_chat::provider::OpenAi::stub(address);
/// ```
pub struct OpenAi(Http);

impl OpenAi {
    pub fn new() -> Result<Self, SetupError> {
        Http::new(ProviderId::OpenAi).map(Self)
    }

    #[cfg(test)]
    pub(crate) fn stub(address: std::net::SocketAddr) -> Self {
        Self(Http::stub(ProviderId::OpenAi, address))
    }
}

/// Talks to Fireworks, at an address that cannot be changed.
///
/// ```compile_fail,E0599
/// let address = std::net::SocketAddr::from(([127, 0, 0, 1], 80));
/// let provider = goober_chat::provider::Fireworks::stub(address);
/// ```
pub struct Fireworks(Http);

impl Fireworks {
    pub fn new() -> Result<Self, SetupError> {
        Http::new(ProviderId::Fireworks).map(Self)
    }

    #[cfg(test)]
    pub(crate) fn stub(address: std::net::SocketAddr) -> Self {
        Self(Http::stub(ProviderId::Fireworks, address))
    }
}

impl ChatProvider for OpenAi {
    fn id(&self) -> ProviderId {
        self.0.id()
    }

    fn stream<'a>(
        &'a self,
        request: &ProviderRequest,
        key: &'a Secret,
    ) -> BoxFuture<'a, Result<ChatStream, ProviderError>> {
        stream(&self.0, request, key)
    }
}

impl ChatProvider for Fireworks {
    fn id(&self) -> ProviderId {
        self.0.id()
    }

    fn stream<'a>(
        &'a self,
        request: &ProviderRequest,
        key: &'a Secret,
    ) -> BoxFuture<'a, Result<ChatStream, ProviderError>> {
        stream(&self.0, request, key)
    }
}

pub(super) fn stream<'a>(
    http: &'a Http,
    request: &ProviderRequest,
    key: &'a Secret,
) -> BoxFuture<'a, Result<ChatStream, ProviderError>> {
    let body = body(http.id(), request);
    let events = Box::new(Events::new(http.id(), request));
    Box::pin(async move {
        let begun = http.send(body, key).await?;
        let stream = HttpStream::new(begun, events);
        Ok(ChatStream(Source::Http(Box::new(stream))))
    })
}

#[derive(Serialize)]
struct Body<'a> {
    model: &'a str,
    /// Fireworks takes this name as well. Thinking counts towards it.
    max_completion_tokens: u32,
    stream: bool,
    stream_options: StreamOptions,
    /// Prices are for the standard tier. Left to itself, a project can be
    /// served from another.
    service_tier: &'static str,
    /// OpenAI keeps conversations for later use if a project is set that way.
    #[serde(skip_serializing_if = "Option::is_none")]
    store: Option<bool>,
    #[serde(flatten)]
    tools: Tools,
    messages: Vec<Message<'a>>,
}

#[derive(Serialize)]
struct StreamOptions {
    include_usage: bool,
}

/// Nothing at all for an agent without tools.
#[derive(Serialize)]
struct Tools {
    #[serde(skip_serializing_if = "Option::is_none")]
    tools: Option<Vec<Definition>>,
    /// Only sent to forbid them. Otherwise the model decides.
    #[serde(skip_serializing_if = "Option::is_none")]
    tool_choice: Option<&'static str>,
}

#[derive(Serialize)]
struct Definition {
    /// The only kind that runs here and not at the provider.
    r#type: &'static str,
    function: Function,
}

#[derive(Serialize)]
struct Function {
    name: &'static str,
    description: &'static str,
    parameters: Value,
}

#[derive(Serialize)]
#[serde(untagged)]
enum Message<'a> {
    Text {
        role: &'static str,
        content: &'a str,
    },
    /// The same with a mark, which only a part of a message can have.
    Marked {
        role: &'static str,
        content: [Part<'a>; 1],
    },
    /// What an agent wrote before it waited for a tool.
    Asks {
        role: &'static str,
        content: Option<String>,
        /// What it thought, for models that want it back.
        #[serde(skip_serializing_if = "Option::is_none")]
        reasoning_content: Option<&'a str>,
        /// The same in Anthropic's form, which only a proxy has here.
        #[serde(skip_serializing_if = "Vec::is_empty")]
        thinking_blocks: Vec<ThinkingBlock<'a>>,
        tool_calls: Vec<ToolCall<'a>>,
    },
    Answer {
        role: &'static str,
        tool_call_id: &'a str,
        content: &'a str,
        /// Here LiteLLM looks for it beside the text, and gives it to the result.
        #[serde(skip_serializing_if = "Option::is_none")]
        cache_control: Option<CacheControl>,
    },
}

#[derive(Serialize)]
struct Part<'a> {
    r#type: &'static str,
    text: &'a str,
    cache_control: CacheControl,
}

/// A mark: cache up to here. Without a time it is five minutes for Anthropic, and
/// each use begins them again. Not every place where a proxy finds these models
/// takes another time.
#[derive(Serialize)]
struct CacheControl {
    r#type: &'static str,
}

const FIVE_MINUTES: CacheControl = CacheControl {
    r#type: "ephemeral",
};

#[derive(Serialize)]
#[serde(untagged)]
enum ThinkingBlock<'a> {
    Signed {
        r#type: &'static str,
        thinking: &'a str,
        signature: &'a str,
    },
    Hidden {
        r#type: &'static str,
        data: &'a str,
    },
}

#[derive(Serialize)]
struct ToolCall<'a> {
    id: &'a str,
    r#type: &'static str,
    function: Called,
}

#[derive(Serialize)]
struct Called {
    name: &'static str,
    /// JSON in a text.
    arguments: String,
}

/// What a proxy gets. Only fields that LiteLLM takes for every model: it refuses
/// a request with one that the company behind the model does not know. So the
/// longest reply has its old name, and there is nothing about tiers or storing.
/// `docs.litellm.ai/docs/completion/input` has the list. Tools are the exception,
/// and marks for a model that is known to be Anthropic's. A request that is refused
/// for them goes out once more without.
#[derive(Serialize)]
struct ProxyBody<'a> {
    model: &'a str,
    max_tokens: u32,
    stream: bool,
    stream_options: StreamOptions,
    #[serde(flatten)]
    tools: Tools,
    messages: Vec<Message<'a>>,
}

impl Tools {
    fn of(request: &ProviderRequest) -> Self {
        let definition = |(name, description, parameters)| Definition {
            r#type: "function",
            function: Function {
                name,
                description,
                parameters,
            },
        };
        let tools = request.tools;
        Self {
            tools: tools.map(|offer| offer.set.definitions().map(definition).collect()),
            tool_choice: request.is_last().then_some("none"),
        }
    }
}

impl<'a> Message<'a> {
    fn asks(round: &'a Round) -> Self {
        let mut text = String::new();
        let (mut reasoning_content, mut thinking_blocks) = (None, Vec::new());
        for step in round.steps() {
            match step {
                Step::Text(piece, _) => text.push_str(piece),
                Step::Thinking(Thinking::Plain(text)) => reasoning_content = Some(text.as_str()),
                Step::Thinking(Thinking::Signed { text, signature }) => {
                    thinking_blocks.push(ThinkingBlock::Signed {
                        r#type: "thinking",
                        thinking: text,
                        signature,
                    });
                }
                Step::Thinking(Thinking::Hidden(data)) => {
                    thinking_blocks.push(ThinkingBlock::Hidden {
                        r#type: "redacted_thinking",
                        data,
                    });
                }
                // The calls are below, and the other is of a format of its own.
                Step::Call(_) | Step::Thinking(Thinking::Named { .. }) => {}
            }
        }
        let tool_calls = round.calls().map(|(call, _)| ToolCall {
            id: &call.id,
            r#type: "function",
            function: Called {
                name: call.tool.name(),
                arguments: call.arguments().to_string(),
            },
        });
        Self::Asks {
            role: "assistant",
            content: (!text.is_empty()).then_some(text),
            reasoning_content,
            thinking_blocks,
            tool_calls: tool_calls.collect(),
        }
    }
}

pub(super) fn body(id: ProviderId, request: &ProviderRequest) -> Vec<u8> {
    let openai = id == ProviderId::OpenAi;
    let system = request.system.join("\n\n");
    let mut messages = Vec::with_capacity(request.blocks.len() + 1);
    if !system.is_empty() {
        messages.push(Message::Text {
            role: if openai { "developer" } else { "system" },
            content: &system,
        });
    }
    // Both companies cache by the longest common beginning without being told
    // where, and so do most of those behind a proxy. Anthropic has to be told.
    let marks = if id == ProviderId::LiteLlm && request.marked {
        request.marks()
    } else {
        Marks::default()
    };
    for (index, block) in request.blocks.iter().enumerate() {
        let role = match block.role {
            Role::User => "user",
            Role::Assistant => "assistant",
        };
        messages.push(if marks.blocks.contains(&index) {
            let part = Part {
                r#type: "text",
                text: &block.text,
                cache_control: FIVE_MINUTES,
            };
            Message::Marked {
                role,
                content: [part],
            }
        } else {
            Message::Text {
                role,
                content: &block.text,
            }
        });
    }
    for (index, round) in request.rounds.iter().enumerate() {
        messages.push(Message::asks(round));
        let mut answers = round.calls().peekable();
        while let Some((call, answer)) = answers.next() {
            let cached = answers.peek().is_none() && marks.rounds.contains(&index);
            messages.push(Message::Answer {
                role: "tool",
                tool_call_id: &call.id,
                content: &answer.text,
                cache_control: cached.then_some(FIVE_MINUTES),
            });
        }
    }
    let last = request.is_last().then(tools::last);
    messages.extend(last.as_deref().map(|content| Message::Text {
        role: "user",
        content,
    }));
    if id == ProviderId::LiteLlm {
        let body = ProxyBody {
            model: &request.model,
            max_tokens: request.max_tokens,
            stream: true,
            stream_options: StreamOptions {
                include_usage: true,
            },
            tools: Tools::of(request),
            messages,
        };
        return serde_json::to_vec(&body).unwrap_or_default();
    }
    let body = Body {
        model: &request.model,
        max_completion_tokens: request.max_tokens,
        stream: true,
        stream_options: StreamOptions {
            include_usage: true,
        },
        service_tier: "default",
        store: openai.then_some(false),
        tools: Tools::of(request),
        messages,
    };
    // Text and numbers in plain structs always have a JSON form.
    serde_json::to_vec(&body).unwrap_or_default()
}

/// The state of one reply.
struct Events {
    /// Something shows that the model is at work, or could be.
    may_have_begun: bool,
    proxy: bool,
    stop: Option<StopReason>,
    refused: bool,
    gathering: Gathering,
    /// The calls so far, by the number that each has in the stream. Of two with
    /// the same number the later one goes on.
    calls: Vec<(u64, usize)>,
}

impl Events {
    fn new(id: ProviderId, request: &ProviderRequest) -> Self {
        let proxy = id == ProviderId::LiteLlm;
        Self {
            may_have_begun: false,
            proxy,
            stop: None,
            refused: false,
            gathering: Gathering::for_request(request, !proxy),
            calls: Vec::new(),
        }
    }

    /// Look for a sign of the model, in every event and before anything else. A piece
    /// that only says whose turn it is can come from a proxy that has not asked anybody
    /// yet. Any other word in one is a sign, whatever it is called: each company has
    /// another name for what its model thinks.
    fn watch(&mut self, event: &Value) {
        let choices = event.get("choices").and_then(Value::as_array);
        self.may_have_begun |= choices.into_iter().flatten().any(|choice| {
            let delta = choice.get("delta").and_then(Value::as_object);
            let mut delta = delta.into_iter().flatten();
            delta.any(|(name, value)| name != "role" && says_something(value))
        });
        self.may_have_begun |= event.get("usage").is_some_and(says_something);
    }

    /// Everything of a piece that is not text.
    fn gather(&mut self, delta: &Value) -> Result<(), Refused> {
        let text = |name| delta.get(name).and_then(Value::as_str).unwrap_or_default();
        self.gathering.plain(text("reasoning_content"))?;
        // LiteLLM can have them in either place, or in both.
        let blocks = delta
            .get("thinking_blocks")
            .filter(|blocks| blocks.is_array())
            .or_else(|| delta.pointer("/provider_specific_fields/thinking_blocks"))
            .and_then(Value::as_array);
        for block in blocks.into_iter().flatten() {
            let text = |name| block.get(name).and_then(Value::as_str).unwrap_or_default();
            if text("type") == "redacted_thinking" {
                self.gathering.hidden(text("data"))?;
                continue;
            }
            self.gathering.signed(text("thinking"), text("signature"))?;
            // It comes last, so what follows is another one.
            if !text("signature").is_empty() {
                self.gathering.close();
            }
        }
        if delta.get("function_call").is_some_and(|it| !it.is_null()) {
            // How it was done before there could be several, for tools that were
            // offered in another way. So it is a call of none of these.
            self.gathering.call("")?;
        }
        let calls = delta.get("tool_calls").and_then(Value::as_array);
        calls.into_iter().flatten().try_for_each(|it| self.call(it))
    }

    /// A piece of a call. The first one has its name, and usually its id.
    fn call(&mut self, piece: &Value) -> Result<(), Refused> {
        let text = |pointer: &str| match piece.pointer(pointer) {
            None | Some(Value::Null) => Ok(""),
            Some(Value::String(text)) => Ok(text.as_str()),
            Some(_) => Err(Refused),
        };
        let (id, name) = (text("/id")?, text("/function/name")?);
        let arguments = text("/function/arguments")?;
        // Others run at the provider. And nothing can come after it said why it
        // ended.
        if !["", "function"].contains(&text("/type")?) || self.stop.is_some() {
            return Err(Refused);
        }
        let number = match (piece.get("index").and_then(Value::as_u64), self.proxy) {
            (Some(number), _) => number,
            (None, false) => return Err(Refused),
            // Without a number it is a new call if it has a name, and more of the
            // last one if not.
            (None, true) => match self.calls.last().copied() {
                None => 0,
                Some((last, at)) => {
                    let same = !id.is_empty() && self.gathering.id_of(at) == Some(id);
                    last.saturating_add(u64::from(!name.is_empty() && !same))
                }
            },
        };
        let known = self.calls.iter().rev().find(|(of, _)| *of == number);
        let at = match known.map(|(_, at)| *at) {
            Some(at) if !self.is_another(at, id, name)? => at,
            _ => {
                let at = self.gathering.call(name)?;
                self.calls.push((number, at));
                at
            }
        };
        if self.gathering.id_of(at).is_some_and(str::is_empty) && !id.is_empty() {
            self.gathering.id(at, id)?;
        }
        self.gathering.arguments(at, arguments)
    }

    /// Whether this begins a call although there is one with the same number. A
    /// piece can repeat the id and the name. Behind some proxies all calls have
    /// the number of the first one, and behind others each piece has a new id.
    fn is_another(&mut self, at: usize, id: &str, name: &str) -> Result<bool, Refused> {
        let differs = |new: &str, old: &str| !new.is_empty() && !old.is_empty() && new != old;
        let other_name = self.gathering.tool_of(at).map(Tool::name);
        let other_name = other_name.is_some_and(|old| differs(name, old));
        let other_id = differs(id, self.gathering.id_of(at).unwrap_or_default());
        match (other_name, other_id) {
            (false, false) => Ok(false),
            _ if !self.proxy => Err(Refused),
            (false, true) => Ok(!name.is_empty()),
            (true, true) => Ok(true),
            // Only without an id can it be one that was not numbered.
            (true, false) if id.is_empty() => Ok(true),
            (true, false) => Err(Refused),
        }
    }

    fn done(&mut self, reason: StopReason) -> Vec<Chunk> {
        self.gathering.complete_all();
        self.gathering.end(reason)
    }
}

/// Whether there is anything in it but empty texts, zeros and the like.
fn says_something(value: &Value) -> bool {
    match value {
        Value::Null | Value::Bool(false) => false,
        Value::Bool(true) => true,
        Value::Number(number) => number.as_f64() != Some(0.0),
        Value::String(text) => !text.is_empty(),
        Value::Array(list) => list.iter().any(says_something),
        Value::Object(fields) => fields.values().any(says_something),
    }
}

impl Decoder for Events {
    fn event(&mut self, event: &Value, out: &mut VecDeque<Chunk>) {
        self.watch(event);
        if event.get("error").is_some_and(|error| !error.is_null()) {
            out.push_back(Chunk::Error(if self.proxy {
                in_stream_of_a_proxy(event)
            } else {
                in_stream(event)
            }));
            return;
        }
        if let Some(choice) = event.pointer("/choices/0") {
            // A refusal comes in a field of its own, and is the reply then.
            for field in ["/delta/content", "/delta/refusal"] {
                if let Some(text) = choice.pointer(field).and_then(Value::as_str)
                    && !text.is_empty()
                {
                    self.refused |= field == "/delta/refusal";
                    if let Err(refused) = self.gathering.text(text) {
                        out.push_back(refused.into());
                        return;
                    }
                    out.push_back(Chunk::Text(text.to_owned()));
                }
            }
            let delta = choice.get("delta").unwrap_or(&Value::Null);
            if let Err(refused) = self.gather(delta) {
                out.push_back(refused.into());
                return;
            }
            if let Some(reason) = choice.get("finish_reason").and_then(Value::as_str) {
                self.stop = Some(match reason {
                    _ if self.refused => StopReason::Refusal,
                    "stop" => StopReason::EndTurn,
                    "length" => StopReason::MaxTokens,
                    "content_filter" => StopReason::Refusal,
                    "tool_calls" => StopReason::ToolUse,
                    _ => StopReason::Other,
                });
            }
        }
        if let Some(usage) = event.get("usage").filter(|usage| usage.is_object()) {
            out.push_back(Chunk::Usage(count(usage)));
        }
    }

    fn word(&mut self, event: &str, out: &mut VecDeque<Chunk>) -> bool {
        if event.trim() != "[DONE]" {
            return false;
        }
        let stop = self.stop.unwrap_or(StopReason::Other);
        out.extend(self.done(stop));
        true
    }

    fn end(&mut self, out: &mut VecDeque<Chunk>) {
        match self.stop {
            Some(stop) => out.extend(self.done(stop)),
            None => out.push_back(Chunk::Error(ProviderError::Interrupted)),
        }
    }

    fn may_have_begun(&self) -> bool {
        self.may_have_begun
    }
}

/// `prompt_tokens` is the whole prompt here, with the cached part in it.
fn count(usage: &Value) -> Usage {
    let at = |pointer: &str| usage.pointer(pointer).and_then(Value::as_u64);
    let Some(prompt) = at("/prompt_tokens") else {
        return Usage::default();
    };
    let read = at("/prompt_tokens_details/cached_tokens")
        .unwrap_or(0)
        .min(prompt);
    let written = at("/prompt_tokens_details/cache_write_tokens")
        // What LiteLLM calls it, for Anthropic's models only.
        .or_else(|| at("/cache_creation_input_tokens"))
        .unwrap_or(0)
        .min(prompt - read);
    Usage {
        input_tokens: Some(prompt - read - written),
        cache_read_tokens: Some(read),
        cache_write_tokens: Some(written),
        output_tokens: at("/completion_tokens"),
        regional: false,
    }
}

#[cfg(test)]
#[path = "compatible_tests.rs"]
mod tests;
