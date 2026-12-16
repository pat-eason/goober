//! The server in this process, with limits short enough to wait for and
//! methods the engine does not have.
//!
//! The client is this process too. So the gatekeeper pretends to be another
//! one, or it would refuse the engine itself.

use std::sync::atomic::{AtomicU32, Ordering};

use goober_protocol::frame::{Credit, Frame, FrameDecoder, FrameKind, encode, encode_output};
use goober_protocol::message::{Empty, ErrorBody};
use nix::unistd::geteuid;
use serde_json::{Value, json};
use tempfile::TempDir;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::sync::Notify;
use tokio::task::JoinHandle;
use tokio::time::timeout;

use super::*;
use crate::auth::new_token;
use crate::connection::AppOrigin;
use crate::database::Database;

/// Long enough for a busy machine. Only a failing test waits this long.
const PATIENCE: Duration = Duration::from_secs(20);

struct Harness {
    dir: TempDir,
    token: Token,
    stop: watch::Sender<bool>,
    serving: JoinHandle<()>,
}

impl Harness {
    fn start(registry: Registry, limits: Limits) -> Self {
        let outsider = Gatekeeper::pretend(geteuid().as_raw(), i32::MAX);
        Self::start_as(outsider, registry, limits)
    }

    fn start_as(gatekeeper: Gatekeeper, mut registry: Registry, limits: Limits) -> Self {
        let streams = Streams::default();
        let all = streams.clone();
        registry.method("test.bind", move |origin: AppOrigin, _: Empty| {
            let bound = all.seat(origin.connection()).expect("a seat").bind();
            async { Ok::<_, ErrorBody>(bound.expect("random")) }
        });
        let dir = tempfile::Builder::new()
            .prefix("gb-")
            .tempdir_in("/tmp")
            .expect("temporary directory");
        let listener = UnixListener::bind(dir.path().join("s")).expect("bind");
        let token = new_token().expect("token");
        let nobody = Subscriptions::new(Database::closed());
        let server = Server::new(registry, nobody, streams, token.clone(), gatekeeper, limits);
        let server = server.expect("server");
        let (stop, stopping) = watch::channel(false);
        let serving = tokio::spawn(Arc::new(server).serve(listener, stopping));
        Self {
            dir,
            token,
            stop,
            serving,
        }
    }

    async fn connect(&self) -> Client {
        let socket = UnixStream::connect(self.dir.path().join("s")).await;
        Client {
            socket: socket.expect("connect"),
            decoder: FrameDecoder::default(),
        }
    }

    async fn enter(&self, channel: &str) -> Client {
        let mut client = self.connect().await;
        client.hello(&self.token, channel).await;
        let reply = client.json().await.expect("a reply");
        assert!(reply["welcome"].is_object(), "{reply}");
        client
    }

    /// The stream connection that belongs to `control`.
    async fn enter_stream(&self, control: &mut Client) -> Client {
        control.request(0, "test.bind", json!({})).await;
        let bound = control.json().await.expect("an answer");
        let mut client = self.connect().await;
        let hello = json!({
            "protocol": PROTOCOL_VERSION,
            "client_kind": "app",
            "channel": "stream",
            "token": self.token,
            "binding": bound["result"]["binding"],
        });
        client.send_json(&hello).await;
        let reply = client.json().await.expect("a reply");
        assert!(reply["welcome"].is_object(), "{reply}");
        client
    }
}

struct Client {
    socket: UnixStream,
    decoder: FrameDecoder,
}

impl Client {
    async fn send(&mut self, bytes: &[u8]) {
        self.socket.write_all(bytes).await.expect("write");
    }

    async fn send_json(&mut self, message: &Value) {
        let frame = encode(FrameKind::Control, &[message.to_string().as_bytes()]);
        self.send(&frame.expect("encode")).await;
    }

    async fn hello(&mut self, token: &Token, channel: &str) {
        let hello = json!({
            "protocol": PROTOCOL_VERSION,
            "client_kind": "app",
            "channel": channel,
            "token": token,
        });
        self.send_json(&hello).await;
    }

    async fn request(&mut self, id: u64, method: &str, params: Value) {
        let request = json!({"id": id, "method": method, "params": params});
        self.send_json(&request).await;
    }

    /// The next frame, or `None` once the engine has closed the connection.
    async fn frame(&mut self) -> Option<Frame> {
        let mut chunk = vec![0; 64 * 1024];
        let next = async {
            loop {
                if let Some(frame) = self.decoder.next_frame().expect("a good frame") {
                    return Some(frame);
                }
                match self.socket.read(&mut chunk).await {
                    Ok(0) | Err(_) => return None,
                    Ok(length) => self.decoder.feed(&chunk[..length]),
                }
            }
        };
        timeout(PATIENCE, next).await.expect("an answer or the end")
    }

    async fn json(&mut self) -> Option<Value> {
        let frame = self.frame().await?;
        Some(serde_json::from_slice(&frame.payload).expect("JSON"))
    }

    async fn assert_closed_in_silence(mut self) {
        assert_eq!(self.frame().await, None);
    }
}

fn quick() -> Limits {
    Limits {
        handshake: Duration::from_millis(300),
        ..Limits::default()
    }
}

#[tokio::test]
async fn auth_rejects_foreign_uid_on_the_socket() {
    let stranger = Gatekeeper::pretend(geteuid().as_raw() + 1, i32::MAX);
    let engine = Harness::start_as(stranger, Registry::default(), Limits::default());
    let mut client = engine.connect().await;
    // The engine may be quicker than this write.
    let hello = encode(FrameKind::Control, &[b"{}"]).expect("encode");
    let _ = client.socket.write_all(&hello).await;
    client.assert_closed_in_silence().await;
}

/// This process connects, and a child it starts afterwards says a perfect
/// `Hello` on the inherited connection.
#[tokio::test(flavor = "multi_thread")]
async fn a_connection_passed_on_during_the_handshake_is_dropped() {
    let engine = Harness::start(Registry::default(), Limits::default());
    // What the child will do works when the process that connected does it.
    engine.enter("control").await;

    let hello = json!({
        "protocol": PROTOCOL_VERSION,
        "client_kind": "app",
        "channel": "control",
        "token": engine.token,
    });
    let frame = encode(FrameKind::Control, &[hello.to_string().as_bytes()]);
    let (said, heard) = (
        engine.dir.path().join("said"),
        engine.dir.path().join("heard"),
    );
    std::fs::write(&said, frame.expect("encode")).expect("write");
    let socket = std::os::unix::net::UnixStream::connect(engine.dir.path().join("s"));
    // Let the engine accept it and look at this process first.
    tokio::time::sleep(Duration::from_millis(100)).await;
    let mut child = std::process::Command::new("/bin/sh")
        .args(["-c", "cat \"$0\"; exec cat <&1 >\"$1\""])
        .args([&said, &heard])
        .stdout(std::os::fd::OwnedFd::from(socket.expect("connect")))
        .spawn()
        .expect("start sh");
    let ended = async {
        while child.try_wait().expect("wait").is_none() {
            tokio::time::sleep(Duration::from_millis(5)).await;
        }
    };
    let ended = timeout(PATIENCE, ended).await;
    let _ = child.kill();
    ended.expect("the engine hung up");
    assert_eq!(std::fs::read(heard).expect("read"), b"");
}

#[tokio::test]
async fn silence_and_slowness_run_into_the_handshake_limit() {
    let engine = Harness::start(Registry::default(), quick());
    let silent = engine.connect().await;
    let mut stuck = engine.connect().await;
    stuck.send(&[0, 0, 1, 0, 1, b'{']).await;
    // A byte now and then does not buy more time.
    let mut slow = engine.connect().await;
    slow.send(&[0, 0, 0x10, 0, 1]).await;
    let drip = async {
        while slow.socket.write_all(b" ").await.is_ok() {
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
    };
    timeout(PATIENCE, drip).await.expect("cut off");
    silent.assert_closed_in_silence().await;
    stuck.assert_closed_in_silence().await;
}

#[tokio::test]
async fn unproven_connections_are_bounded() {
    let limits = Limits {
        unproven: 3,
        handshake: Duration::from_secs(60),
        ..Limits::default()
    };
    let engine = Harness::start(Registry::default(), limits);
    // Those that have proved themselves do not count.
    let mut inside = engine.enter("control").await;
    let mut waiting = Vec::new();
    for _ in 0..3 {
        waiting.push(engine.connect().await);
    }
    engine.connect().await.assert_closed_in_silence().await;

    inside.request(1, "no.such", json!({})).await;
    assert!(inside.json().await.is_some());
    // One leaves, and there is room again.
    drop(waiting.pop());
    let again = async {
        loop {
            let mut client = engine.connect().await;
            client.hello(&engine.token, "control").await;
            if client.json().await.is_some() {
                break;
            }
        }
    };
    timeout(PATIENCE, again).await.expect("room again");
}

#[tokio::test]
async fn all_connections_are_bounded() {
    let limits = Limits {
        connections: 2,
        ..Limits::default()
    };
    let engine = Harness::start(Registry::default(), limits);
    let mut control = engine.enter("control").await;
    let _stream = engine.enter_stream(&mut control).await;
    engine.connect().await.assert_closed_in_silence().await;
}

#[tokio::test]
async fn a_hello_has_a_small_limit() {
    let engine = Harness::start(Registry::default(), Limits::default());
    for header in [
        [0, 0, 0x10, 1, 1], // 4,097 bytes of control frame
        [0, 0x40, 0, 0, 1], // what a request may have
        [0, 4, 0, 0, 2],
        [0, 0, 0, 0, 0],
        [0xff; 5],
    ] {
        let mut client = engine.connect().await;
        client.send(&header).await;
        client.assert_closed_in_silence().await;
    }
}

#[tokio::test]
async fn bad_frames_close_an_open_connection() {
    let engine = Harness::start(Registry::default(), Limits::default());
    let credit = Credit { view: 1, bytes: 1 };
    let on_control = [
        vec![0, 0x40, 0, 1, 1],
        vec![0, 0, 0, 0, 9],
        credit.encode(),
        encode_output(1, b"x").expect("encode"),
        encode(FrameKind::Control, &[b"not json"]).expect("encode"),
        encode(FrameKind::Control, &[br#"{"id":-1,"method":"a.b"}"#]).expect("encode"),
    ];
    for bytes in on_control {
        let mut client = engine.enter("control").await;
        client.send(&bytes).await;
        client.assert_closed_in_silence().await;
    }
    let on_stream = [
        vec![0, 4, 0, 1, 2],
        vec![0, 0, 0, 9, 3],
        vec![0, 0, 0, 1, 3, 0],
        encode_output(1, b"x").expect("encode"),
        encode(FrameKind::Control, &[b"{}"]).expect("encode"),
    ];
    let mut control = engine.enter("control").await;
    for bytes in on_stream {
        let mut client = engine.enter_stream(&mut control).await;
        client.send(&credit.encode()).await;
        client.send(&bytes).await;
        client.assert_closed_in_silence().await;
    }
}

/// Both ways round, and when the app starts over with its stream connection.
#[tokio::test]
async fn a_stream_connection_lasts_as_long_as_its_control_connection() {
    let engine = Harness::start(Registry::default(), Limits::default());
    let mut control = engine.enter("control").await;
    let first = engine.enter_stream(&mut control).await;
    let second = engine.enter_stream(&mut control).await;
    first.assert_closed_in_silence().await;
    // The control connection does not mind.
    drop(second);
    let third = engine.enter_stream(&mut control).await;
    drop(control);
    third.assert_closed_in_silence().await;
}

#[tokio::test]
async fn errors_are_answers() {
    let mut registry = Registry::default();
    registry.method("test.refuse", async |_: AppOrigin, _: Empty| {
        Err::<Empty, _>(ErrorBody::new("out_of_tea", "there is no tea"))
    });
    registry.method("test.panic", async |_: AppOrigin, _: Empty| {
        if Instant::now().elapsed() < PATIENCE {
            panic!("expected by the test");
        }
        Ok(Empty {})
    });
    registry.method("test.panic_later", async |_: AppOrigin, _: Empty| {
        tokio::time::sleep(Duration::from_millis(10)).await;
        if Instant::now().elapsed() < PATIENCE {
            panic!("expected by the test");
        }
        Ok(Empty {})
    });
    registry.method("test.huge", async |_: AppOrigin, _: Empty| {
        Ok::<_, ErrorBody>("x".repeat(goober_protocol::frame::MAX_CONTROL))
    });
    #[derive(serde::Deserialize)]
    struct Key {
        #[allow(dead_code)]
        key: u8,
    }
    registry.method("test.key", async |_: AppOrigin, _: Key| {
        Ok::<_, ErrorBody>(Empty {})
    });

    let engine = Harness::start(registry, Limits::default());
    let mut client = engine.enter("control").await;
    for (id, (method, params, code)) in [
        ("test.refuse", json!({}), "out_of_tea"),
        ("test.panic", json!({}), "internal"),
        ("test.panic_later", json!({}), "internal"),
        ("test.huge", json!({}), "response_too_large"),
        ("test.key", json!({"key": "sk-canary"}), "bad_params"),
        ("test.missing", json!({}), "unknown_method"),
        ("", json!({}), "unknown_method"),
    ]
    .into_iter()
    .enumerate()
    {
        client.request(id as u64, method, params).await;
        let answer = client.json().await.expect("an answer");
        assert_eq!(answer["id"], id);
        assert_eq!(answer["error"]["code"], code, "{method}");
        assert!(!answer.to_string().contains("canary"), "{answer}");
    }
}

#[tokio::test]
async fn requests_start_in_order_and_finish_side_by_side() {
    let order = Arc::new(Mutex::new(Vec::new()));
    let release = Arc::new(Notify::new());
    let mut registry = Registry::default();
    let (seen, gate) = (Arc::clone(&order), Arc::clone(&release));
    registry.method("test.note", move |origin: AppOrigin, number: u32| {
        let (seen, gate) = (Arc::clone(&seen), Arc::clone(&gate));
        async move {
            seen.lock().expect("lock").push(number);
            if number == 0 {
                gate.notified().await;
            }
            assert!(origin.connection() > 0);
            Ok::<_, ErrorBody>(number)
        }
    });
    let engine = Harness::start(registry, Limits::default());
    let mut client = engine.enter("control").await;
    for number in 0..200 {
        client.request(number, "test.note", json!(number)).await;
        // The first one is stuck until all the others have been answered.
        if number > 0 {
            assert_eq!(client.json().await.expect("an answer")["id"], number);
        }
    }
    release.notify_one();
    assert_eq!(client.json().await.expect("an answer")["result"], 0);
    let expected: Vec<u32> = (0..200).collect();
    assert_eq!(*order.lock().expect("lock"), expected);
}

#[tokio::test]
async fn running_requests_are_bounded_and_finish_on_shutdown() {
    let started = Arc::new(AtomicU32::new(0));
    let release = Arc::new(Semaphore::new(0));
    let mut registry = Registry::default();
    let (count, gate) = (Arc::clone(&started), Arc::clone(&release));
    registry.method("test.wait", move |_: AppOrigin, _: Empty| {
        let (count, gate) = (Arc::clone(&count), Arc::clone(&gate));
        async move {
            count.fetch_add(1, Ordering::SeqCst);
            gate.acquire().await.expect("open").forget();
            Ok::<_, ErrorBody>(Empty {})
        }
    });
    let limits = Limits {
        shutdown: PATIENCE,
        ..Limits::default()
    };
    let engine = Harness::start(registry, limits);
    let mut client = engine.enter("control").await;
    for id in 0..80 {
        client.request(id, "test.wait", json!({})).await;
    }
    let reach = async {
        while started.load(Ordering::SeqCst) < 64 {
            tokio::time::sleep(Duration::from_millis(5)).await;
        }
    };
    timeout(PATIENCE, reach).await.expect("64 running");
    tokio::time::sleep(Duration::from_millis(50)).await;
    assert_eq!(started.load(Ordering::SeqCst), 64);

    engine.stop.send_replace(true);
    release.add_permits(80);
    let mut answers = 0;
    while client.json().await.is_some() {
        answers += 1;
    }
    assert!(answers >= 64, "{answers}");
    let stopped = timeout(PATIENCE, engine.serving).await;
    stopped.expect("stopped in time").expect("stopped cleanly");
}

#[tokio::test]
async fn shutdown_does_not_wait_for_ever() {
    let mut registry = Registry::default();
    registry.method("test.hang", async |_: AppOrigin, _: Empty| {
        std::future::pending::<Result<Empty, ErrorBody>>().await
    });
    let limits = Limits {
        shutdown: Duration::from_millis(50),
        ..Limits::default()
    };
    let engine = Harness::start(registry, limits);
    let mut client = engine.enter("control").await;
    client.request(1, "test.hang", json!({})).await;
    let _silent = engine.connect().await;
    tokio::time::sleep(Duration::from_millis(20)).await;
    engine.stop.send_replace(true);
    let stopped = timeout(PATIENCE, engine.serving).await;
    stopped.expect("stopped in time").expect("stopped cleanly");
}

#[tokio::test]
async fn terminals_are_bounded() {
    let secrets = Arc::new(goober_secrets::MemoryStore::new());
    let nowhere = std::path::Path::new("/nonexistent");
    let trash = Arc::new(goober_trash::FolderTrash::new(nowhere));
    let context = crate::Context::new(Database::closed(), secrets, trash, nowhere);
    let engine = Harness::start(crate::services::all(&context), Limits::default());
    let mut client = engine.enter("control").await;
    let mut refusal = async |id| {
        let spawn = json!({"argv": ["true"], "cols": 80, "rows": 24});
        client.request(id, "terminal.spawn", spawn).await;
        let answer = client.json().await.expect("an answer");
        answer["error"]["code"].as_str().map(str::to_owned)
    };
    // With room for one it gets as far as the database, which is closed.
    context.terminals.leave_places(1);
    assert_eq!(refusal(1).await.as_deref(), Some("internal"));
    context.terminals.leave_places(0);
    assert_eq!(refusal(2).await.as_deref(), Some("too_many_terminals"));
}

#[test]
fn the_log_of_refusals_stays_small() {
    let log = RefusalLog::default();
    let start = Instant::now();
    let written = (0..1_000).filter(|_| log.count(start).0).count();
    assert_eq!(written, RefusalLog::PER_WINDOW as usize);
    let later = start + RefusalLog::WINDOW;
    assert_eq!(log.count(later), (true, 980));
    assert_eq!(log.count(later), (true, 0));
}
