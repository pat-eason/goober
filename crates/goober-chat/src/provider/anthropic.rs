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
        Box::pin(async move {
            let response = self.0.send(body, key).await?;
            let decoder = Box::new(Events::default());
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
    system: Vec<Text<'a>>,
    messages: Vec<Message<'a>>,
}

#[derive(Serialize)]
struct Message<'a> {
    role: &'static str,
    content: Vec<Text<'a>>,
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
    let mut messages: Vec<Message<'_>> = Vec::new();
    for (index, block) in request.blocks.iter().enumerate() {
        let role = match block.role {
            Role::User => "user",
            Role::Assistant => "assistant",
        };
        let content = text(&block.text, request.breakpoints.contains(&index));
        match messages.last_mut() {
            Some(message) if message.role == role => message.content.push(content),
            _ => messages.push(Message {
                role,
                content: vec![content],
            }),
        }
    }
    let body = Body {
        model: &request.model,
        max_tokens: request.max_tokens,
        stream: true,
        service_tier: "standard_only",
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

/// The state of one reply.
#[derive(Default)]
struct Events {
    usage: Usage,
    stop: Option<StopReason>,
}

impl Events {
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
        let mut text = |pointer: &str| {
            if let Some(text) = event.pointer(pointer).and_then(Value::as_str)
                && !text.is_empty()
            {
                out.push_back(Chunk::Text(text.to_owned()));
            }
        };
        match event.get("type").and_then(Value::as_str) {
            Some("message_start") => self.count(event.pointer("/message/usage"), out),
            // Thinking comes in blocks and deltas of other types. It is neither
            // shown nor kept.
            Some("content_block_start") => text("/content_block/text"),
            Some("content_block_delta") => text("/delta/text"),
            Some("message_delta") => {
                let reason = event.pointer("/delta/stop_reason").and_then(Value::as_str);
                if let Some(reason) = reason {
                    self.stop = Some(match reason {
                        "end_turn" | "stop_sequence" => StopReason::EndTurn,
                        "max_tokens" => StopReason::MaxTokens,
                        "model_context_window_exceeded" => StopReason::ContextWindow,
                        "refusal" => StopReason::Refusal,
                        _ => StopReason::Other,
                    });
                }
                self.count(event.get("usage"), out);
            }
            Some("message_stop") => {
                out.push_back(Chunk::Done(self.stop.unwrap_or(StopReason::Other)));
            }
            Some("error") => out.push_back(Chunk::Error(in_stream(event))),
            // Pings, the ends of blocks, and what may be added later.
            _ => {}
        }
    }

    fn end(&mut self) -> Chunk {
        self.stop
            .map_or(Chunk::Error(ProviderError::Interrupted), Chunk::Done)
    }
}

#[cfg(test)]
#[path = "anthropic_tests.rs"]
mod tests;
