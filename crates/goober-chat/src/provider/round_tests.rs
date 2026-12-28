//! Tools on the wire: how a request offers them, how a call comes in, and how
//! it goes back with its answer. The streams are written by hand from what the
//! providers' pages say about them.

use std::net::SocketAddr;

use serde_json::{Value, json};

use super::http::tests::{drain, key, logged, text_of};
use super::*;
use crate::context::{Role, render};
use crate::decision::Writer;
use crate::documents::{After, Listed};
use crate::rounds::Answer as Brought;
use crate::testing::{agent, conversation, says, user, viewer};
use crate::tokens::estimate;
use crate::tools::{self, Arguments, ListFiles, ReadFile};

fn provider(id: ProviderId, address: SocketAddr) -> Box<dyn ChatProvider> {
    match id {
        ProviderId::Anthropic => Box::new(Anthropic::stub(address)),
        ProviderId::OpenAi => Box::new(OpenAi::stub(address)),
        ProviderId::Fireworks => Box::new(Fireworks::stub(address)),
        ProviderId::LiteLlm => Box::new(LiteLlm::stub(address)),
        ProviderId::ClaudePlan => panic!("it has no address"),
        ProviderId::ChatGpt => panic!("it is in chatgpt_tests"),
    }
}

const COMPATIBLE: [ProviderId; 3] = [
    ProviderId::OpenAi,
    ProviderId::Fireworks,
    ProviderId::LiteLlm,
];

/// A question, with the tools.
fn plain() -> ProviderRequest {
    render(&viewer("ana"), &[says(user(), "Which beans?")]).request("a-model")
}

fn offering() -> ProviderRequest {
    plain().offering(ToolSet::files(), Support::Yes)
}

fn body(id: ProviderId, request: &ProviderRequest) -> Value {
    let body = match id {
        ProviderId::Anthropic => anthropic::body(request),
        _ => compatible::body(id, request),
    };
    serde_json::from_slice(&body).expect("JSON")
}

fn sse(events: &[Value]) -> String {
    let events = events.iter().map(|event| format!("data: {event}\n\n"));
    events.collect()
}

/// What comes of this answer to a request.
async fn hear(id: ProviderId, request: &ProviderRequest, events: &str) -> Vec<Chunk> {
    let stub = Stub::start(vec![Answer::events(events)]).await;
    let provider = provider(id, stub.address);
    let chunks = drain(provider.as_ref(), request, &key()).await;
    chunks.expect("it begins")
}

fn asked(chunks: &[Chunk]) -> &Asked {
    match chunks {
        [.., Chunk::Asks(asked), Chunk::Done(StopReason::ToolUse)] => asked,
        _ => panic!("it asks: {chunks:?}"),
    }
}

fn read(path: &str) -> Arguments {
    Arguments::ReadFile(ReadFile {
        repository: None,
        path: path.to_owned(),
        from_line: None,
        lines: None,
    })
}

fn list(path: &str) -> Arguments {
    Arguments::ListFiles(ListFiles {
        repository: None,
        path: Some(path.to_owned()),
    })
}

/// The events of an answer of Anthropic's, around these blocks.
fn anthropic(blocks: &[Value], reason: &str) -> String {
    let mut events = vec![json!({
        "type": "message_start",
        "message": {"usage": {
            "input_tokens": 3, "cache_read_input_tokens": 0, "cache_creation_input_tokens": 900,
        }},
    })];
    events.extend(blocks.iter().cloned());
    events.push(json!({
        "type": "message_delta",
        "delta": {"stop_reason": reason},
        "usage": {"output_tokens": 60},
    }));
    events.push(json!({"type": "message_stop"}));
    sse(&events)
}

fn begin(index: u64, block: Value) -> Value {
    json!({"type": "content_block_start", "index": index, "content_block": block})
}

fn delta(index: u64, delta: Value) -> Value {
    json!({"type": "content_block_delta", "index": index, "delta": delta})
}

fn stop(index: u64) -> Value {
    json!({"type": "content_block_stop", "index": index})
}

/// A call in the pieces in which it comes.
fn tool_use(index: u64, id: &str, name: &str, pieces: &[&str]) -> Vec<Value> {
    let block = json!({"type": "tool_use", "id": id, "name": name, "input": {}});
    let mut events = vec![begin(index, block)];
    events.extend(pieces.iter().map(|piece| {
        delta(
            index,
            json!({"type": "input_json_delta", "partial_json": piece}),
        )
    }));
    events.push(stop(index));
    events
}

/// One of the pieces of an answer in the other format.
fn piece(delta: Value) -> Value {
    json!({"choices": [{"index": 0, "delta": delta, "finish_reason": null}]})
}

fn compatible(deltas: &[Value], reason: &str) -> String {
    let mut events: Vec<_> = deltas.iter().cloned().map(piece).collect();
    events.push(json!({"choices": [{"index": 0, "delta": {}, "finish_reason": reason}]}));
    events.push(json!({
        "choices": [],
        "usage": {"prompt_tokens": 903, "completion_tokens": 60},
    }));
    sse(&events) + "data: [DONE]\n\n"
}

/// The same call in either format.
fn one_call(id: ProviderId, name: &str, arguments: &str, reason: &str) -> String {
    match id {
        ProviderId::Anthropic => anthropic(&tool_use(0, "toolu_1", name, &["", arguments]), reason),
        _ => compatible(
            &[json!({"tool_calls": [{
                "index": 0, "id": "call_1", "type": "function",
                "function": {"name": name, "arguments": arguments},
            }]})],
            reason,
        ),
    }
}

fn reason_of(id: ProviderId) -> &'static str {
    match id {
        ProviderId::Anthropic => "tool_use",
        _ => "tool_calls",
    }
}

const FILE: &str = r#"{"path":"beans.md"}"#;

#[tokio::test]
async fn anthropic_tool_round() {
    let mut blocks = vec![
        begin(0, json!({"type": "text", "text": ""})),
        delta(0, json!({"type": "text_delta", "text": "Let me "})),
        delta(0, json!({"type": "text_delta", "text": "look."})),
        stop(0),
    ];
    let path = [
        "",
        "{\"pa",
        "th\": \"src/",
        "beans.rs\"",
        ", \"lines\": 40}",
    ];
    blocks.extend(tool_use(1, "toolu_1", "read_file", &path));
    blocks.extend(tool_use(
        2,
        "toolu_2",
        "list_files",
        &["{\"path\":\"src\"}"],
    ));
    let request = offering();
    let chunks = hear(
        ProviderId::Anthropic,
        &request,
        &anthropic(&blocks, "tool_use"),
    )
    .await;
    assert_eq!(text_of(&chunks), "Let me look.");
    let asked = asked(&chunks);
    let wanted: Vec<_> = asked.calls().cloned().collect();
    let forty = Arguments::ReadFile(ReadFile {
        repository: None,
        path: "src/beans.rs".to_owned(),
        from_line: None,
        lines: Some(40),
    });
    assert_eq!(wanted, [forty, list("src")]);

    let answers = vec![Brought::new("1 beans"), Brought::failed("No such folder.")];
    let round = asked.clone().answered(answers);
    let first = body(ProviderId::Anthropic, &request);
    let second = body(ProviderId::Anthropic, &request.after(round));
    let hour = json!({"type": "ephemeral", "ttl": "1h"});
    let messages = second["messages"].as_array().expect("messages");
    assert_eq!(
        messages[0], first["messages"][0],
        "the question is as it was"
    );
    assert_eq!(
        messages[1..],
        [
            json!({"role": "assistant", "content": [
                {"type": "text", "text": "Let me look."},
                {"type": "tool_use", "id": "toolu_1", "name": "read_file",
                 "input": {"path": "src/beans.rs", "lines": 40}},
                {"type": "tool_use", "id": "toolu_2", "name": "list_files",
                 "input": {"path": "src"}},
            ]}),
            json!({"role": "user", "content": [
                {"type": "tool_result", "tool_use_id": "toolu_1", "content": "1 beans"},
                {"type": "tool_result", "tool_use_id": "toolu_2", "content": "No such folder.",
                 "is_error": true, "cache_control": hour},
            ]}),
        ]
    );
    for field in ["model", "max_tokens", "system", "tools", "service_tier"] {
        assert_eq!(first[field], second[field], "{field}");
    }
    let tools = first["tools"].as_array().expect("tools");
    assert_eq!(tools.len(), ToolSet::files().tools().len());
    for tool in tools {
        let fields: Vec<_> = tool.as_object().expect("an object").keys().collect();
        assert_eq!(fields, ["description", "input_schema", "name"]);
        assert_eq!(tool["input_schema"]["type"], "object");
    }
    // It is the model's to choose, which is what happens when nothing is said.
    assert_eq!(second.get("tool_choice"), None);
}

#[tokio::test]
async fn compatible_tool_round() {
    let begun = |index: u64, id: &str, name: &str| {
        json!({"tool_calls": [{"index": index, "id": id, "type": "function",
            "function": {"name": name, "arguments": ""}}]})
    };
    let more = |index: u64, text: &str| json!({"tool_calls": [{"index": index, "function": {"arguments": text}}]});
    // The second one begins before the first one is complete.
    let deltas = [
        json!({"role": "assistant", "content": "Let me look."}),
        begun(0, "call_a", "read_file"),
        more(0, "{\"pa"),
        more(0, "th\":"),
        begun(1, "call_b", "list_files"),
        more(0, " \"src/"),
        more(1, "{\"path\":\"src\"}"),
        more(0, "beans.rs"),
        more(0, "\"}"),
    ];
    for id in COMPATIBLE {
        let request = offering();
        let chunks = hear(id, &request, &compatible(&deltas, "tool_calls")).await;
        assert_eq!(text_of(&chunks), "Let me look.");
        let asked = asked(&chunks);
        let wanted: Vec<_> = asked.calls().cloned().collect();
        assert_eq!(wanted, [read("src/beans.rs"), list("src")]);

        let answers = vec![Brought::new("1 beans"), Brought::failed("No such folder.")];
        let first = body(id, &request);
        let second = body(id, &request.after(asked.clone().answered(answers)));
        let before = first["messages"].as_array().expect("messages").len();
        let messages = second["messages"].as_array().expect("messages");
        assert_eq!(first["messages"], json!(messages[..before]));
        assert_eq!(
            messages[before..],
            [
                json!({"role": "assistant", "content": "Let me look.", "tool_calls": [
                    {"id": "call_a", "type": "function", "function":
                        {"name": "read_file", "arguments": "{\"path\":\"src/beans.rs\"}"}},
                    {"id": "call_b", "type": "function", "function":
                        {"name": "list_files", "arguments": "{\"path\":\"src\"}"}},
                ]}),
                json!({"role": "tool", "tool_call_id": "call_a", "content": "1 beans"}),
                json!({"role": "tool", "tool_call_id": "call_b", "content": "No such folder."}),
            ],
            "{id:?}"
        );
        assert_eq!(first["tools"], second["tools"]);
        for tool in first["tools"].as_array().expect("tools") {
            assert_eq!(tool["type"], "function", "it runs here");
            let fields: Vec<_> = tool["function"].as_object().expect("it").keys().collect();
            assert_eq!(fields, ["description", "name", "parameters"]);
        }
        assert_eq!(second.get("tool_choice"), None);
    }
}

/// Whatever a stream says, a call is one of the tools that were offered, or
/// there is no reply.
#[tokio::test]
async fn closed_list() {
    let refused = [Chunk::Error(ProviderError::BadResponse)];
    let ends = |chunks: Vec<Chunk>| chunks.into_iter().next_back().expect("an end");
    for id in ProviderId::WITH_KEY {
        for name in ["", "bash", "Read_file", "read_files", "web_search", "run"] {
            let events = one_call(id, name, FILE, reason_of(id));
            let last = ends(hear(id, &offering(), &events).await);
            assert_eq!([last], refused, "{id:?} {name:?}");
        }
        // Nothing was offered.
        let events = one_call(id, "read_file", FILE, reason_of(id));
        assert_eq!([ends(hear(id, &plain(), &events).await)], refused);
    }
    // What a provider ran by itself, with or without tools of ours.
    for kind in [
        "server_tool_use",
        "mcp_tool_use",
        "mcp_tool_result",
        "web_search_tool_result",
        "code_execution_tool_result",
        "tool_result",
    ] {
        let block = json!({"type": kind, "id": "srvtoolu_1", "name": "read_file", "input": {}});
        let text = delta(1, json!({"type": "text_delta", "text": "Beans."}));
        let events = anthropic(&[begin(0, block), stop(0), text], "end_turn");
        for request in [offering(), plain()] {
            let chunks = hear(ProviderId::Anthropic, &request, &events).await;
            assert_eq!([ends(chunks)], refused, "{kind}");
        }
    }
    for id in COMPATIBLE {
        for call in [
            json!({"index": 0, "id": "a", "type": "web_search",
                   "function": {"name": "read_file", "arguments": FILE}}),
            json!({"index": 0, "id": "a", "type": "custom",
                   "custom": {"name": "read_file", "input": FILE}}),
        ] {
            let events = compatible(&[json!({"tool_calls": [call]})], "tool_calls");
            assert_eq!([ends(hear(id, &offering(), &events).await)], refused);
        }
        let old = json!({"function_call": {"name": "read_file", "arguments": FILE}});
        let events = compatible(&[old], "function_call");
        assert_eq!([ends(hear(id, &offering(), &events).await)], refused);
    }
}

/// A call that is written in the text is text.
#[tokio::test]
async fn text_is_never_a_call() {
    let texts = [
        r#"{"name":"read_file","arguments":{"path":"beans.md"}}"#,
        r#"<tool_call>{"name":"read_file","arguments":{"path":"a"}}</tool_call>"#,
        r#"<invoke name="read_file"><parameter name="path">a</parameter></invoke>"#,
        r#"{"type":"tool_use","id":"toolu_1","name":"read_file","input":{"path":"a"}}"#,
        "[TOOL_CALLS] read_file(path=\"a\")",
    ];
    for id in ProviderId::WITH_KEY {
        for text in texts {
            let events = match id {
                ProviderId::Anthropic => anthropic(
                    &[
                        begin(0, json!({"type": "text", "text": ""})),
                        delta(0, json!({"type": "text_delta", "text": text})),
                        stop(0),
                    ],
                    "end_turn",
                ),
                _ => compatible(&[json!({"content": text})], "stop"),
            };
            let chunks = hear(id, &offering(), &events).await;
            assert_eq!(text_of(&chunks), text);
            assert_eq!(chunks.last(), Some(&Chunk::Done(StopReason::EndTurn)));
        }
    }
}

/// Requests of agents without tools, whatever their conversation has in it.
#[tokio::test]
async fn no_tools_without_the_closed_list() {
    let stub = Stub::start(vec![Answer::status(400, "", "")]).await;
    let allowed = [
        "max_completion_tokens",
        "max_tokens",
        "messages",
        "model",
        "service_tier",
        "store",
        "stream",
        "stream_options",
        "system",
    ];
    for id in ProviderId::WITH_KEY {
        let provider = provider(id, stub.address);
        for seed in 0..20 {
            let view = render(&viewer("a"), &conversation(seed));
            let request = view.clone().request("a-model");
            for request in [
                view.draft("a-model", "Go."),
                request.clone().last(),
                request.clone().offering(ToolSet::files(), Support::No),
                request,
            ] {
                let refused = provider.stream(&request, &key()).await.map(|_| ());
                assert_eq!(refused, Err(ProviderError::Rejected { status: 400 }));
            }
        }
    }
    let seen = stub.seen();
    assert_eq!(seen.len(), ProviderId::WITH_KEY.len() * 20 * 4);
    for (at, request) in seen.iter().enumerate() {
        let body = request.json();
        for field in body.as_object().expect("an object").keys() {
            assert!(allowed.contains(&field.as_str()), "{field}");
        }
        for message in body["messages"].as_array().expect("messages") {
            let fields: Vec<_> = message.as_object().expect("an object").keys().collect();
            assert_eq!(fields, ["content", "role"]);
        }
        if at % 4 == 3 {
            // The last request of an agent without tools is no other request,
            // and neither is that of a model that can't use them.
            assert_eq!(seen[at - 1].body, request.body);
            assert_eq!(seen[at - 2].body, request.body);
        }
    }
}

/// Broken in every way that a stream can be. Nothing of it runs.
#[tokio::test]
async fn hostile_tool_streams() {
    let long = format!(r#"{{"path":"{}"}}"#, "a".repeat(2 * 1024));
    let bad = Chunk::Error(ProviderError::BadResponse);
    let cut = Chunk::Error(ProviderError::Interrupted);
    for id in ProviderId::WITH_KEY {
        let last = |chunks: Vec<Chunk>| {
            let asks = chunks.iter().any(|it| matches!(it, Chunk::Asks(_)));
            assert!(!asks, "{id:?} runs nothing: {chunks:?}");
            chunks.into_iter().next_back().expect("an end")
        };
        let events = one_call(id, "read_file", &long, reason_of(id));
        assert_eq!(last(hear(id, &offering(), &events).await), bad, "{id:?}");

        // Cut off in the middle, and before it said why it ends.
        let events = one_call(id, "read_file", r#"{"path":"be"#, reason_of(id));
        let end = events.find("stop_reason").or(events.find(reason_of(id)));
        let begun = events[..end.expect("it ends")].rfind("data: ");
        let events = &events[..begun.expect("an event")];
        assert_eq!(last(hear(id, &offering(), events).await), cut, "{id:?}");

        // The same while it was told that it can't go on.
        let reason = match id {
            ProviderId::Anthropic => "max_tokens",
            _ => "length",
        };
        let events = one_call(id, "read_file", r#"{"path":"be"#, reason);
        let end = last(hear(id, &offering(), &events).await);
        assert_eq!(end, Chunk::Done(StopReason::MaxTokens));

        // What makes no sense is answered, so that the model can do better.
        for arguments in [
            r#"{"path":"be"#,
            r#"{"path":7}"#,
            r#"{"file":"beans.md"}"#,
            "beans.md",
        ] {
            let events = one_call(id, "read_file", arguments, reason_of(id));
            let chunks = hear(id, &offering(), &events).await;
            assert_eq!(asked(&chunks).calls().count(), 0, "{arguments}");
        }
    }

    let id = ProviderId::Anthropic;
    let call = |index, id: &str| tool_use(index, id, "read_file", &[FILE]);
    let both = [call(0, "toolu_1"), call(1, "toolu_1")].concat();
    let started = |input: Value| {
        let block = json!({"type": "tool_use", "id": "a", "name": "read_file", "input": input});
        vec![begin(0, block), stop(0)]
    };
    let json = |text: &str| json!({"type": "input_json_delta", "partial_json": text});
    let mut open = call(0, "toolu_1");
    open.pop();
    let ended = json!({"type": "message_delta", "delta": {"stop_reason": "tool_use"}});
    let late = [vec![ended], call(0, "toolu_1")].concat();
    for (what, blocks) in [
        ("the same id twice", both),
        ("no id", call(0, "")),
        (
            "arguments at the start",
            started(json!({"path": "beans.md"})),
        ),
        ("arguments of nothing", vec![delta(0, json(FILE))]),
        (
            "arguments after its end",
            [call(0, "toolu_1"), vec![delta(0, json(FILE))]].concat(),
        ),
        (
            "arguments of another one",
            [open.clone(), vec![delta(1, json(FILE)), stop(0)]].concat(),
        ),
        ("never complete", open),
        ("after it said why it ends", late),
    ] {
        let chunks = hear(id, &offering(), &anthropic(&blocks, "tool_use")).await;
        assert_eq!(chunks.last(), Some(&bad), "{what}");
    }
    // What comes after the last event is not read at all.
    let events = anthropic(&call(0, "toolu_1"), "tool_use") + &sse(&call(1, "toolu_2"));
    let chunks = hear(id, &offering(), &events).await;
    assert_eq!(asked(&chunks).calls().count(), 1);

    for id in [ProviderId::OpenAi, ProviderId::Fireworks] {
        let of = |call: Value| json!({"tool_calls": [call]});
        let whole = |index: Value, id: &str, name: &str| {
            of(json!({"index": index, "id": id, "function": {"name": name, "arguments": FILE}}))
        };
        let first = whole(json!(0), "a", "read_file");
        let more = of(json!({"index": 0, "function": {"arguments": 7}}));
        for (what, deltas) in [
            (
                "the same id twice",
                vec![first.clone(), whole(json!(1), "a", "read_file")],
            ),
            ("no id", vec![whole(json!(0), "", "read_file")]),
            ("no number", vec![whole(Value::Null, "a", "read_file")]),
            (
                "another id for the same one",
                vec![first.clone(), whole(json!(0), "b", "read_file")],
            ),
            (
                "another name for the same one",
                vec![first.clone(), whole(json!(0), "a", "list_files")],
            ),
            ("no text", vec![first.clone(), more]),
            (
                "it begins without a name",
                vec![of(json!({"index": 0, "function": {"arguments": FILE}}))],
            ),
        ] {
            let chunks = hear(id, &offering(), &compatible(&deltas, "tool_calls")).await;
            assert_eq!(chunks.last(), Some(&bad), "{id:?}: {what}");
        }
        let after = [
            json!({"choices": [{"delta": {}, "finish_reason": "stop"}]}),
            piece(first),
        ];
        let chunks = hear(id, &offering(), &(sse(&after) + "data: [DONE]\n\n")).await;
        assert_eq!(chunks.last(), Some(&bad), "after it said why it ends");
    }
}

/// The oddities of proxies, and of the models behind them. Everything that can
/// be meant in only one way is taken that way.
#[tokio::test]
async fn proxies_are_taken_at_their_word() {
    let id = ProviderId::LiteLlm;
    let calls = |calls: Value| json!({"tool_calls": calls});
    let whole = |index: Value, id: Value, path: &str| {
        let arguments = json!({"path": path}).to_string();
        json!({"index": index, "id": id, "type": "function",
               "function": {"name": "read_file", "arguments": arguments}})
    };
    let more = |index: Value, text: &str| {
        json!({"index": index, "id": null, "type": null,
               "function": {"name": null, "arguments": text}})
    };
    let (none, no) = (Value::Null, json!("read_file"));
    let two = vec![read("a"), read("b")];
    for (what, deltas, reason, wanted) in [
        (
            "both in one piece",
            vec![calls(json!([
                whole(json!(0), json!("x"), "a"),
                whole(json!(1), json!("y"), "b")
            ]))],
            "tool_calls",
            two.clone(),
        ),
        (
            "nothing but null in the text beside them",
            vec![json!({"content": null, "tool_calls": [whole(json!(0), json!("x"), "a")]})],
            "tool_calls",
            vec![read("a")],
        ),
        (
            "an empty text beside them",
            vec![json!({"content": "", "tool_calls": [whole(json!(0), json!("x"), "a")]})],
            "tool_calls",
            vec![read("a")],
        ),
        (
            "a reason that says stop",
            vec![calls(json!([whole(json!(0), json!("x"), "a")]))],
            "stop",
            vec![read("a")],
        ),
        (
            "a reason that nobody knows",
            vec![calls(json!([whole(json!(0), json!("x"), "a")]))],
            "eos",
            vec![read("a")],
        ),
        (
            "without numbers",
            vec![
                calls(json!([whole(none.clone(), json!("x"), "a")])),
                calls(json!([whole(none.clone(), json!("y"), "b")])),
            ],
            "tool_calls",
            two.clone(),
        ),
        (
            "without numbers and in pieces",
            vec![
                calls(json!([{"id": "x", "function": {"name": no}}])),
                calls(json!([more(none.clone(), "{\"path\":")])),
                calls(json!([more(none.clone(), "\"a\"}")])),
                calls(json!([{"id": "y", "function": {"name": no}}])),
                calls(json!([more(none.clone(), "{\"path\":\"b\"}")])),
            ],
            "tool_calls",
            two.clone(),
        ),
        (
            "all of them the first one",
            vec![
                calls(json!([whole(json!(0), json!("x"), "a")])),
                calls(json!([whole(json!(0), json!("y"), "b")])),
            ],
            "tool_calls",
            two.clone(),
        ),
        (
            "without ids",
            vec![
                calls(json!([whole(json!(0), none.clone(), "a")])),
                calls(json!([whole(json!(1), json!(""), "b")])),
            ],
            "tool_calls",
            two.clone(),
        ),
        (
            "the same id for both",
            vec![
                calls(json!([whole(json!(0), json!("x"), "a")])),
                calls(json!([whole(json!(1), json!("x"), "b")])),
            ],
            "tool_calls",
            two.clone(),
        ),
        (
            "the name and the id with every piece",
            vec![
                calls(json!([{"index": 0, "id": "x",
                    "function": {"name": "read_file", "arguments": "{\"path\""}}])),
                calls(json!([{"index": 0, "id": "x",
                    "function": {"name": "read_file", "arguments": ":\"a\"}"}}])),
            ],
            "tool_calls",
            vec![read("a")],
        ),
        (
            "an id that comes later",
            vec![
                calls(json!([{"index": 0, "function": {"name": "read_file"}}])),
                calls(json!([{"index": 0, "id": "x", "function": {"arguments": FILE}}])),
            ],
            "tool_calls",
            vec![read("beans.md")],
        ),
        (
            "a new id with every piece",
            vec![
                calls(json!([{"index": 0, "id": "x", "function": {"name": "read_file"}}])),
                calls(json!([{"index": 0, "id": "y", "function": {"arguments": FILE}}])),
            ],
            "tool_calls",
            vec![read("beans.md")],
        ),
    ] {
        let request = offering();
        let chunks = hear(id, &request, &compatible(&deltas, reason)).await;
        let asked = asked(&chunks);
        let found: Vec<_> = asked.calls().cloned().collect();
        assert_eq!(found, wanted, "{what}");
        // Each answer finds its call, whatever the ids were.
        let answers = vec![Brought::new("beans"); found.len()];
        let next = body(id, &request.after(asked.clone().answered(answers)));
        let messages = next["messages"].as_array().expect("messages");
        let at = messages.iter().position(|it| it["role"] == "tool");
        let (before, tools) = messages.split_at(at.expect("answers"));
        let calls = before.last().expect("calls")["tool_calls"].as_array();
        let ids = calls.expect("calls").iter().map(|it| it["id"].clone());
        let ids: Vec<_> = ids.collect();
        let answered: Vec<_> = tools.iter().map(|it| it["tool_call_id"].clone()).collect();
        assert_eq!(ids, answered, "{what}");
        let mut unique = ids.clone();
        unique.dedup();
        assert_eq!(unique.len(), wanted.len(), "{what}");
        assert!(ids.iter().all(|id| id.as_str() != Some("")), "{what}");
    }
    // What can be meant in two ways is nothing.
    let bad = Chunk::Error(ProviderError::BadResponse);
    for (what, deltas) in [
        (
            "arguments before there is a call",
            vec![calls(json!([more(json!(0), FILE)]))],
        ),
        (
            "another tool with the same id",
            vec![
                calls(json!([whole(json!(0), json!("x"), "a")])),
                calls(json!([{"index": 0, "id": "x", "function": {"name": "list_files"}}])),
            ],
        ),
    ] {
        let chunks = hear(id, &offering(), &compatible(&deltas, "tool_calls")).await;
        assert_eq!(chunks.last(), Some(&bad), "{what}");
    }
}

/// How a request says that it is the last one, and what happens to a call that
/// comes anyway.
#[tokio::test]
async fn last_request_allows_no_tools() {
    for id in ProviderId::WITH_KEY {
        let request = offering();
        let events = one_call(id, "read_file", FILE, reason_of(id));
        let chunks = hear(id, &request, &events).await;
        let round = asked(&chunks)
            .clone()
            .answered(vec![Brought::new("Beans.")]);
        let open = request.after(round);
        let (before, last) = (body(id, &open), body(id, &open.clone().last()));
        assert_eq!(before["tools"], last["tools"], "the same list");
        let none = match id {
            ProviderId::Anthropic => json!({"type": "none"}),
            _ => json!("none"),
        };
        assert_eq!(last["tool_choice"], none);

        let end = last["messages"].as_array().expect("messages").last();
        let end = end.expect("a message");
        assert_eq!(end["role"], "user");
        let says = match id {
            ProviderId::Anthropic => {
                // Right after the answers, which have to be first.
                let blocks = end["content"].as_array().expect("blocks");
                assert_eq!(blocks[0]["type"], "tool_result");
                assert_eq!(blocks.len(), 2);
                assert_eq!(blocks[1]["type"], "text");
                &blocks[1]["text"]
            }
            _ => &end["content"],
        };
        assert_eq!(says, &json!(tools::last()));
        assert!(!last.to_string().contains("cache_control"), "never read");

        // A call that comes all the same is not done. An answer beside it is
        // the answer.
        let request = open.last();
        assert!(!request.has_tools());
        let chunks = hear(id, &request, &events).await;
        let bad = Chunk::Error(ProviderError::BadResponse);
        assert_eq!(chunks.last(), Some(&bad), "{id:?}");
        let text = match id {
            ProviderId::Anthropic => {
                let text = json!({"type": "content_block_delta", "index": 9,
                    "delta": {"type": "text_delta", "text": "Beans."}});
                let mut blocks = vec![text];
                blocks.extend(tool_use(0, "toolu_9", "read_file", &[FILE]));
                anthropic(&blocks, "tool_use")
            }
            _ => compatible(
                &[
                    json!({"content": "Beans."}),
                    json!({"tool_calls": [{"index": 0, "id": "z",
                        "function": {"name": "read_file", "arguments": FILE}}]}),
                ],
                "tool_calls",
            ),
        };
        let chunks = hear(id, &request, &text).await;
        assert_eq!(text_of(&chunks), "Beans.");
        assert_eq!(chunks.last(), Some(&Chunk::Done(StopReason::EndTurn)));
        assert!(!chunks.iter().any(|it| matches!(it, Chunk::Asks(_))));
    }
}

/// What a model thought goes back as it was, from the first byte to the last, to
/// the provider that wants it. Nothing else of the provider's own goes back, and
/// none of it can be read anywhere.
#[tokio::test]
async fn last_request_and_thinking() {
    let before = logged();
    assert!(!before.contains("canary"));
    let blocks = [vec![
        begin(
            0,
            json!({"type": "thinking", "thinking": "", "signature": "", "x": "canary-1"}),
        ),
        delta(
            0,
            json!({"type": "thinking_delta", "thinking": "Beans,\n "}),
        ),
        delta(
            0,
            json!({"type": "thinking_delta", "thinking": "canary-thought\u{e9} "}),
        ),
        delta(
            0,
            json!({"type": "signature_delta", "signature": "c2ln/+=="}),
        ),
        stop(0),
        begin(
            1,
            json!({"type": "redacted_thinking", "data": "aGlkZGVu", "x": "canary-2"}),
        ),
        stop(1),
        begin(
            2,
            json!({"type": "thinking", "thinking": "", "signature": ""}),
        ),
        delta(
            2,
            json!({"type": "signature_delta", "signature": "b25seQ=="}),
        ),
        stop(2),
        begin(
            3,
            json!({"type": "text", "text": "Let me look.", "citations": "canary-3"}),
        ),
        stop(3),
        begin(
            4,
            json!({"type": "tool_use", "id": "toolu_1", "name": "read_file",
                "input": {}, "caller": {"type": "direct", "x": "canary-4"}}),
        ),
        delta(
            4,
            json!({"type": "input_json_delta", "partial_json": FILE, "x": "canary-5"}),
        ),
        stop(4),
    ]]
    .concat();
    let id = ProviderId::Anthropic;
    let request = offering();
    let chunks = hear(id, &request, &anthropic(&blocks, "tool_use")).await;
    assert_eq!(text_of(&chunks), "Let me look.");
    let round = asked(&chunks)
        .clone()
        .answered(vec![Brought::new("Beans.")]);
    let printed = format!("{chunks:?} {round:?} {:?}", asked(&chunks));
    let second = request.clone().after(round);
    let printed = format!("{printed} {second:?}");
    let next = body(id, &second);
    let content = next["messages"][1]["content"].clone();
    assert_eq!(
        content,
        json!([
            {"type": "thinking", "thinking": "Beans,\n canary-thought\u{e9} ",
             "signature": "c2ln/+=="},
            {"type": "redacted_thinking", "data": "aGlkZGVu"},
            {"type": "thinking", "thinking": "", "signature": "b25seQ=="},
            {"type": "text", "text": "Let me look."},
            {"type": "tool_use", "id": "toolu_1", "name": "read_file",
             "input": {"path": "beans.md"}},
        ])
    );
    assert_eq!(
        body(id, &second.clone().last())["messages"][1]["content"],
        content
    );
    for number in 1..=5 {
        let canary = format!("canary-{number}");
        assert!(!next.to_string().contains(&canary), "{canary}");
    }

    // A proxy has both forms, and each goes back in its own field.
    let deltas = [
        json!({"reasoning_content": "canary-", "thinking_blocks": [
            {"type": "thinking", "thinking": "canary-", "signature": null}]}),
        json!({"reasoning_content": "thought", "provider_specific_fields": {"thinking_blocks": [
            {"type": "thinking", "thinking": "thought"}]}}),
        json!({"thinking_blocks": [{"type": "thinking", "thinking": "", "signature": "c2ln"}]}),
        json!({"thinking_blocks": [{"type": "redacted_thinking", "data": "aGlk"}]}),
        json!({"content": "", "x": "canary-6", "tool_calls": [{"index": 0, "x": "canary-7",
            "id": "call_1", "function": {"name": "read_file", "arguments": FILE}}]}),
    ];
    for id in COMPATIBLE {
        let request = offering();
        let chunks = hear(id, &request, &compatible(&deltas, "tool_calls")).await;
        assert_eq!(text_of(&chunks), "");
        let round = asked(&chunks)
            .clone()
            .answered(vec![Brought::new("Beans.")]);
        let next = body(id, &request.after(round));
        let messages = next["messages"].as_array().expect("messages");
        assert_eq!(
            messages[messages.len() - 2],
            json!({"role": "assistant", "content": null,
                "reasoning_content": "canary-thought",
                "thinking_blocks": [
                    {"type": "thinking", "thinking": "canary-thought", "signature": "c2ln"},
                    {"type": "redacted_thinking", "data": "aGlk"},
                ],
                "tool_calls": [{"id": "call_1", "type": "function", "function":
                    {"name": "read_file", "arguments": FILE}}],
            })
        );
        assert!(!next.to_string().contains("canary-6"));
        assert!(!next.to_string().contains("canary-7"));
    }
    assert!(!printed.contains("canary"), "{printed}");
    assert!(!logged().contains("canary"), "in the log");

    // All of it is in what the next request can cost at most.
    let of = |request: &ProviderRequest| estimate(request, None);
    let (none, first) = (of(&plain()), of(&request));
    let tools = ToolSet::files().definitions();
    let tools =
        tools.map(|(name, about, takes)| name.len() + about.len() + takes.to_string().len());
    let tools = tools.sum::<usize>() as u64;
    assert!(first.at_most - none.at_most >= tools + 1_024);
    assert!(first.likely - none.likely >= tools / 3 + 500);
    let written = content.to_string().len() as u64;
    let grew = of(&second).at_most - first.at_most;
    assert!(grew >= written / 2 && grew >= "Beans.".len() as u64);
    assert!(of(&second.clone().last()).at_most > of(&second).at_most);
}

/// At most four marks, and each request begins with all of the one before.
#[tokio::test]
async fn cache_breakpoints_in_rounds() {
    fn unmarked(value: &Value) -> Value {
        match value {
            Value::Object(fields) => {
                let kept = fields.iter().filter(|(name, _)| *name != "cache_control");
                Value::Object(
                    kept.map(|(name, it)| (name.clone(), unmarked(it)))
                        .collect(),
                )
            }
            Value::Array(all) => Value::Array(all.iter().map(unmarked).collect()),
            other => other.clone(),
        }
    }
    // Every block of every message, and which of them have a mark.
    let blocks = |body: &Value| -> (Vec<Value>, Vec<usize>) {
        let messages = body["messages"].as_array().expect("messages");
        let all = messages.iter().flat_map(|message| {
            let role = message["role"].clone();
            let content = message["content"].as_array().expect("blocks");
            content
                .iter()
                .map(move |block| (role.clone(), block.clone()))
        });
        let all: Vec<_> = all.collect();
        let marks = all.iter().enumerate();
        let marks = marks.filter(|(_, (_, block))| block.get("cache_control").is_some());
        let marks = marks.map(|(at, _)| at).collect();
        let all = all.iter().map(|(role, it)| json!([role, unmarked(it)]));
        (all.collect(), marks)
    };
    let id = ProviderId::Anthropic;
    let mut entries = vec![says(user(), "Which beans?")];
    for turn in 0..6 {
        entries.push(says(agent("ana"), &format!("Runner beans, {turn}.")));
        entries.push(says(user(), "Why?"));
    }
    let request = render(&viewer("ana"), &entries)
        .request("a-model")
        .offering(ToolSet::files(), Support::Yes);
    assert_eq!(request.breakpoints, [11, 12]);
    // A thread has all four of them already.
    let mut thread = request.clone();
    thread.breakpoints = vec![3, 4, 11, 12];
    let mut longest = None;
    for mut request in [request, thread] {
        let first = body(id, &request);
        let (mut before, mut marks) = blocks(&first);
        for round in 0..tools::ROUNDS_PER_REPLY {
            let path = format!(r#"{{"path":"{round}"}}"#);
            let calls = vec![("read_file", path.as_str()); 1 + round % 4];
            let asked = Asked::scripted("Let me look.", &calls).expect("calls");
            let answers = vec![Brought::new("Beans."); calls.len()];
            request = request.after(asked.answered(answers));
            let now = body(id, &request);
            for field in ["tools", "system"] {
                assert_eq!(now[field], first[field], "round {round}");
            }
            let (all, marked) = blocks(&now);
            assert!(all.starts_with(&before), "round {round}");
            assert!(marked.len() <= 4, "{marked:?}");
            // The end, for the next one, and where the last one ended, to find
            // it. And the end of the conversation, for the next message.
            assert_eq!(marked.last(), Some(&(all.len() - 1)));
            assert!(
                marked.contains(marks.last().expect("a mark")),
                "round {round}"
            );
            assert!(marked.contains(&12));
            (before, marks) = (all, marked);
            let last = body(id, &request.clone().last());
            let (all, marked) = blocks(&last);
            assert!(all.starts_with(&before) && all.len() == before.len() + 1);
            assert!(marked.is_empty());
        }
        longest = Some(request);
    }
    let request = longest.expect("there were two");

    // The other format has no marks, and the same beginning.
    for id in COMPATIBLE {
        let mut shorter = request.clone();
        let mut longer = body(id, &shorter);
        while shorter.rounds.pop().is_some() {
            let now = body(id, &shorter);
            let (all, long) = (now["messages"].as_array(), longer["messages"].as_array());
            assert!(long.expect("some").starts_with(all.expect("some")));
            longer = now;
        }
    }
}

/// A proxy gets the same marks as Anthropic, at the same places, and every text as it
/// is without them. Only a proxy, and only when it is said to.
#[test]
fn proxy_marks_in_the_request() {
    let mut entries = vec![says(user(), "Which beans?")];
    for turn in 0..6 {
        entries.push(says(agent("ana"), &format!("Runner beans, {turn}.")));
        entries.push(says(user(), "Why?"));
    }
    let request = render(&viewer("ana"), &entries)
        .request("a-model")
        .offering(ToolSet::files(), Support::Yes);
    // A thread has four of them already.
    let mut thread = request.clone();
    thread.breakpoints = vec![3, 4, 11, 12];
    // With each mark the text that it stands on, and the request without them.
    let read = |mut body: Value| {
        let mut marked = Vec::new();
        for message in body["messages"].as_array_mut().expect("messages") {
            let fields = message.as_object_mut().expect("an object");
            let mut mark = fields.remove("cache_control");
            if let Some(mark) = &mark {
                assert_eq!(
                    (&fields["role"], mark),
                    (&json!("tool"), &json!({"type": "ephemeral"}))
                );
            }
            if fields["content"].is_array() {
                let parts = fields["content"].take();
                let text = parts[0]["text"].clone();
                let expected = json!([{"type": "text", "text": text,
                    "cache_control": {"type": "ephemeral"}}]);
                assert_eq!(parts, expected, "one part, and no time");
                fields.insert("content".to_owned(), text);
                mark = Some(Value::Null);
            }
            if mark.is_some() {
                marked.push(fields["content"].as_str().expect("a text").to_owned());
            }
        }
        (body, marked)
    };
    for mut request in [request, thread] {
        for round in 0..tools::ROUNDS_PER_REPLY {
            let mut asks = request.clone();
            asks.marked = true;
            let plain = body(ProviderId::LiteLlm, &request);
            let (without, marked) = read(body(ProviderId::LiteLlm, &asks));
            assert_eq!(without, plain, "round {round}");
            let of_anthropic = body(ProviderId::Anthropic, &request);
            let of_anthropic = of_anthropic["messages"]
                .as_array()
                .expect("messages")
                .iter();
            let of_anthropic = of_anthropic.flat_map(|it| it["content"].as_array().expect("parts"));
            let there: Vec<_> = of_anthropic
                .filter(|part| part.get("cache_control").is_some())
                .map(|part| {
                    part.get("text")
                        .unwrap_or(&part["content"])
                        .as_str()
                        .expect("a text")
                })
                .collect();
            assert_eq!(marked, there, "round {round}");
            assert!((1..=4).contains(&marked.len()));

            // Nobody reads what the last one would leave behind.
            let last = asks.clone().last();
            assert_eq!(
                body(ProviderId::LiteLlm, &last),
                body(ProviderId::LiteLlm, &request.clone().last())
            );
            // The companies find it by themselves, and Anthropic has its own way.
            for id in [
                ProviderId::OpenAi,
                ProviderId::Fireworks,
                ProviderId::Anthropic,
            ] {
                assert_eq!(body(id, &asks), body(id, &request), "{id:?}");
            }
            let calls = vec![("read_file", r#"{"path":"a"}"#); 1 + round % 4];
            let asked = Asked::scripted("", &calls).expect("calls");
            let answers = (0..calls.len()).map(|at| Brought::new(format!("Beans {round} {at}.")));
            request = request.after(asked.answered(answers.collect()));
        }
    }
}

/// The role of the text around the tools is what it was.
#[test]
fn the_conversation_is_the_same_with_tools() {
    for seed in 0..20 {
        let view = render(&viewer("a"), &conversation(seed));
        let plain = view.request("a-model");
        let offered = plain.clone().offering(ToolSet::files(), Support::Unknown);
        for id in ProviderId::WITH_KEY {
            let (mut with, without) = (body(id, &offered), body(id, &plain));
            let fields = with.as_object_mut().expect("an object");
            assert!(fields.remove("tools").is_some());
            assert_eq!(with, without, "{id:?}, seed {seed}");
        }
        assert!(plain.blocks.iter().any(|it| it.role == Role::User));
    }
}

/// In every format the list of plan documents comes after the conversation, and
/// all that is before it is sent letter for letter as without it. Or a provider
/// that has the conversation in its cache would not find it again.
#[test]
fn the_list_comes_last_on_the_wire() {
    let document = Listed {
        id: "id-plan".to_owned(),
        title: "The plan".to_owned(),
        version: 1,
        written_by: Writer::User,
        after: After::default(),
        bytes: 10,
        waiting: 0,
    };
    // One for each text, with who says it. What is said in a row by the same side
    // is one message for Anthropic.
    let pieces = |messages: &Value| -> Vec<Value> {
        let messages = messages.as_array().expect("messages").iter();
        let all = messages.flat_map(|message| {
            let (role, content) = (&message["role"], &message["content"]);
            let texts = match content {
                Value::Array(texts) => texts.clone(),
                text => vec![text.clone()],
            };
            texts.into_iter().map(move |it| json!([role, it]))
        });
        all.collect()
    };
    for seed in 0..20 {
        let view = render(&viewer("a"), &conversation(seed)).request("a-model");
        let bare = view.offering(ToolSet::plan(), Support::Yes);
        let listing = bare.clone().listing(std::slice::from_ref(&document));
        for id in ProviderId::WITH_KEY {
            let (mut with, mut without) = (body(id, &listing), body(id, &bare));
            let (with_it, before) = (with["messages"].take(), without["messages"].take());
            assert_eq!(with, without, "{id:?}, seed {seed}");
            let with_it = pieces(&with_it);
            let (list, rest) = with_it.split_last().expect("some");
            assert_eq!(rest, pieces(&before), "{id:?}, seed {seed}");
            assert_eq!(list[0], "user");
            let list = list[1].to_string();
            assert!(list.contains("[Goober]: Goober's list of plan documents."));
            assert!(list.contains("The plan"), "{list}");
            let marks = list.matches("cache_control").count();
            assert_eq!(marks, 0, "{id:?}: nothing is cached up to it");
        }
    }
}
