use serde_json::json;

use super::*;
use crate::context::render;
use crate::provider::http::tests::{drain, key, text_of};
use crate::provider::{Answer, Stub};
use crate::testing::{AGENTS, agent, conversation, says, user, viewer};

fn sent(id: ProviderId, request: &ProviderRequest) -> Value {
    serde_json::from_slice(&body(id, request)).expect("JSON")
}

#[test]
fn compatible_body() {
    let entries = [
        says(user(), "Hello."),
        says(agent("ana"), "Hello to you."),
        says(agent("ben"), "And me."),
    ];
    let request = render(&viewer("ana"), &entries)
        .request("a-model")
        .max_tokens(99);
    let system = request.system.join("\n\n");
    let expected = |role: &str| {
        json!({
            "model": "a-model",
            "max_completion_tokens": 99,
            "stream": true,
            "stream_options": {"include_usage": true},
            "service_tier": "default",
            "messages": [
                {"role": role, "content": system},
                {"role": "user", "content": "[@pat]: Hello.\n"},
                {"role": "assistant", "content": "Hello to you.\n"},
                {"role": "user", "content": "[@ben]: And me.\n"},
            ],
        })
    };
    let mut openai = expected("developer");
    openai["store"] = json!(false);
    assert_eq!(sent(ProviderId::OpenAi, &request), openai);
    assert_eq!(sent(ProviderId::Fireworks, &request), expected("system"));
}

#[test]
fn render_prefix_stable_on_the_wire() {
    for seed in 0..200 {
        let entries = conversation(seed);
        for (name, id) in AGENTS.into_iter().zip(
            [ProviderId::OpenAi, ProviderId::Fireworks]
                .into_iter()
                .cycle(),
        ) {
            let viewer = viewer(name);
            let mut before: Vec<Value> = Vec::new();
            for end in 1..=entries.len() {
                let body = sent(id, &render(&viewer, &entries[..end]).request("a-model"));
                let now = body["messages"].as_array().expect("messages").clone();
                assert!(now.starts_with(&before), "seed {seed}, entry {end}");
                before = now;
            }
        }
    }
}

async fn reply(id: ProviderId, events: &str) -> Vec<Chunk> {
    let stub = Stub::start(vec![Answer::events(events)]).await;
    let provider: Box<dyn ChatProvider> = if id == ProviderId::OpenAi {
        Box::new(OpenAi::stub(stub.address))
    } else {
        Box::new(Fireworks::stub(stub.address))
    };
    let request = render(&viewer("ana"), &[says(user(), "Hello.")]).request("a-model");
    drain(provider.as_ref(), &request, &key())
        .await
        .expect("begins")
}

const REPLY: &str = concat!(
    r#"data: {"choices":[{"index":0,"delta":{"role":"assistant","content":""},"finish_reason":null}],"usage":null}"#,
    "\n\n",
    r#"data: {"choices":[{"index":0,"delta":{"reasoning_content":"secret thought"},"finish_reason":null}]}"#,
    "\n\n",
    r#"data: {"choices":[{"index":0,"delta":{"content":"Grow "},"finish_reason":null}]}"#,
    "\n\n",
    r#"data: {"choices":[{"index":0,"delta":{"content":"beans"},"finish_reason":null}]}"#,
    "\n\n",
    r#"data: {"choices":[{"index":0,"delta":{"content":null},"finish_reason":"stop"}]}"#,
    "\n\n",
    r#"data: {"choices":[],"usage":{"prompt_tokens":1203,"completion_tokens":77,"total_tokens":1280,"prompt_tokens_details":{"cached_tokens":1000,"cache_write_tokens":200}}}"#,
    "\n\ndata: [DONE]\n\n",
);

#[tokio::test]
async fn compatible_stream() {
    for id in [ProviderId::OpenAi, ProviderId::Fireworks] {
        let chunks = reply(id, REPLY).await;
        assert_eq!(text_of(&chunks), "Grow beans");
        assert!(!format!("{chunks:?}").contains("secret thought"));
        let usage = Usage {
            input_tokens: Some(3),
            cache_read_tokens: Some(1000),
            cache_write_tokens: Some(200),
            output_tokens: Some(77),
            regional: false,
        };
        assert_eq!(
            chunks[chunks.len() - 2..],
            [Chunk::Usage(usage), Chunk::Done(StopReason::EndTurn)]
        );
    }
}

#[tokio::test]
async fn compatible_endings() {
    let text = r#"data: {"choices":[{"delta":{"content":"Grow"}}]}"#;
    let stop = |reason: &str| {
        format!(r#"data: {{"choices":[{{"delta":{{}},"finish_reason":"{reason}"}}]}}"#)
    };
    for (events, last) in [
        (
            format!("{text}\n\n{}\n\ndata: [DONE]\n\n", stop("length")),
            Chunk::Done(StopReason::MaxTokens),
        ),
        // Without the last word, but with a reason to end.
        (
            format!("{text}\n\n{}\n\n", stop("stop")),
            Chunk::Done(StopReason::EndTurn),
        ),
        (
            format!("{text}\n\n{}\n\n", stop("content_filter")),
            Chunk::Done(StopReason::Refusal),
        ),
        (
            format!(
                "data: {}\n\n{}\n\n",
                r#"{"choices":[{"delta":{"refusal":"I can't."}}]}"#,
                stop("stop")
            ),
            Chunk::Done(StopReason::Refusal),
        ),
        (
            format!("{text}\n\n"),
            Chunk::Error(ProviderError::Interrupted),
        ),
        (
            format!(
                "{text}\n\ndata: {}\n\n{text}\n\n",
                r#"{"error":{"message":"The server had an error","type":"server_error"}}"#
            ),
            Chunk::Error(ProviderError::Interrupted),
        ),
        (
            format!("{text}\n\ndata: <html>\n\n"),
            Chunk::Error(ProviderError::BadResponse),
        ),
    ] {
        let chunks = reply(ProviderId::Fireworks, &events).await;
        assert_eq!(chunks.last(), Some(&last), "{events}");
    }
}

#[test]
fn usage_that_does_not_add_up_is_not_believed() {
    // More cached than sent: the prompt is still counted once.
    let odd = json!({"prompt_tokens": 10, "completion_tokens": 1,
        "prompt_tokens_details": {"cached_tokens": 50, "cache_write_tokens": 50}});
    assert_eq!(count(&odd).prompt_tokens(), Some(10));
    // Nothing for the prompt is nothing said.
    let none = json!({"prompt_tokens": 0, "completion_tokens": 0});
    assert_eq!(count(&none).prompt_tokens(), None);
    assert_eq!(count(&json!({"prompt_tokens": -5})), Usage::default());
    let unfinished = json!({"prompt_tokens": 10, "completion_tokens": null});
    assert_eq!(count(&unfinished).output_tokens, None);
}
