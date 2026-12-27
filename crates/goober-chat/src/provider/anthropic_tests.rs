use serde_json::json;

use super::*;
use crate::context::{Block, render};
use crate::provider::http::tests::{drain, key, text_of};
use crate::provider::{Answer, Stub};
use crate::testing::{AGENTS, agent, conversation, says, user, viewer};

fn sent(request: &ProviderRequest) -> Value {
    serde_json::from_slice(&body(request)).expect("JSON")
}

/// The messages without what moves from request to request, a block at a time.
fn blocks(body: &Value) -> Vec<(String, String)> {
    body["messages"]
        .as_array()
        .expect("messages")
        .iter()
        .flat_map(|message| {
            let role = message["role"].as_str().expect("a role").to_owned();
            message["content"]
                .as_array()
                .expect("blocks")
                .iter()
                .map(move |block| {
                    (
                        role.clone(),
                        block["text"].as_str().expect("text").to_owned(),
                    )
                })
        })
        .collect()
}

#[test]
fn anthropic_body() {
    let entries = [
        says(user(), "Hello."),
        says(agent("ana"), "Hello to you."),
        says(agent("ben"), "And me."),
        says(user(), "Yes."),
    ];
    let request = render(&viewer("ana"), &entries)
        .request("a-model")
        .max_tokens(99);
    let hour = json!({"type": "ephemeral", "ttl": "1h"});
    let mut body = sent(&request);
    let system = body["system"].take();
    assert_eq!(
        body,
        json!({
            "model": "a-model",
            "max_tokens": 99,
            "stream": true,
            "service_tier": "standard_only",
            "system": null,
            "messages": [
                {"role": "user", "content": [{"type": "text", "text": "[@pat]: Hello.\n"}]},
                {"role": "assistant", "content": [
                    {"type": "text", "text": "Hello to you.\n", "cache_control": hour},
                ]},
                {"role": "user", "content": [
                    {"type": "text", "text": "[@ben]: And me.\n"},
                    {"type": "text", "text": "[@pat]: Yes.\n", "cache_control": hour},
                ]},
            ],
        })
    );
    let system = system.as_array().expect("parts").clone();
    assert_eq!(
        system[0],
        json!({"type": "text", "text": viewer("ana").persona})
    );
    assert_eq!(system.len(), 4);
}

/// What goes to each company, to the byte. A request without tools is what it was
/// before there were any.
#[test]
fn requests_without_tools_golden() {
    let block = |role, text: &str| Block {
        role,
        text: text.to_owned(),
    };
    let system = ["You are ana.", "How to read this."].map(str::to_owned);
    let blocks = vec![
        block(Role::User, "[@pat]: \"Hello\".\n"),
        block(Role::Assistant, "Hello to you.\n"),
        block(Role::User, "[@ben]: And me.\n"),
        block(Role::User, "[@pat]: Gr\u{fc}n \u{1f331}\n"),
    ];
    let request = ProviderRequest::new("a-model".to_owned(), system.into(), blocks, vec![1, 3])
        .max_tokens(99);
    let mut shown = String::new();
    for id in ProviderId::WITH_KEY {
        let body = match id {
            ProviderId::Anthropic => body(&request),
            _ => crate::provider::compatible::body(id, &request),
        };
        let body = String::from_utf8(body).expect("UTF-8");
        shown += &format!("{}\n{body}\n", id.as_str());
    }
    assert_eq!(shown, include_str!("../../golden/requests.txt"));
}

#[test]
fn cache_ttl_policy() {
    for seed in 0..50 {
        let request = render(&viewer("a"), &conversation(seed)).request("a-model");
        let text = String::from_utf8(body(&request)).expect("UTF-8");
        let marks = text.matches(r#""cache_control":"#).count();
        let hours = text
            .matches(r#""cache_control":{"type":"ephemeral","ttl":"1h"}"#)
            .count();
        assert!((1..=4).contains(&marks), "{marks} marks");
        assert_eq!(hours, marks, "every mark is for one hour");
    }
    // There is nothing to set: the lifetime is written once, as a constant.
    let source = include_str!("anthropic.rs");
    assert_eq!(source.matches("ttl: \"").count(), 1);
}

#[test]
fn render_prefix_stable_on_the_wire() {
    for seed in 0..200 {
        let entries = conversation(seed);
        for name in AGENTS {
            let viewer = viewer(name);
            let mut before = Vec::new();
            let mut system = None;
            for end in 1..=entries.len() {
                let body = sent(&render(&viewer, &entries[..end]).request("a-model"));
                let now = blocks(&body);
                assert!(now.starts_with(&before), "seed {seed}, entry {end}");
                assert_eq!(
                    *system.get_or_insert(body["system"].clone()),
                    body["system"]
                );
                before = now;
            }
        }
    }
}

#[test]
fn draft_prefix_on_the_wire() {
    for seed in 0..50 {
        let view = render(&viewer("a"), &conversation(seed));
        let chat = sent(&view.clone().request("a-model"));
        let mut draft = sent(&view.draft("a-model", "Sum it up."));
        // The instruction is the last block. Without it nothing is different,
        // the cache marks included.
        let messages = draft["messages"].as_array_mut().expect("messages");
        let content = messages.last_mut().expect("one")["content"]
            .as_array_mut()
            .expect("blocks");
        assert_eq!(
            content.pop(),
            Some(json!({"type": "text", "text": "[Goober]: Sum it up.\n"}))
        );
        if content.is_empty() {
            messages.pop();
        }
        assert_eq!(draft, chat);
    }
}

const REPLY: &str = concat!(
    "event: message_start\n",
    r#"data: {"type":"message_start","message":{"usage":{"input_tokens":3,"cache_creation_input_tokens":200,"cache_read_input_tokens":1000,"output_tokens":1,"inference_geo":"global"}}}"#,
    "\n\nevent: content_block_start\n",
    r#"data: {"type":"content_block_start","index":0,"content_block":{"type":"thinking","thinking":"","signature":""}}"#,
    "\n\n",
    r#"data: {"type":"content_block_delta","index":0,"delta":{"type":"thinking_delta","thinking":"secret thought"}}"#,
    "\n\n",
    r#"data: {"type":"content_block_delta","index":0,"delta":{"type":"signature_delta","signature":"c2ln"}}"#,
    "\n\nevent: ping\ndata: {\"type\": \"ping\"}\n\n: a comment\n\n",
    "event: something_new\ndata: {\"type\":\"something_new\",\"text\":\"no\"}\n\n",
    r#"data: {"type":"content_block_start","index":1,"content_block":{"type":"text","text":""}}"#,
    "\n\n",
    r#"data: {"type":"content_block_delta","index":1,"delta":{"type":"text_delta","text":"Grow "}}"#,
    "\n\n",
    r#"data: {"type":"content_block_delta","index":1,"delta":{"type":"text_delta","text":"beans 🌱"}}"#,
    "\n\n",
    r#"data: {"type":"content_block_stop","index":1}"#,
    "\n\n",
    r#"data: {"type":"message_delta","delta":{"stop_reason":"end_turn"},"usage":{"output_tokens":77}}"#,
    "\n\n",
    r#"data: {"type":"message_stop"}"#,
    "\n\n",
);

async fn reply(events: &str) -> Vec<Chunk> {
    let stub = Stub::start(vec![Answer::events(events)]).await;
    let provider = Anthropic::stub(stub.address);
    let request = render(&viewer("ana"), &[says(user(), "Hello.")]).request("a-model");
    drain(&provider, &request, &key()).await.expect("begins")
}

#[tokio::test]
async fn anthropic_stream() {
    let chunks = reply(REPLY).await;
    assert_eq!(text_of(&chunks), "Grow beans \u{1f331}");
    assert!(!format!("{chunks:?}").contains("secret thought"));
    let usage: Vec<_> = chunks
        .iter()
        .filter_map(|chunk| match chunk {
            Chunk::Usage(usage) => Some(*usage),
            _ => None,
        })
        .collect();
    let mut expected = Usage {
        input_tokens: Some(3),
        cache_read_tokens: Some(1000),
        cache_write_tokens: Some(200),
        // The count at the start is not the one of the reply.
        output_tokens: None,
        regional: false,
    };
    assert_eq!(usage[0], expected);
    expected.output_tokens = Some(77);
    assert_eq!(usage[1], expected);
    assert_eq!(chunks.last(), Some(&Chunk::Done(StopReason::EndTurn)));
}

#[tokio::test]
async fn anthropic_endings() {
    let start = r#"data: {"type":"message_start","message":{"usage":{"input_tokens":3,"inference_geo":"us"}}}"#;
    let delta = |reason: &str| {
        format!(
            r#"data: {{"type":"message_delta","delta":{{"stop_reason":"{reason}"}},"usage":{{"output_tokens":5}}}}"#
        )
    };
    for (reason, stop) in [
        ("end_turn", StopReason::EndTurn),
        ("stop_sequence", StopReason::EndTurn),
        ("max_tokens", StopReason::MaxTokens),
        ("model_context_window_exceeded", StopReason::ContextWindow),
        ("refusal", StopReason::Refusal),
        ("something_new", StopReason::Other),
    ] {
        // Also without the very last event.
        let chunks = reply(&format!("{start}\n\n{}\n\n", delta(reason))).await;
        assert_eq!(chunks.last(), Some(&Chunk::Done(stop)), "{reason}");
        assert!(
            chunks
                .iter()
                .any(|c| matches!(c, Chunk::Usage(u) if u.regional && u.output_tokens == Some(5)))
        );
    }
    for (events, error) in [
        (format!("{start}\n\n"), ProviderError::Interrupted),
        (String::new(), ProviderError::Interrupted),
        (
            format!(
                "{start}\n\nevent: error\ndata: {}\n\n{start}\n\n",
                r#"{"type":"error","error":{"type":"overloaded_error","message":"Overloaded"}}"#
            ),
            ProviderError::Overloaded { retry_after: None },
        ),
        (
            format!("{start}\n\ndata: not JSON\n\n"),
            ProviderError::BadResponse,
        ),
    ] {
        let chunks = reply(&events).await;
        assert_eq!(chunks.last(), Some(&Chunk::Error(error)), "{events}");
    }
}
