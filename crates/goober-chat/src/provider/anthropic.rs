//! Anthropic's Messages API.

use std::collections::VecDeque;

use goober_secrets::Secret;
use serde::Serialize;
use serde_json::Value;

pub use super::http::SetupError;
use super::http::{Decoder, Http, HttpStream, in_stream};
use super::{
    BoxFuture, ChatProvider, ChatStream, Chunk, ProviderError, ProviderId, ProviderRequest, Source,
    StopReason, Usage,
};
use crate::context::Role;
use crate::rounds::{Gathering, Refused, Step, Thinking};
use crate::tools;

/// Talks to Anthropic, at an address that cannot be changed. The constructor
/// that this crate's own tests use for a server on the same machine does not
/// exist for anyone else:
///
/// ```compile_fail,E0599
/// let address = std::net::SocketAddr::from(([127, 0, 0, 1], 80));
/// let provider = goober_chat::provider::Anthropic::stub(address);
/// ```
pub struct Anthropic(Http);

impl Anthropic {
    pub fn new() -> Result<Self, SetupError> {
        Http::new(ProviderId::Anthropic).map(Self)
    }

    #[cfg(test)]
    pub(crate) fn stub(address: std::net::SocketAddr) -> Self {
        Self(Http::stub(ProviderId::Anthropic, address))
    }
}

impl ChatProvider for Anthropic {
    fn id(&self) -> ProviderId {
        self.0.id()
    }

    fn stream<'a>(
        &'a self,
        request: &ProviderRequest,
        key: &'a Secret,
    ) -> BoxFuture<'a, Result<ChatStream, ProviderError>> {
        let body = body(request);
        let decoder = Box::new(Events::new(request));
        Box::pin(async move {
            let response = self.0.send(body, key).await?;
            let stream = HttpStream::new(response, decoder);
            Ok(ChatStream(Source::Http(Box::new(stream))))
        })
    }
}

#[derive(Serialize)]
struct Body<'a> {
    model: &'a str,
    max_tokens: u32,
    stream: bool,
    /// Prices are for the standard tier. Left to itself, an account can be
    /// served from another.
    service_tier: &'static str,
    #[serde(skip_serializing_if = "Option::is_none")]
    tools: Option<Vec<Definition>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    tool_choice: Option<ToolChoice>,
    system: Vec<Text<'a>>,
    messages: Vec<Message<'a>>,
}

/// A tool of Goober's own. One that the provider would run has a `type`, and
/// there is no place for it.
#[derive(Serialize)]
struct Definition {
    name: &'static str,
    description: &'static str,
    input_schema: Value,
}

/// Only sent to forbid them. The provider's own choice is to leave it to the
/// model.
#[derive(Serialize)]
struct ToolChoice {
    r#type: &'static str,
}

#[derive(Serialize)]
struct Message<'a> {
    role: &'static str,
    content: Vec<Content<'a>>,
}

#[derive(Serialize)]
#[serde(untagged)]
enum Content<'a> {
    Text(Text<'a>),
    Thinking {
        r#type: &'static str,
        thinking: &'a str,
        signature: &'a str,
    },
    HiddenThinking {
        r#type: &'static str,
        data: &'a str,
    },
    ToolUse {
        r#type: &'static str,
        id: &'a str,
        name: &'static str,
        input: Value,
    },
    ToolResult {
        r#type: &'static str,
        tool_use_id: &'a str,
        content: &'a str,
        #[serde(skip_serializing_if = "std::ops::Not::not")]
        is_error: bool,
        #[serde(skip_serializing_if = "Option::is_none")]
        cache_control: Option<CacheControl>,
    },
}

#[derive(Serialize)]
struct Text<'a> {
    r#type: &'static str,
    text: &'a str,
    #[serde(skip_serializing_if = "Option::is_none")]
    cache_control: Option<CacheControl>,
}

/// Always one hour. People take longer than the other choice, five minutes, to
/// read and answer, and then the whole conversation would be paid for again.
#[derive(Serialize)]
struct CacheControl {
    r#type: &'static str,
    ttl: &'static str,
}

const ONE_HOUR: CacheControl = CacheControl {
    r#type: "ephemeral",
    ttl: "1h",
};

pub(super) fn body(request: &ProviderRequest) -> Vec<u8> {
    let text = |text, cached: bool| Text {
        r#type: "text",
        text,
        cache_control: cached.then_some(ONE_HOUR),
    };
    let marks = request.marks();
    let last = request.is_last().then(tools::last);
    let mut messages = Messages(Vec::new());
    for (index, block) in request.blocks.iter().enumerate() {
        let content = text(&block.text, marks.blocks.contains(&index));
        messages.add(block.role, Content::Text(content));
    }
    for (index, round) in request.rounds.iter().enumerate() {
        for content in round.steps().iter().filter_map(goes_back) {
            messages.add(Role::Assistant, content);
        }
        // All of them in the message right after the calls, and before any text.
        let mut answers = round.calls().peekable();
        while let Some((call, answer)) = answers.next() {
            let cached = answers.peek().is_none() && marks.rounds.contains(&index);
            let result = Content::ToolResult {
                r#type: "tool_result",
                tool_use_id: &call.id,
                content: &answer.text,
                is_error: answer.failed,
                cache_control: cached.then_some(ONE_HOUR),
            };
            messages.add(Role::User, result);
        }
    }
    if let Some(last) = &last {
        messages.add(Role::User, Content::Text(text(last, false)));
    }
    let messages = messages.0;
    let body = Body {
        model: &request.model,
        max_tokens: request.max_tokens,
        stream: true,
        service_tier: "standard_only",
        tools: request.tools.map(|offer| {
            let tools = offer.set.definitions();
            tools
                .map(|(name, description, input_schema)| Definition {
                    name,
                    description,
                    input_schema,
                })
                .collect()
        }),
        tool_choice: last.is_some().then_some(ToolChoice { r#type: "none" }),
        system: request
            .system
            .iter()
            .map(|part| text(part, false))
            .collect(),
        messages,
    };
    // Text and numbers in plain structs always have a JSON form.
    serde_json::to_vec(&body).unwrap_or_default()
}

/// What follows from the same side is part of the same message.
struct Messages<'a>(Vec<Message<'a>>);

impl<'a> Messages<'a> {
    fn add(&mut self, role: Role, content: Content<'a>) {
        let role = match role {
            Role::User => "user",
            Role::Assistant => "assistant",
        };
        match self.0.last_mut() {
            Some(message) if message.role == role => message.content.push(content),
            _ => self.0.push(Message {
                role,
                content: vec![content],
            }),
        }
    }
}

/// What the model wrote, block for block and in its order. A model that thinks
/// can only go on if its thinking comes back as it was.
fn goes_back(step: &Step) -> Option<Content<'_>> {
    Some(match step {
        Step::Text(text, _) => Content::Text(Text {
            r#type: "text",
            text,
            cache_control: None,
        }),
        Step::Thinking(Thinking::Signed { text, signature }) => Content::Thinking {
            r#type: "thinking",
            thinking: text,
            signature,
        },
        Step::Thinking(Thinking::Hidden(data)) => Content::HiddenThinking {
            r#type: "redacted_thinking",
            data,
        },
        // Of other formats, and never read here.
        Step::Thinking(Thinking::Plain(_) | Thinking::Named { .. }) => return None,
        Step::Call(call) => Content::ToolUse {
            r#type: "tool_use",
            id: &call.id,
            name: call.tool.name(),
            input: call.arguments(),
        },
    })
}

/// The state of one reply. The program that answers for a plan passes the same
/// events on.
pub(super) struct Events {
    /// The answer has begun, whatever is in it.
    may_have_begun: bool,
    usage: Usage,
    stop: Option<StopReason>,
    gathering: Gathering,
    /// The call that is being written: which block it is, and which call.
    call: Option<(Option<u64>, usize)>,
}

impl Events {
    pub(super) fn new(request: &ProviderRequest) -> Self {
        Self {
            may_have_begun: false,
            usage: Usage::default(),
            stop: None,
            gathering: Gathering::for_request(request, true),
            call: None,
        }
    }

    fn begins(&mut self, event: &Value) -> Result<(), Refused> {
        self.gathering.close();
        let block = |name| event.pointer(&format!("/content_block/{name}"));
        let text = |name| block(name).and_then(Value::as_str).unwrap_or_default();
        match text("type") {
            "thinking" => self.gathering.signed(text("thinking"), text("signature")),
            "redacted_thinking" => self.gathering.hidden(text("data")),
            // It had said why it ended.
            "tool_use" if self.stop.is_some() => Err(Refused),
            "tool_use" => {
                let at = self.gathering.call(text("name"))?;
                self.gathering.id(at, text("id"))?;
                self.call = Some((event.get("index").and_then(Value::as_u64), at));
                // Always empty: what it asks for comes in pieces.
                let input = block("input").and_then(Value::as_object);
                match input.is_none_or(serde_json::Map::is_empty) {
                    true => Ok(()),
                    false => Err(Refused),
                }
            }
            // Something that ran at the provider, or came back from it. Goober
            // asks for none of that.
            other if other.contains("tool") => Err(Refused),
            _ => Ok(()),
        }
    }

    fn goes_on(&mut self, event: &Value) -> Result<(), Refused> {
        let delta = |name| event.pointer(&format!("/delta/{name}"));
        let text = |name| delta(name).and_then(Value::as_str).unwrap_or_default();
        match text("type") {
            "thinking_delta" => self.gathering.signed(text("thinking"), ""),
            "signature_delta" => self.gathering.signed("", text("signature")),
            "input_json_delta" => {
                let index = event.get("index").and_then(Value::as_u64);
                match self.call {
                    Some((of, at)) if of == index => {
                        self.gathering.arguments(at, text("partial_json"))
                    }
                    _ => Err(Refused),
                }
            }
            _ => Ok(()),
        }
    }

    /// Counts are totals so far, and one that is left out has not changed.
    fn count(&mut self, usage: Option<&Value>, out: &mut VecDeque<Chunk>) {
        let Some(usage) = usage.filter(|usage| usage.is_object()) else {
            return;
        };
        let take = |field: &mut Option<u64>, name: &str| {
            if let Some(count) = usage.get(name).and_then(Value::as_u64) {
                *field = Some(count);
            }
        };
        take(&mut self.usage.input_tokens, "input_tokens");
        take(&mut self.usage.cache_read_tokens, "cache_read_input_tokens");
        take(
            &mut self.usage.cache_write_tokens,
            "cache_creation_input_tokens",
        );
        if usage.get("inference_geo").and_then(Value::as_str) == Some("us") {
            self.usage.regional = true;
        }
        // The first event has a count too, of the few tokens there are by then.
        // Only the one that comes with the end of the reply is the real one.
        if self.stop.is_some() {
            take(&mut self.usage.output_tokens, "output_tokens");
        }
        // Left out when there was no caching at all.
        if self.usage.input_tokens.is_some() {
            self.usage.cache_read_tokens.get_or_insert(0);
            self.usage.cache_write_tokens.get_or_insert(0);
        }
        out.push_back(Chunk::Usage(self.usage));
    }
}

impl Decoder for Events {
    fn event(&mut self, event: &Value, out: &mut VecDeque<Chunk>) {
        // Thinking comes in blocks and deltas of other types. It is not shown,
        // and kept only until the next request of the same reply.
        let kind = event.get("type").and_then(Value::as_str);
        self.may_have_begun |= !matches!(kind, Some("ping" | "error"));
        let (gathered, text) = match kind {
            Some("message_start") => {
                self.count(event.pointer("/message/usage"), out);
                return;
            }
            Some("content_block_start") => (self.begins(event), "/content_block/text"),
            Some("content_block_delta") => (self.goes_on(event), "/delta/text"),
            Some("content_block_stop") => {
                self.gathering.close();
                if let Some((_, at)) = self.call.take() {
                    self.gathering.complete(at);
                }
                return;
            }
            Some("message_delta") => {
                let reason = event.pointer("/delta/stop_reason").and_then(Value::as_str);
                if let Some(reason) = reason {
                    self.stop = Some(match reason {
                        "end_turn" | "stop_sequence" => StopReason::EndTurn,
                        "max_tokens" => StopReason::MaxTokens,
                        "model_context_window_exceeded" => StopReason::ContextWindow,
                        "refusal" => StopReason::Refusal,
                        "tool_use" => StopReason::ToolUse,
                        _ => StopReason::Other,
                    });
                }
                self.count(event.get("usage"), out);
                return;
            }
            Some("message_stop") => {
                out.extend(self.gathering.end(self.stop.unwrap_or(StopReason::Other)));
                return;
            }
            Some("error") => {
                out.push_back(Chunk::Error(in_stream(event)));
                return;
            }
            // Pings, and what may be added later.
            _ => return,
        };
        let text = event.pointer(text).and_then(Value::as_str);
        let text = text.unwrap_or_default();
        let gathered = gathered.and_then(|()| self.gathering.text(text));
        if let Err(refused) = gathered {
            out.push_back(refused.into());
        } else if !text.is_empty() {
            out.push_back(Chunk::Text(text.to_owned()));
        }
    }

    fn end(&mut self, out: &mut VecDeque<Chunk>) {
        match self.stop {
            Some(stop) => out.extend(self.gathering.end(stop)),
            None => out.push_back(Chunk::Error(ProviderError::Interrupted)),
        }
    }

    fn may_have_begun(&self) -> bool {
        self.may_have_begun
    }
}

#[cfg(test)]
#[path = "anthropic_tests.rs"]
mod tests;
