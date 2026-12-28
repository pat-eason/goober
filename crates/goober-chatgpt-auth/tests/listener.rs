//! The sign-in port against strangers: raw clients that send what a program on
//! this Mac or a web page could.

use std::collections::BTreeMap;
use std::sync::Arc;
use std::time::{Duration, Instant};

use goober_chatgpt_auth::stub::{Script, Stub, send_raw};
use goober_chatgpt_auth::{
    MAX_OPEN, MAX_REQUEST, NOT_FOUND, PAGE, PAGE_DENIED, PAGE_FAILED, READ_TIME, Window,
};
use goober_secrets::MemoryStore;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpStream;

fn query(address: &str) -> BTreeMap<String, String> {
    let (_, query) = address.split_once('?').expect("a query");
    url::form_urlencoded::parse(query.as_bytes())
        .into_owned()
        .collect()
}

async fn open(stub: &Stub) -> (Window, String) {
    let store = MemoryStore::new();
    let host = goober_chatgpt_auth::host_id(&store).expect("a host id");
    let window = Window::open(stub.endpoints(), &host, None)
        .await
        .expect("a window");
    let state = query(window.address().expose())["state"].clone();
    (window, state)
}

/// Send `bytes` and read the whole answer, on the runtime.
async fn ask(port: u16, bytes: Vec<u8>) -> Vec<u8> {
    let mut stream = TcpStream::connect(("127.0.0.1", port))
        .await
        .expect("connects");
    stream.write_all(&bytes).await.expect("writes");
    let mut answer = Vec::new();
    let _ = stream.read_to_end(&mut answer).await;
    answer
}

fn get(target: &str, host: &str) -> Vec<u8> {
    format!("GET {target} HTTP/1.1\r\nHost: {host}\r\n\r\n").into_bytes()
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn chatgpt_listener_minimal() {
    let stub = Stub::start(Script::default());
    let (window, state) = open(&stub).await;
    let port = window.port();
    let address = window.address().expose().to_owned();
    // It listened before the address was made, and the address names its port.
    assert_eq!(
        query(&address)["redirect_uri"],
        format!("http://127.0.0.1:{port}/auth/callback")
    );
    assert!(TcpStream::connect(("127.0.0.1", port)).await.is_ok());
    // Only 127.0.0.1: the same port on another address of this Mac is not it.
    assert!(TcpStream::connect(("::1", port)).await.is_err());

    let waiting = tokio::spawn(window.wait());
    let host = format!("127.0.0.1:{port}");
    let right = format!("/auth/callback?code=c&state={state}");
    let wrong = [
        // Method, path, Host, state.
        format!("POST {right} HTTP/1.1\r\nHost: {host}\r\nContent-Length: 0\r\n\r\n").into_bytes(),
        format!("OPTIONS {right} HTTP/1.1\r\nHost: {host}\r\nOrigin: https://evil.example\r\nAccess-Control-Request-Method: GET\r\n\r\n").into_bytes(),
        get(&format!("/auth/callbacks?code=c&state={state}"), &host),
        get(&format!("/?code=c&state={state}"), &host),
        get(&right, &format!("localhost:{port}")),
        get(&right, &format!("rebound.example:{port}")),
        get("/auth/callback?code=c&state=guess", &host),
        get(&format!("/auth/callback?code=c&state={state}&state={state}"), &host),
        format!("GET {right} HTTP/1.1\r\n\r\n").into_bytes(),
        vec![b'x'; MAX_REQUEST + 100],
        b"\x16\x03\x01\x02\x00\x01\x00\x01\xfc\x03\x03\r\n\r\n".to_vec(),
    ];
    for bytes in wrong {
        let answer = ask(port, bytes.clone()).await;
        assert_eq!(answer, NOT_FOUND, "{:?}", String::from_utf8_lossy(&bytes));
    }
    // A request that is never complete, from a sender that is done: bare line
    // ends, or half of one.
    for unfinished in [
        format!("GET {right} HTTP/1.1\nHost: {host}\n\n"),
        "GET /auth/call".to_owned(),
    ] {
        let mut stream = TcpStream::connect(("127.0.0.1", port))
            .await
            .expect("connects");
        stream
            .write_all(unfinished.as_bytes())
            .await
            .expect("writes");
        stream.shutdown().await.expect("half closes");
        let mut answer = Vec::new();
        let _ = stream.read_to_end(&mut answer).await;
        assert_eq!(answer, NOT_FOUND, "{unfinished:?}");
    }
    let not_found = std::str::from_utf8(NOT_FOUND)
        .expect("text")
        .to_ascii_lowercase();
    assert!(!not_found.contains("access-control") && not_found.contains("content-length: 0"));
    assert!(!waiting.is_finished(), "a wrong request closed the window");

    // At most 8 KiB in 2 seconds: a slow sender gets no answer and is let go.
    let began = Instant::now();
    let mut slow = TcpStream::connect(("127.0.0.1", port))
        .await
        .expect("connects");
    slow.write_all(b"GET /auth/callback?")
        .await
        .expect("writes");
    let mut answer = Vec::new();
    let _ = slow.read_to_end(&mut answer).await;
    assert!(answer.is_empty());
    let took = began.elapsed();
    assert!(took >= READ_TIME - Duration::from_millis(100), "{took:?}");
    // Only that it ends, however busy the machine is.
    assert!(took < Duration::from_secs(60), "{took:?}");
    assert!(!waiting.is_finished());

    // The right callback gets the fixed page, and nothing of the request.
    let answer = ask(port, get(&format!("{right}&echo=%3Cscript%3E"), &host)).await;
    assert_eq!(answer, PAGE);
    let callback = tokio::time::timeout(Duration::from_secs(10), waiting)
        .await
        .expect("closed")
        .expect("ran");
    drop(callback);
    // Closed: nothing answers any more.
    assert!(TcpStream::connect(("127.0.0.1", port)).await.is_err());
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn chatgpt_listener_undisturbed() {
    let stub = Stub::start(Script::default());
    let (window, state) = open(&stub).await;
    let port = window.port();
    let host = format!("127.0.0.1:{port}");
    let waiting = tokio::spawn(window.wait());

    // 64 connections that say nothing and stay open.
    let mut idle = Vec::new();
    for _ in 0..64 {
        idle.push(
            TcpStream::connect(("127.0.0.1", port))
                .await
                .expect("connects"),
        );
    }

    // 10,000 wrong requests, 50 at a time, of every kind.
    let kinds = Arc::new(vec![
        get("/auth/callback?state=wrong", &host),
        get("/favicon.ico", &host),
        get(&format!("/auth/callback?state={state}"), "evil.example"),
        b"PUT /auth/callback HTTP/1.1\r\n\r\n".to_vec(),
        b"\r\n\r\n".to_vec(),
    ]);
    let mut sent = 0;
    while sent < 10_000 {
        let mut batch = tokio::task::JoinSet::new();
        for at in sent..sent + 50 {
            let kinds = Arc::clone(&kinds);
            batch.spawn(async move { ask(port, kinds[at % kinds.len()].clone()).await });
        }
        while let Some(answer) = batch.join_next().await {
            assert_eq!(answer.expect("ran"), NOT_FOUND);
        }
        sent += 50;
    }
    assert!(!waiting.is_finished(), "wrong requests closed the window");

    // More connections at once than are read: the oldest are let go, the
    // window stays, and a new one is answered.
    let mut crowd = Vec::new();
    for _ in 0..MAX_OPEN + 10 {
        crowd.push(
            TcpStream::connect(("127.0.0.1", port))
                .await
                .expect("connects"),
        );
    }
    assert!(!waiting.is_finished());

    // The right callback, from a browser, still works.
    let right = format!("/auth/callback?code=c&state={state}");
    let answer = ask(port, get(&right, &host)).await;
    assert_eq!(answer, PAGE);
    tokio::time::timeout(Duration::from_secs(10), waiting)
        .await
        .expect("closed")
        .expect("ran");
    drop((idle, crowd));

    // A second callback after the window closed reaches nothing.
    assert!(send_raw(port, &get(&right, &host)).is_err());
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn the_right_state_counts_once_also_with_an_error() {
    let stub = Stub::start(Script::default());
    let (window, state) = open(&stub).await;
    let port = window.port();
    let host = format!("127.0.0.1:{port}");
    let waiting = tokio::spawn(window.wait());
    let error = format!("/auth/callback?error=access_denied&state={state}");
    assert_eq!(ask(port, get(&error, &host)).await, PAGE_DENIED);
    let arrived = tokio::time::timeout(Duration::from_secs(10), waiting)
        .await
        .expect("closed")
        .expect("ran");
    // Closed before anything is exchanged, and a second one finds nothing.
    assert!(send_raw(port, &get(&error, &host)).is_err());
    let ended = arrived.exchange().await;
    assert_eq!(ended.err().map(|it| it.code()), Some("chatgpt_denied"));
    assert_eq!(stub.token_requests(), 0);
}

/// Three pages, each true for what came, and no byte of the request in any.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn callback_page_says_what_came_and_nothing_of_it() {
    const CANARY: &str = "c4n4ry";
    let stub = Stub::start(Script::default());
    let cases = [
        (format!("code={CANARY}"), PAGE),
        (
            format!("error=access_denied&error_description={CANARY}"),
            PAGE_DENIED,
        ),
        (
            format!("error={CANARY}&error_description={CANARY}"),
            PAGE_FAILED,
        ),
        // Two at once is no plain no.
        (
            "error=access_denied&error=server_error".to_owned(),
            PAGE_FAILED,
        ),
        (format!("error=access_denied&code={CANARY}"), PAGE_DENIED),
    ];
    for (query, page) in cases {
        let (window, state) = open(&stub).await;
        let port = window.port();
        let host = format!("127.0.0.1:{port}");
        let waiting = tokio::spawn(window.wait());
        // A wrong one before it gets the 404 that it always got.
        for wrong in [
            get(&format!("/{CANARY}?{query}&state={state}"), &host),
            get(&format!("/auth/callback?{query}&state={CANARY}"), &host),
            get(&format!("/auth/callback?{query}&state={state}"), CANARY),
        ] {
            assert_eq!(ask(port, wrong).await, NOT_FOUND, "{query}");
        }
        let right = format!("/auth/callback?{query}&state={state}&{CANARY}={CANARY}");
        let answer = ask(port, get(&right, &host)).await;
        assert_eq!(answer, page, "{query}");
        let text = String::from_utf8(answer).expect("text");
        assert!(!text.contains(CANARY) && !text.contains(&state), "{query}");
        tokio::time::timeout(Duration::from_secs(10), waiting)
            .await
            .expect("closed")
            .expect("ran");
    }
    assert_eq!(stub.token_requests(), 0);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn dropping_the_wait_closes_the_port_and_its_connections() {
    let stub = Stub::start(Script::default());
    let (window, _) = open(&stub).await;
    let port = window.port();
    let waiting = tokio::spawn(window.wait());
    let mut held = TcpStream::connect(("127.0.0.1", port))
        .await
        .expect("connects");
    held.write_all(b"GET /auth").await.expect("writes");
    tokio::time::sleep(Duration::from_millis(100)).await;
    waiting.abort();
    let _ = waiting.await;
    let mut rest = Vec::new();
    let _ = tokio::time::timeout(Duration::from_secs(1), held.read_to_end(&mut rest)).await;
    assert!(rest.is_empty());
    assert!(TcpStream::connect(("127.0.0.1", port)).await.is_err());
}
