//! What goes over the wire, against a server on this machine.

use std::io;
use std::net::SocketAddr;
use std::path::Path;
use std::sync::{Arc, Mutex, OnceLock};
use std::time::Instant;

use tracing_subscriber::fmt::MakeWriter;

use super::*;
use crate::context::render;
use crate::provider::{
    Answer, Anthropic, ChatProvider, Fireworks, LiteLlm, OpenAi, ProviderRequest, StopReason, Stub,
};
use crate::testing::{agent, conversation, says, user, viewer};

const KEY: &str = "sk-canary-0123456789-not-a-real-key";
const PROMPT: &str = "canary prompt about beans";

pub(in crate::provider) fn key() -> Secret {
    Secret::new(KEY.to_owned())
}

/// Reads a whole reply.
pub(in crate::provider) async fn drain(
    provider: &dyn ChatProvider,
    request: &ProviderRequest,
    key: &Secret,
) -> Result<Vec<Chunk>, ProviderError> {
    let mut stream = provider.stream(request, key).await?;
    let mut chunks = Vec::new();
    while let Some(chunk) = stream.next().await {
        chunks.push(chunk);
    }
    assert_eq!(stream.next().await, None, "it stays ended");
    Ok(chunks)
}

pub(in crate::provider) fn text_of(chunks: &[Chunk]) -> String {
    chunks
        .iter()
        .filter_map(|chunk| match chunk {
            Chunk::Text(text) => Some(text.as_str()),
            _ => None,
        })
        .collect()
}

fn all(address: SocketAddr) -> [Box<dyn ChatProvider>; 4] {
    [
        Box::new(Anthropic::stub(address)),
        Box::new(OpenAi::stub(address)),
        Box::new(Fireworks::stub(address)),
        Box::new(LiteLlm::stub(address)),
    ]
}

fn request() -> ProviderRequest {
    render(&viewer("ana"), &[says(user(), PROMPT)]).request("a-model")
}

/// A complete reply that says "beans", in the words of a provider.
fn good(id: ProviderId) -> &'static str {
    match id {
        ProviderId::Anthropic => concat!(
            r#"data: {"type":"message_start","message":{"usage":{"input_tokens":3}}}"#,
            "\n\n",
            r#"data: {"type":"content_block_delta","delta":{"type":"text_delta","text":"beans"}}"#,
            "\n\n",
            r#"data: {"type":"message_delta","delta":{"stop_reason":"end_turn"},"usage":{"output_tokens":5}}"#,
            "\n\n",
            r#"data: {"type":"message_stop"}"#,
            "\n\n",
        ),
        ProviderId::OpenAi | ProviderId::Fireworks | ProviderId::LiteLlm => concat!(
            r#"data: {"choices":[{"delta":{"content":"beans"},"finish_reason":"stop"}]}"#,
            "\n\n",
            r#"data: {"choices":[],"usage":{"prompt_tokens":3,"completion_tokens":5}}"#,
            "\n\ndata: [DONE]\n\n",
        ),
    }
}

/// Sends one request to a server that answers like this. Returns the result
/// and how many requests came in.
async fn ask(
    provider: ProviderId,
    answers: Vec<Answer>,
) -> (Result<Vec<Chunk>, ProviderError>, usize) {
    let stub = Stub::start(answers).await;
    let providers = all(stub.address);
    let provider = providers
        .iter()
        .find(|p| p.id() == provider)
        .expect("one of them");
    let result = drain(provider.as_ref(), &request(), &key()).await;
    (result, stub.count())
}

#[tokio::test]
async fn rate_limit_retry() {
    for id in ProviderId::ALL {
        let limited = |headers: &str| Answer::status(429, headers, "{}");
        let good = Answer::events(good(id));

        // Never better: the first try and two more.
        let (result, count) = ask(id, vec![limited("retry-after: 0\r\n")]).await;
        let retry_after = Some(Duration::ZERO);
        assert_eq!(result, Err(ProviderError::RateLimited { retry_after }));
        assert_eq!(count, 3);

        // Better at the last try.
        let answers = vec![limited(""), limited("retry-after: soon\r\n"), good.clone()];
        let (result, count) = ask(id, answers).await;
        assert_eq!(text_of(&result.expect("a reply")), "beans");
        assert_eq!(count, 3);

        // The wait the provider asks for is kept.
        let start = Instant::now();
        let (result, count) = ask(id, vec![limited("retry-after: 1\r\n"), good]).await;
        result.expect("a reply");
        assert_eq!(count, 2);
        assert!(start.elapsed() >= Duration::from_secs(1));

        // Too long to sit through: the caller gets to know at once.
        let (result, count) = ask(id, vec![limited("retry-after: 3600\r\n")]).await;
        let retry_after = Some(Duration::from_secs(3600));
        assert_eq!(result, Err(ProviderError::RateLimited { retry_after }));
        assert_eq!(count, 1);
    }
}

#[test]
fn waits_grow_and_stay_bounded() {
    for times in 0..RETRY.times {
        let plain = RETRY.first_wait * 2_u32.pow(times);
        for _ in 0..100 {
            let wait = jitter(plain);
            assert!(wait >= plain && wait <= plain + plain / 4);
        }
    }
    assert_eq!(RETRY.times, 2);
}

/// Only what cannot have cost anything is sent again.
#[tokio::test]
async fn retries_never_pay_twice() {
    let id = ProviderId::Anthropic;
    for (answer, error, count) in [
        (
            Answer::status(503, "", ""),
            ProviderError::Overloaded { retry_after: None },
            3,
        ),
        (
            Answer::status(529, "", ""),
            ProviderError::Overloaded { retry_after: None },
            3,
        ),
        // The provider may have done the work before it failed.
        (
            Answer::status(500, "", ""),
            ProviderError::Server { status: 500 },
            1,
        ),
        (
            Answer::status(504, "", ""),
            ProviderError::Server { status: 504 },
            1,
        ),
        (Answer::Close, ProviderError::Interrupted, 1),
        (Answer::Hang(Vec::new()), ProviderError::TimedOut, 1),
    ] {
        let (result, seen) = ask(id, vec![answer]).await;
        assert_eq!((result, seen), (Err(error), count));
    }

    // Once a reply has begun, its end is final.
    let start =
        "data: {\"type\":\"message_start\",\"message\":{\"usage\":{\"input_tokens\":3}}}\n\n";
    let overloaded = format!(
        "{start}data: {}\n\n",
        r#"{"type":"error","error":{"type":"overloaded_error"}}"#
    );
    for (answer, error) in [
        (Answer::events(start), ProviderError::Interrupted),
        (Answer::events_then_hang(start), ProviderError::TimedOut),
        (
            Answer::events(&overloaded),
            ProviderError::Overloaded { retry_after: None },
        ),
    ] {
        let (result, seen) = ask(id, vec![answer, Answer::events(good(id))]).await;
        let chunks = result.expect("begins");
        assert_eq!(chunks.last(), Some(&Chunk::Error(error)));
        assert_eq!(seen, 1);
    }
}

#[tokio::test]
async fn unreachable_is_tried_again_and_reported() {
    let address = {
        let listener = std::net::TcpListener::bind("127.0.0.1:0").expect("binds");
        listener.local_addr().expect("an address")
    };
    let provider = Anthropic::stub(address);
    let start = Instant::now();
    let result = provider.stream(&request(), &key()).await.map(|_| ());
    assert_eq!(result, Err(ProviderError::Unreachable));
    assert!(start.elapsed() >= Duration::from_millis(30), "waited twice");
}

#[tokio::test]
async fn no_redirect() {
    let elsewhere = Stub::start(vec![Answer::events(good(ProviderId::Anthropic))]).await;
    for status in [301, 302, 303, 307, 308] {
        let location = format!("location: http://{}/\r\n", elsewhere.address);
        for id in ProviderId::ALL {
            let (result, count) = ask(id, vec![Answer::status(status, &location, "")]).await;
            assert_eq!(result, Err(ProviderError::Redirected { status }));
            assert_eq!(count, 1);
        }
    }
    assert_eq!(elsewhere.count(), 0, "nobody went there");
}

#[tokio::test]
async fn origins_fixed() {
    // What a normal build talks to.
    for (id, url) in [
        (
            ProviderId::Anthropic,
            "https://api.anthropic.com/v1/messages",
        ),
        (
            ProviderId::OpenAi,
            "https://api.openai.com/v1/chat/completions",
        ),
        (
            ProviderId::Fireworks,
            "https://api.fireworks.ai/inference/v1/chat/completions",
        ),
    ] {
        let http = Http::new(id).expect("a client");
        assert_eq!((http.id(), http.url.as_str()), (id, url));
    }
    assert!(Http::new(ProviderId::LiteLlm).is_err(), "it has no address");

    // Its client refuses anything but https.
    let stub = Stub::start(vec![Answer::status(200, "", "")]).await;
    let sent = client(Names::OfTheWorld, true, READ_TIMEOUT)
        .expect("a client")
        .get(format!("http://{}/", stub.address))
        .send()
        .await;
    assert!(sent.is_err());
    assert_eq!(stub.count(), 0);

    // No other address is written anywhere, and nothing is read from the
    // environment. Constructors that take an address are for tests only.
    let mut addresses = 0;
    for (name, text) in sources(&Path::new(env!("CARGO_MANIFEST_DIR")).join("src")) {
        // The second has the rules for the address that a user types, and leads
        // `localhost` to the one address it stands for.
        if name.ends_with("_tests.rs") || name == "address.rs" {
            continue;
        }
        let code = text.split("#[cfg(test)]\nmod tests {").next().expect("one");
        let lines: Vec<_> = code.lines().map(str::trim).collect();
        for (index, line) in lines.iter().enumerate() {
            let comment = line.starts_with("//");
            let for_tests = || {
                let start = lines[..index].iter().rposition(|l| l.contains("fn "));
                lines[start.map_or(0, |s| s.saturating_sub(1))..index].contains(&"#[cfg(test)]")
            };
            if line.contains("://") && !comment {
                if line.starts_with("const ") && name == "http.rs" {
                    addresses += 1;
                } else {
                    assert!(for_tests(), "{name}: {line}");
                }
            }
            if line.contains("SocketAddr") && !comment && name != "stub.rs" {
                assert_eq!(lines[index - 1], "#[cfg(test)]", "{name}: {line}");
            }
            assert!(comment || !line.contains("env::"), "{name}: {line}");
        }
    }
    assert_eq!(addresses, 3);
}

fn sources(dir: &Path) -> Vec<(String, String)> {
    let mut found = Vec::new();
    for entry in std::fs::read_dir(dir).expect("the sources") {
        let path = entry.expect("an entry").path();
        if path.is_dir() {
            found.extend(sources(&path));
        } else {
            let name = path.file_name().expect("a name").to_string_lossy();
            let text = std::fs::read_to_string(&path).expect("text");
            found.push((name.into_owned(), text));
        }
    }
    found
}

#[tokio::test]
async fn no_tools() {
    let stub = Stub::start(vec![Answer::status(400, "", "")]).await;
    for provider in all(stub.address) {
        for seed in 0..20 {
            let view = render(&viewer("a"), &conversation(seed));
            for request in [
                view.clone().request("a-model"),
                view.draft("a-model", "Go."),
            ] {
                let refused = provider.stream(&request, &key()).await.map(|_| ());
                assert_eq!(refused, Err(ProviderError::Rejected { status: 400 }));
            }
        }
    }
    let seen = stub.seen();
    assert_eq!(seen.len(), ProviderId::ALL.len() * 20 * 2);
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
    for request in seen {
        let body = request.json();
        for field in body.as_object().expect("an object").keys() {
            assert!(allowed.contains(&field.as_str()), "{field}");
        }
        for message in body["messages"].as_array().expect("messages") {
            let fields: Vec<_> = message.as_object().expect("an object").keys().collect();
            assert_eq!(fields, ["content", "role"]);
        }
    }
}

/// Everything that anyone logs while this test binary runs.
#[derive(Clone, Default)]
struct Log(Arc<Mutex<Vec<u8>>>);

impl io::Write for Log {
    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        self.0.lock().expect("no panic").extend_from_slice(bytes);
        Ok(bytes.len())
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

impl<'a> MakeWriter<'a> for Log {
    type Writer = Self;

    fn make_writer(&'a self) -> Self {
        self.clone()
    }
}

fn log() -> &'static Log {
    static LOG: OnceLock<Log> = OnceLock::new();
    LOG.get_or_init(|| {
        let log = Log::default();
        let subscriber = tracing_subscriber::fmt()
            .with_max_level(tracing::Level::TRACE)
            .with_writer(log.clone())
            .finish();
        tracing::subscriber::set_global_default(subscriber).expect("the only one");
        tracing_log::LogTracer::init().expect("the only one");
        log
    })
}

#[tokio::test]
async fn no_key_in_logs() {
    let log = log();
    // Providers that send everything back: in an error's every field, in a
    // header, and in the middle of a reply.
    let echo = format!(
        r#"{{"error":{{"type":"{KEY}","code":"{KEY}","message":"bad key {KEY}, {PROMPT}","details":{{"error_code":"{KEY}"}}}}}}"#
    );
    let header = format!("retry-after: 0\r\nx-echo: {KEY}\r\n");
    let mut printed = String::new();
    for id in ProviderId::ALL {
        for status in [302, 400, 401, 404, 429, 500, 503] {
            let (result, _) = ask(id, vec![Answer::status(status, &header, &echo)]).await;
            let error = result.expect_err("refused");
            printed += &format!("{error} {error:?} {error:#?} {}", error.code());
        }
        for event in [format!("data: {echo}\n\n"), format!("data: {KEY}\n\n")] {
            let (result, _) = ask(id, vec![Answer::events(&event)]).await;
            printed += &format!("{result:?}");
        }
        let (result, _) = ask(id, vec![Answer::Close]).await;
        printed += &format!("{result:?}");
    }

    let stub = Stub::start(vec![Answer::events(good(ProviderId::Anthropic))]).await;
    for provider in all(stub.address) {
        let _ = drain(provider.as_ref(), &request(), &key()).await;
    }
    // The key did go out, once, in the one header for it and nowhere else.
    let seen = stub.seen();
    for (request, name, value) in [
        (&seen[0], "x-api-key", KEY.to_owned()),
        (&seen[1], "authorization", format!("Bearer {KEY}")),
        (&seen[2], "authorization", format!("Bearer {KEY}")),
        (&seen[3], "authorization", format!("Bearer {KEY}")),
    ] {
        assert_eq!(request.header(name), Some(value.as_str()));
        assert_eq!(request.head.matches(KEY).count(), 1);
        assert!(!String::from_utf8_lossy(&request.body).contains(KEY));
    }
    let http = Http::stub(ProviderId::OpenAi, stub.address);
    printed += &format!("{:?}", http.request(Vec::new(), &key()).expect("builds"));
    printed += &format!("{:?}", auth(ProviderId::Anthropic, &key()));

    // Keys that cannot be sent.
    for bad in [
        format!("{KEY}\n"),
        format!("{KEY}\u{e9}"),
        format!("{KEY}\r\nx: y"),
    ] {
        for id in ProviderId::ALL {
            let error = auth(id, &Secret::new(bad.clone())).expect_err("no header");
            assert_eq!(error, ProviderError::BadKey);
        }
    }

    let logged = String::from_utf8_lossy(&log.0.lock().expect("no panic")).into_owned();
    // The client's own logging was on, through both of the ways it logs.
    assert!(logged.contains("hyper_util"), "nothing from hyper");
    assert!(logged.contains("reqwest"), "nothing from reqwest");
    assert!(logged.contains("trying again"), "nothing from us");
    for secret in [KEY, "canary-0123456789", PROMPT] {
        assert!(!printed.contains(secret), "printed: {printed}");
        assert!(!logged.contains(secret), "logged");
    }
}

#[tokio::test]
async fn errors_by_status_and_code() {
    let coded = |code: &str| format!(r#"{{"error":{{"type":"x","code":"{code}"}}}}"#);
    let typed = |kind: &str| format!(r#"{{"error":{{"type":"{kind}","message":"no"}}}}"#);
    let retry_after = None;
    for (status, body, error) in [
        (400, String::new(), ProviderError::Rejected { status: 400 }),
        (400, "<html>".to_owned(), ProviderError::Rejected { status: 400 }),
        (400, coded("context_length_exceeded"), ProviderError::ContextFull),
        (
            400,
            r#"{"error":{"type":"invalid_request_error","message":"prompt is too long: 1 > 0"}}"#
                .to_owned(),
            ProviderError::ContextFull,
        ),
        (401, String::new(), ProviderError::Auth),
        (402, String::new(), ProviderError::Billing),
        (403, String::new(), ProviderError::Auth),
        (404, String::new(), ProviderError::ModelNotFound),
        (408, String::new(), ProviderError::TimedOut),
        (412, String::new(), ProviderError::Billing),
        (413, String::new(), ProviderError::ContextFull),
        (429, typed("rate_limit_error"), ProviderError::RateLimited { retry_after }),
        // Waiting does not fill an empty account.
        (429, coded("credit_balance_exhausted"), ProviderError::Billing),
        (
            429,
            r#"{"error":{"type":"rate_limit_error","details":{"error_code":"enforced_spend_limit_reached"}}}"#
                .to_owned(),
            ProviderError::Billing,
        ),
        (500, typed("api_error"), ProviderError::Server { status: 500 }),
        (529, typed("overloaded_error"), ProviderError::Overloaded { retry_after }),
    ] {
        let (result, _) = ask(ProviderId::OpenAi, vec![Answer::status(status, "", &body)]).await;
        assert_eq!(result, Err(error), "{status} {body}");
    }
    // An endless error is read in part only.
    let long = "x".repeat(2 * MAX_ERROR_BODY);
    let (result, _) = ask(ProviderId::OpenAi, vec![Answer::status(400, "", &long)]).await;
    assert_eq!(result, Err(ProviderError::Rejected { status: 400 }));
}

#[tokio::test]
async fn a_reply_can_come_in_any_pieces() {
    let id = ProviderId::Anthropic;
    let events = good(id)
        .replace("beans", "gr\u{fc}ne Bohnen \u{1f331}")
        .replace("\n\n", "\r\n\r\n");
    let bytes = Answer::stream(&events);
    // One byte at a time, and so in the middle of every character.
    let pieces = bytes.iter().map(|byte| vec![*byte]).collect();
    let (result, _) = ask(id, vec![Answer::Pieces(pieces)]).await;
    let chunks = result.expect("a reply");
    assert_eq!(text_of(&chunks), "gr\u{fc}ne Bohnen \u{1f331}");
    assert_eq!(chunks.last(), Some(&Chunk::Done(StopReason::EndTurn)));
}

#[tokio::test]
async fn an_endless_line_ends_the_reply() {
    let mut pieces = vec![Answer::stream("data: ")];
    pieces.extend(vec![vec![b'x'; 256 * 1024]; 40]);
    let (result, _) = ask(ProviderId::Anthropic, vec![Answer::Pieces(pieces)]).await;
    assert_eq!(
        result.expect("begins"),
        [Chunk::Error(ProviderError::BadResponse)]
    );
}

#[tokio::test]
async fn dropping_a_reply_closes_the_connection() {
    let id = ProviderId::Anthropic;
    let first = good(id).split_inclusive("\n\n").take(2).collect::<String>();
    let stub = Stub::start(vec![
        Answer::events_then_hang(&first),
        Answer::Hang(Vec::new()),
    ])
    .await;
    let provider = Anthropic::stub(stub.address);
    let (request, key) = (request(), key());

    // In the middle of a reply, while waiting for more.
    let mut stream = provider.stream(&request, &key).await.expect("begins");
    assert!(matches!(stream.next().await, Some(Chunk::Usage(_))));
    assert_eq!(stream.next().await, Some(Chunk::Text("beans".to_owned())));
    let waited = tokio::time::timeout(Duration::from_millis(50), stream.next()).await;
    assert!(waited.is_err(), "nothing more comes");
    drop(stream);
    stub.closed(1).await;

    // Before the reply has begun.
    let mut sending = provider.stream(&request, &key);
    tokio::select! {
        _ = &mut sending => panic!("there is no answer"),
        () = stub.requests(2) => {}
    }
    drop(sending);
    stub.closed(2).await;
    assert_eq!(stub.count(), 2);
}

#[tokio::test]
async fn giving_up_on_next_loses_nothing() {
    let id = ProviderId::Anthropic;
    let entries = [says(user(), "Hello."), says(agent("ben"), "Hi.")];
    let request = render(&viewer("ana"), &entries).request("a-model");
    let pieces = Answer::stream(good(id))
        .chunks(7)
        .map(<[u8]>::to_vec)
        .collect();
    let stub = Stub::start(vec![Answer::Pieces(pieces)]).await;
    let provider = Anthropic::stub(stub.address);
    let key = key();
    let mut stream = provider.stream(&request, &key).await.expect("begins");
    let mut chunks = Vec::new();
    loop {
        match tokio::time::timeout(Duration::from_micros(200), stream.next()).await {
            Ok(Some(chunk)) => chunks.push(chunk),
            Ok(None) => break,
            Err(_) => {}
        }
    }
    assert_eq!(text_of(&chunks), "beans");
    assert_eq!(chunks.last(), Some(&Chunk::Done(StopReason::EndTurn)));
}
