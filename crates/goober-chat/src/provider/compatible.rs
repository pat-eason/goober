//! OpenAI's Chat Completions API, and Fireworks, which takes the same requests.

use std::collections::VecDeque;

use goober_secrets::Secret;
use serde::Serialize;
use serde_json::Value;

use super::http::{Decoder, Http, HttpStream, SetupError, in_stream, in_stream_of_a_proxy};
use super::{
    BoxFuture, ChatProvider, ChatStream, Chunk, ProviderError, ProviderId, ProviderRequest, Source,
    StopReason, Usage,
};
use crate::context::Role;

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
        Box::pin(stream(&self.0, body(self.id(), request), key))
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
        Box::pin(stream(&self.0, body(self.id(), request), key))
    }
}

pub(super) async fn stream(
    http: &Http,
    body: Vec<u8>,
    key: &Secret,
) -> Result<ChatStream, ProviderError> {
    let begun = http.send(body, key).await?;
    let events = Events {
        proxy: http.id() == ProviderId::LiteLlm,
        ..Events::default()
    };
    let stream = HttpStream::new(begun, Box::new(events));
    Ok(ChatStream(Source::Http(Box::new(stream))))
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
    messages: Vec<Message<'a>>,
}

#[derive(Serialize)]
struct StreamOptions {
    include_usage: bool,
}

#[derive(Serialize)]
struct Message<'a> {
    role: &'static str,
    content: &'a str,
}

/// What a proxy gets. Only fields that LiteLLM takes for every model: it refuses
/// a request with one that the company behind the model does not know. So the
/// longest reply has its old name, and there is nothing about tiers or storing.
/// `docs.litellm.ai/docs/completion/input` has the list.
#[derive(Serialize)]
struct ProxyBody<'a> {
    model: &'a str,
    max_tokens: u32,
    stream: bool,
    stream_options: StreamOptions,
    messages: Vec<Message<'a>>,
}

pub(super) fn body(id: ProviderId, request: &ProviderRequest) -> Vec<u8> {
    let openai = id == ProviderId::OpenAi;
    let system = request.system.join("\n\n");
    let mut messages = Vec::with_capacity(request.blocks.len() + 1);
    if !system.is_empty() {
        messages.push(Message {
            role: if openai { "developer" } else { "system" },
            content: &system,
        });
    }
    // Both cache by the longest common beginning without being told where, so
    // the breakpoints are not used.
    messages.extend(request.blocks.iter().map(|block| Message {
        role: match block.role {
            Role::User => "user",
            Role::Assistant => "assistant",
        },
        content: &block.text,
    }));
    if id == ProviderId::LiteLlm {
        let body = ProxyBody {
            model: &request.model,
            max_tokens: request.max_tokens,
            stream: true,
            stream_options: StreamOptions {
                include_usage: true,
            },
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
        messages,
    };
    // Text and numbers in plain structs always have a JSON form.
    serde_json::to_vec(&body).unwrap_or_default()
}

/// The state of one reply.
#[derive(Default)]
struct Events {
    proxy: bool,
    stop: Option<StopReason>,
    refused: bool,
}

impl Decoder for Events {
    fn event(&mut self, event: &Value, out: &mut VecDeque<Chunk>) {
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
                    out.push_back(Chunk::Text(text.to_owned()));
                }
            }
            if let Some(reason) = choice.get("finish_reason").and_then(Value::as_str) {
                self.stop = Some(match reason {
                    _ if self.refused => StopReason::Refusal,
                    "stop" => StopReason::EndTurn,
                    "length" => StopReason::MaxTokens,
                    "content_filter" => StopReason::Refusal,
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
        out.push_back(Chunk::Done(self.stop.unwrap_or(StopReason::Other)));
        true
    }

    fn end(&mut self) -> Chunk {
        self.stop
            .map_or(Chunk::Error(ProviderError::Interrupted), Chunk::Done)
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
