//! A proxy on this machine, well behaved and not.

use std::time::Duration;

use serde_json::json;
use tokio::net::TcpListener;

use super::*;
use crate::context::render;
use crate::provider::http::tests::{drain, key, text_of};
use crate::provider::{Answer, Chunk, StopReason, Stub, Usage};
use crate::testing::{says, user, viewer};

const REPLY: &str = concat!(
    r#"data: {"choices":[{"index":0,"delta":{"role":"assistant","content":"Grow "}}]}"#,
    "\n\n",
    r#"data: {"choices":[{"index":0,"delta":{"content":"beans"}}]}"#,
    "\n\n",
    r#"data: {"choices":[{"index":0,"delta":{},"finish_reason":"stop"}]}"#,
    "\n\n",
    r#"data: {"choices":[],"usage":{"prompt_tokens":40,"completion_tokens":7,"total_tokens":47}}"#,
    "\n\ndata: [DONE]\n\n",
);

fn request(model: &str) -> ProviderRequest {
    render(&viewer("ana"), &[says(user(), "Hello.")])
        .request(model)
        .max_tokens(99)
}

async fn error_of(answer: Answer) -> ProviderError {
    let stub = Stub::start(vec![answer]).await;
    let sent = drain(&LiteLlm::stub(stub.address), &request("a"), &key()).await;
    sent.expect_err("refused")
}

#[tokio::test]
async fn litellm_stream() {
    let stub = Stub::start(vec![Answer::events(REPLY)]).await;
    let proxy = LiteLlm::stub(stub.address);
    for model in ["coder-large", "team/writer-small"] {
        let chunks = drain(&proxy, &request(model), &key()).await;
        let chunks = chunks.expect("a reply");
        assert_eq!(text_of(&chunks), "Grow beans");
        let usage = Usage {
            input_tokens: Some(40),
            cache_read_tokens: Some(0),
            cache_write_tokens: Some(0),
            output_tokens: Some(7),
            regional: false,
        };
        assert_eq!(
            chunks[chunks.len() - 2..],
            [Chunk::Usage(usage), Chunk::Done(StopReason::EndTurn)]
        );
    }
    let seen = stub.seen();
    assert!(seen[0].head.starts_with("POST /v1/chat/completions HTTP"));
    let system = request("a").system.join("\n\n");
    assert_eq!(
        seen[0].json(),
        json!({
            "model": "coder-large",
            "max_tokens": 99,
            "stream": true,
            "stream_options": {"include_usage": true},
            "messages": [
                {"role": "system", "content": system},
                {"role": "user", "content": "[@pat]: Hello.\n"},
            ],
        })
    );
    assert_eq!(seen[1].json()["model"], "team/writer-small");

    let limited = Answer::status(429, "retry-after: 3600\r\n", "{}");
    let retry_after = Some(Duration::from_secs(3600));
    let error = error_of(limited).await;
    assert_eq!(error, ProviderError::RateLimited { retry_after });
}

/// With the words of LiteLLM's own list of errors.
#[tokio::test]
async fn litellm_errors() {
    let error = |kind: &str, param: &str, code: &str, message: &str| {
        json!({"error": {"type": kind, "param": param, "code": code, "message": message}})
            .to_string()
    };
    let throttled = ProviderError::RateLimited { retry_after: None };
    for (status, body, expected) in [
        (
            401,
            error("token_not_found_in_db", "key", "401", "no"),
            ProviderError::Auth,
        ),
        (
            422,
            error("budget_exceeded", "", "422", "Budget has been exceeded!"),
            ProviderError::Billing,
        ),
        (
            429,
            error("budget_exceeded", "", "429", "Budget has been exceeded!"),
            ProviderError::Billing,
        ),
        (
            403,
            error("key_model_access_denied", "model", "403", "no"),
            ProviderError::ModelNotFound,
        ),
        (
            400,
            error(
                "invalid_request_error",
                "model",
                "400",
                "Invalid model name",
            ),
            ProviderError::ModelNotFound,
        ),
        (
            400,
            error(
                "",
                "",
                "400",
                "litellm.ContextWindowExceededError: OpenAIException - too long",
            ),
            ProviderError::ContextFull,
        ),
        (
            400,
            error("bad_request_error", "messages", "400", "no"),
            ProviderError::Rejected { status: 400 },
        ),
        (
            500,
            error("internal_server_error", "", "500", "Connection error."),
            ProviderError::Server { status: 500 },
        ),
    ] {
        assert_eq!(
            error_of(Answer::status(status, "", &body)).await,
            expected,
            "{body}"
        );
        // After the first word of a reply the status is in the code only.
        let events = format!("data: {body}\n\n");
        let stub = Stub::start(vec![Answer::events(&events)]).await;
        let chunks = drain(&LiteLlm::stub(stub.address), &request("a"), &key()).await;
        assert_eq!(chunks, Ok(vec![Chunk::Error(expected)]), "{body}");
    }
    let body = error("throttling_error", "", "429", "Rate limit exceeded for x");
    assert_eq!(error_of(Answer::status(429, "", &body)).await, throttled);
    // A code that is no status says nothing.
    for code in [json!("200"), json!(7), json!(null), json!("x")] {
        let events = format!("data: {}\n\n", json!({"error": {"code": code}}));
        let stub = Stub::start(vec![Answer::events(&events)]).await;
        let chunks = drain(&LiteLlm::stub(stub.address), &request("a"), &key()).await;
        assert_eq!(chunks, Ok(vec![Chunk::Error(ProviderError::Interrupted)]));
    }
}

#[tokio::test]
async fn a_proxy_without_a_key_gets_no_header() {
    let stub = Stub::start(vec![Answer::events(REPLY)]).await;
    let proxy = LiteLlm::stub(stub.address);
    let none = Secret::new(String::new());
    drain(&proxy, &request("a"), &none).await.expect("a reply");
    drain(&proxy, &request("a"), &key()).await.expect("a reply");
    let seen = stub.seen();
    assert_eq!(seen[0].header("authorization"), None);
    assert!(!seen[0].head.to_ascii_lowercase().contains("bearer"));
    assert!(seen[1].header("authorization").is_some());
}

/// `localhost` is 127.0.0.1, also where the system would say `::1` first and
/// another program listens there.
#[tokio::test]
async fn litellm_loopback_literal() {
    let (stub, other) = loop {
        let stub = Stub::start(vec![Answer::events(REPLY)]).await;
        // Somebody else on this machine can have the port there already.
        if let Ok(other) = TcpListener::bind(("::1", stub.address.port())).await {
            break (stub, other);
        }
    };
    let port = stub.address.port();
    let proxy = LiteLlm::at(&format!("http://localhost:{port}"));
    let chunks = drain(&proxy, &request("a"), &key()).await;
    assert_eq!(text_of(&chunks.expect("a reply")), "Grow beans");
    assert_eq!(stub.count(), 1);
    let nobody = tokio::time::timeout(Duration::from_millis(200), other.accept()).await;
    assert!(nobody.is_err(), "somebody connected to ::1");

    // Nor when nobody answers at 127.0.0.1.
    let other = TcpListener::bind("[::1]:0").await.expect("binds");
    let port = other.local_addr().expect("an address").port();
    if std::net::TcpListener::bind(("127.0.0.1", port)).is_ok() {
        let proxy = LiteLlm::at(&format!("http://localhost:{port}")).in_a_hurry();
        let sent = drain(&proxy, &request("a"), &key()).await;
        assert_eq!(sent, Err(ProviderError::Unreachable));
        let nobody = tokio::time::timeout(Duration::from_millis(200), other.accept()).await;
        assert!(nobody.is_err(), "somebody connected to ::1");
    }
    // Who wants that one says so.
    let proxy = LiteLlm::at(&format!("http://[::1]:{port}"));
    let (request, key) = (request("a"), key());
    tokio::select! {
        _ = drain(&proxy, &request, &key) => panic!("nobody answers"),
        connected = other.accept() => drop(connected.expect("a connection")),
    }
}

#[tokio::test]
async fn litellm_redirects_are_not_followed() {
    let elsewhere = Stub::start(vec![Answer::events(REPLY)]).await;
    let location = format!("location: http://{}/\r\n", elsewhere.address);
    let stub = Stub::start(vec![Answer::status(307, &location, "")]).await;
    let proxy = LiteLlm::stub(stub.address);
    let redirected = ProviderError::Redirected { status: 307 };
    let sent = drain(&proxy, &request("a"), &key()).await;
    assert_eq!(sent, Err(redirected));
    assert_eq!(proxy.models(&key()).await, Err(redirected));
    assert_eq!((stub.count(), elsewhere.count()), (2, 0));
}

#[tokio::test]
async fn litellm_models() {
    let body = json!({"object": "list", "data": [
        {"id": "coder-large", "object": "model", "created": 1, "owned_by": "openai"},
        {"object": "model"},
        {"id": 7},
        {"id": "<b>bold</b>\u{202e}"},
    ]});
    let stub = Stub::start(vec![Answer::status(200, "", &body.to_string())]).await;
    let found = LiteLlm::stub(stub.address).models(&key()).await;
    let found = found.expect("a list");
    // What the names may look like is for whoever uses them to say.
    assert_eq!(found.names, ["coder-large", "<b>bold</b>\u{202e}"]);
    assert_eq!(found.left_out, 2);
    let seen = &stub.seen()[0];
    assert!(
        seen.head.starts_with("GET /v1/models HTTP"),
        "{}",
        seen.head
    );
    assert!(seen.header("authorization").is_some());

    for nonsense in ["", "[]", "{}", r#"{"data":{}}"#, "<html>"] {
        let stub = Stub::start(vec![Answer::status(200, "", nonsense)]).await;
        let found = LiteLlm::stub(stub.address).models(&key()).await;
        assert_eq!(found, Err(ProviderError::BadResponse), "{nonsense}");
    }
    // Asked once, whatever comes of it.
    let stub = Stub::start(vec![Answer::status(429, "", "{}")]).await;
    let found = LiteLlm::stub(stub.address).models(&key()).await;
    assert!(found.is_err());
    assert_eq!(stub.count(), 1);
}

#[tokio::test]
async fn litellm_says_which_models_can_use_tools() {
    let model = |name: Value, can: Value| {
        json!({"model_name": name, "litellm_params": {"model": "x"},
               "model_info": {"id": "1", "supports_function_calling": can}})
    };
    let body = json!({"data": [
        model(json!("can"), json!(true)),
        model(json!("can-not"), json!(false)),
        // Nobody told the proxy.
        model(json!("unknown"), json!(null)),
        {"model_name": "nothing"},
        // Two behind one name, and one of them can.
        model(json!("both"), json!(false)),
        model(json!("both"), json!(true)),
        model(json!("both"), json!(false)),
        model(json!(7), json!(true)),
        model(json!("words"), json!("true")),
    ]});
    let stub = Stub::start(vec![Answer::status(200, "", &body.to_string())]).await;
    let found = LiteLlm::stub(stub.address).can_use_tools(&key()).await;
    let found: Vec<_> = found.expect("a list").into_iter().collect();
    let found: Vec<_> = found.iter().map(|(it, can)| (it.as_str(), *can)).collect();
    assert_eq!(found, [("both", true), ("can", true), ("can-not", false)]);
    let seen = &stub.seen()[0];
    assert!(seen.head.starts_with("GET /v1/model/info HTTP"));
    assert!(seen.header("authorization").is_some());

    // Most keys may not ask, and then nothing is known.
    for (status, body, expected) in [
        (403, "{}", ProviderError::Auth),
        (404, "", ProviderError::ModelNotFound),
        (200, "[]", ProviderError::BadResponse),
        (200, r#"{"data":7}"#, ProviderError::BadResponse),
    ] {
        let stub = Stub::start(vec![Answer::status(status, "", body)]).await;
        let found = LiteLlm::stub(stub.address).can_use_tools(&key()).await;
        assert_eq!(found, Err(expected));
        assert_eq!(stub.count(), 1, "asked once");
    }
    let many: Vec<_> = (0..5_000)
        .map(|n| model(json!(format!("m{n}")), json!(true)))
        .collect();
    let body = json!({"data": many}).to_string();
    let stub = Stub::start(vec![Answer::status(200, "", &body)]).await;
    let found = LiteLlm::stub(stub.address).can_use_tools(&key()).await;
    assert_eq!(found.map(|it| it.len()), Ok(LiteLlm::MOST_MODELS));
}

/// Which models get marks, by what the proxy says about them.
#[tokio::test]
async fn proxy_marks_only_what_is_known_to_be_anthropics() {
    let model = |name: &str, provider: &str, key: &str| {
        json!({"model_name": name, "litellm_params": {"model": key},
               "model_info": {"litellm_provider": provider, "key": key}})
    };
    let mut never = model("never", "anthropic", "claude-x");
    never["model_info"]["supports_prompt_caching"] = json!(false);
    let mut by_path = model("by-path", "bedrock", "arn:x");
    by_path["litellm_params"]["model"] = json!("bedrock/us.anthropic.claude-sonnet-5");
    let body = json!({"data": [
        model("mine", "anthropic", "claude-sonnet-5"),
        model("vertex", "vertex_ai-anthropic_models", "claude-sonnet-5"),
        model("bedrock", "bedrock_converse", "eu.anthropic.claude-sonnet-5-v1:0"),
        by_path,
        // Its name proves nothing.
        model("claude-sonnet-5", "openai", "gpt-5.4"),
        model("anthropic/claude", "openai", "anthropic/claude"),
        model("nova", "bedrock_converse", "amazon.nova-pro-v1:0"),
        model("not-anthropic", "bedrock", "anthropical.x"),
        never,
        // Two behind one name, and only one of them is.
        model("both", "anthropic", "claude-sonnet-5"),
        model("both", "openai", "gpt-5.4"),
        // Two that are.
        model("twice", "anthropic", "claude-sonnet-5"),
        model("twice", "bedrock", "anthropic.claude-sonnet-5"),
        {"model_name": "nothing"},
        {"model_name": 7, "model_info": {"litellm_provider": "anthropic"}},
        {"model_name": "odd", "model_info": {"litellm_provider": ["anthropic"]}},
        {"model_name": "odder", "model_info": "anthropic"},
    ]});
    let stub = Stub::start(vec![Answer::status(200, "", &body.to_string())]).await;
    let proxy = LiteLlm::stub(stub.address);
    for (name, expected) in [
        ("mine", true),
        ("vertex", true),
        ("bedrock", true),
        ("by-path", true),
        ("twice", true),
        ("claude-sonnet-5", false),
        ("anthropic/claude", false),
        ("nova", false),
        ("not-anthropic", false),
        ("never", false),
        ("both", false),
        ("nothing", false),
        ("odd", false),
        ("odder", false),
        ("claude-of-which-it-says-nothing", false),
    ] {
        assert_eq!(proxy.is_marked(name, &key()).await, expected, "{name}");
    }
    assert_eq!(stub.count(), 1, "asked once");
    assert!(stub.seen()[0].head.starts_with("GET /v1/model/info HTTP"));

    // One that has refused them gets no more, and the others stay.
    proxy.leave_unmarked("mine").await;
    assert!(!proxy.is_marked("mine", &key()).await);
    assert!(proxy.is_marked("vertex", &key()).await);
}

/// A proxy that says nothing about its models is not asked again and again, and is no
/// error.
#[tokio::test]
async fn proxy_marks_nothing_when_nothing_is_known() {
    let huge = format!(r#"{{"data":[],"x":"{}"}}"#, "x".repeat(2 << 20));
    for (status, body) in [
        (403, "{}"),
        (404, ""),
        (500, "{}"),
        (200, "[]"),
        (200, "not json"),
        (200, r#"{"data":7}"#),
        (200, &huge),
    ] {
        let stub = Stub::start(vec![Answer::status(status, "", body)]).await;
        let proxy = LiteLlm::stub(stub.address);
        assert!(!proxy.is_marked("claude-sonnet-5", &key()).await);
        proxy.leave_unmarked("claude-sonnet-5").await;
        assert!(!proxy.is_marked("claude-sonnet-5", &key()).await);
        assert_eq!(stub.count(), 1, "{status}");
    }

    // It was still starting. Some time later it is asked again, and then it has said it.
    let about =
        json!({"data": [{"model_name": "mine", "model_info": {"litellm_provider": "anthropic"}}]});
    let stub = Stub::start(vec![
        Answer::status(503, "", ""),
        Answer::status(200, "", &about.to_string()),
    ])
    .await;
    let proxy = LiteLlm::stub(stub.address);
    let again = async |at: Instant| {
        let mut marked = proxy.marked.lock().await;
        marked.as_mut().and_then(|it| it.again.replace(at))
    };
    let before = Instant::now();
    assert!(!proxy.is_marked("mine", &key()).await);
    let then = again(Instant::now()).await.expect("it is asked again");
    assert!(then >= before + LiteLlm::REST);
    assert!(proxy.is_marked("mine", &key()).await);
    assert!(
        proxy
            .marked
            .lock()
            .await
            .as_ref()
            .is_some_and(|it| it.again.is_none())
    );
    assert!(proxy.is_marked("mine", &key()).await);
    assert_eq!(stub.count(), 2);

    // Whoever looks at the models of the proxy can choose one that it didn't have
    // before, so it is asked again.
    let about =
        json!({"data": [{"model_name": "new", "model_info": {"litellm_provider": "anthropic"}}]});
    let stub = Stub::start(vec![
        Answer::status(200, "", r#"{"data":[]}"#),
        Answer::status(200, "", r#"{"data":[{"id":"new"}]}"#),
        Answer::status(200, "", &about.to_string()),
    ])
    .await;
    let proxy = LiteLlm::stub(stub.address);
    assert!(!proxy.is_marked("new", &key()).await);
    assert!(proxy.models(&key()).await.is_ok());
    assert!(proxy.is_marked("new", &key()).await);
    assert_eq!(stub.count(), 3);
}

/// One that takes the question and never answers holds one request back, and only for
/// a moment.
#[tokio::test]
async fn proxy_marks_wait_for_nobody() {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await;
    let listener = listener.expect("binds");
    let proxy = LiteLlm::stub(listener.local_addr().expect("an address"));
    let asks = async {
        let first = proxy.is_marked("claude-sonnet-5", &key()).await;
        (first, proxy.is_marked("claude-sonnet-5", &key()).await)
    };
    // Far less than the other questions to a proxy may take.
    let done = tokio::time::timeout(std::time::Duration::from_secs(25), asks).await;
    assert_eq!(done, Ok((false, false)));
    let connections = async {
        let mut count = 0;
        while listener.accept().await.is_ok() {
            count += 1;
            if count == 2 {
                break;
            }
        }
    };
    let second = tokio::time::timeout(std::time::Duration::from_millis(300), connections).await;
    assert!(second.is_err(), "asked once");
}

#[tokio::test]
async fn provider_hostile_answer_in_a_list() {
    let many: Vec<_> = (0..5_000).map(|n| json!({"id": format!("m{n}")})).collect();
    let body = json!({"data": many}).to_string();
    let stub = Stub::start(vec![Answer::status(200, "", &body)]).await;
    let found = LiteLlm::stub(stub.address).models(&key()).await;
    let found = found.expect("a list");
    assert_eq!(found.names.len(), LiteLlm::MOST_MODELS);
    assert_eq!(found.left_out, 5_000 - LiteLlm::MOST_MODELS);

    // It ends nowhere, and is given up after a mebibyte.
    let mut pieces = vec![Answer::stream(r#"{"data":["#)];
    pieces.extend(vec![br#"{"id":"again"},"#.repeat(4_096); 200]);
    let stub = Stub::start(vec![Answer::Pieces(pieces)]).await;
    let found = LiteLlm::stub(stub.address).models(&key()).await;
    assert_eq!(found, Err(ProviderError::BadResponse));
}

/// Never silent, and never a reply.
#[tokio::test]
async fn provider_hostile_answer_without_an_end() {
    let plenty = Duration::from_secs(3_600);
    for noise in [": still here\n", "\n\n\n\n", "data: {}\n\n", "event: x\n\n"] {
        let mut pieces = vec![Answer::stream("")];
        pieces.extend(vec![noise.repeat(1_000).into_bytes(); 1_000]);
        // By size.
        let stub = Stub::start(vec![Answer::Pieces(pieces.clone())]).await;
        let proxy = LiteLlm::stub(stub.address).at_most(plenty, 64 * 1024);
        let chunks = drain(&proxy, &request("a"), &key()).await;
        let too_much = Chunk::Error(ProviderError::BadResponse);
        assert_eq!(chunks, Ok(vec![too_much]), "{noise:?}");
        // By time.
        let stub = Stub::start(vec![Answer::Pieces(pieces)]).await;
        let proxy = LiteLlm::stub(stub.address).at_most(Duration::from_millis(60), usize::MAX);
        match drain(&proxy, &request("a"), &key()).await {
            Ok(chunks) => assert_eq!(chunks, [Chunk::Error(ProviderError::TimedOut)], "{noise:?}"),
            // On a busy machine, before the reply had begun.
            Err(error) => assert_eq!(error, ProviderError::TimedOut, "{noise:?}"),
        }
    }
    // Not even a head.
    let stub = Stub::start(vec![Answer::Hang(b"HTTP/1.1 200 OK\r\nx: ".to_vec())]).await;
    let proxy = LiteLlm::stub(stub.address).at_most(Duration::from_millis(60), usize::MAX);
    let sent = drain(&proxy, &request("a"), &key()).await;
    assert_eq!(sent, Err(ProviderError::TimedOut));
}
