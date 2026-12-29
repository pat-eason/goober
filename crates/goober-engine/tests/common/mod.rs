//! A real engine in a directory of its own, and a client for it.
#![allow(dead_code)] // Not every test binary uses all of it.

use std::fs::{self, File};
use std::io::{BufRead, BufReader, ErrorKind, Read, Write};
use std::net::Shutdown;
use std::os::unix::net::UnixStream;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, ExitStatus, Stdio};
use std::sync::{Arc, mpsc};
use std::thread;
use std::time::{Duration, Instant};

use goober_engine::{Context, Registry, Secrets, TrashCan, run_with};
use goober_protocol::frame::{Frame, FrameDecoder, FrameKind, encode};
use goober_protocol::handshake::PROTOCOL_VERSION;
use goober_secrets::MemoryStore;
use goober_trash::FolderTrash;
use serde_json::{Value, json};
use tempfile::TempDir;

/// Long enough for a busy machine. Only a failing test waits this long.
pub const PATIENCE: Duration = Duration::from_secs(180);

pub const ENGINE: &str = env!("CARGO_BIN_EXE_goober-engine");

/// A short path: the socket's has to fit in 103 bytes.
pub fn temp_dir() -> TempDir {
    tempfile::Builder::new()
        .prefix("gb-")
        .tempdir_in("/tmp")
        .expect("temporary directory")
}

/// Which of the two tests that call every method and look for text in the log
/// has to call this one: the one of the chat, or else that of the workspace.
pub fn is_of_the_chat(method: &str) -> bool {
    let (service, verb) = method.split_once('.').expect("service.verb");
    match service {
        _ if is_of_the_tasks(method) || is_of_the_decisions(method) => false,
        _ if is_of_the_reading(method) || is_of_the_plan_documents(method) => false,
        _ if is_of_the_claude_plan(method) => false,
        "burst" | "context" | "fake" | "limits" | "message" => true,
        "price" | "provider" | "skill" | "thread" | "usage" => true,
        "session" => ["purge", "send_message", "send_waiting"].contains(&verb),
        _ => false,
    }
}

/// Those about agents that read files have one in `reading_private.rs`.
pub fn is_of_the_reading(method: &str) -> bool {
    let all = [
        "agent.file_access",
        "agent.try_files_again",
        "burst.answer_now",
        "fake.reading",
        "message.files_read",
        "project.agent_reading",
        "project.set_agent_reading",
    ];
    all.contains(&method)
}

/// The methods about LiteLLM have one in `litellm_keys.rs`.
pub fn is_of_litellm(method: &str) -> bool {
    method.starts_with("litellm.")
}

/// Those about the program that answers for a plan have one in
/// `claude_plan_state.rs`.
pub fn is_of_the_claude_plan(method: &str) -> bool {
    method.starts_with("claude_plan.") || method == "fake.claude_plan"
}

/// The methods about tasks have a test like that as well.
pub fn is_of_the_tasks(method: &str) -> bool {
    let others = [
        "fake.let_pass",
        "fake.tasks",
        "project.set_tasks_suggest",
        "project.tasks_suggest_price",
        "thread.restore",
    ];
    method.starts_with("tasks.") || others.contains(&method)
}

/// Those about decisions have one in `decisions_private.rs`.
pub fn is_of_the_decisions(method: &str) -> bool {
    let others = [
        "fake.decisions",
        "project.decisions_suggest_price",
        "project.set_decisions_suggest",
    ];
    method.starts_with("decisions.") || others.contains(&method)
}

/// Those about plan documents have one in `plan_documents_private.rs`.
pub fn is_of_the_plan_documents(method: &str) -> bool {
    let others = ["agent.set_plan_documents", "fake.documents"];
    method.starts_with("docs.") || others.contains(&method)
}

/// So have those about repositories and worktrees.
pub fn is_of_the_worktrees(method: &str) -> bool {
    let is_one = method.starts_with("repository.") || method.starts_with("workspace.");
    is_one && !is_of_the_removal(method) && !is_of_the_work_area(method)
}

/// Those about tabs and the folders beside them have one in `layout_private.rs`.
pub fn is_of_the_work_area(method: &str) -> bool {
    method.starts_with("work_layout.") || method == "workspace.folders"
}

/// Those about pull requests have one in `pr_private.rs`.
pub fn is_of_the_pull_requests(method: &str) -> bool {
    method.starts_with("pr.") || method == "project.set_pr_status"
}

/// And so have those that remove workspaces and get them back.
pub fn is_of_the_removal(method: &str) -> bool {
    let (service, verb) = method.split_once('.').expect("service.verb");
    let verbs = [
        "delete_merged_branch",
        "forget",
        "recover",
        "remove",
        "report",
        "restore_from_trash",
    ];
    service == "worktree" || (service == "workspace" && verbs.contains(&verb))
}

/// Wait until `ready` gives a value.
pub fn wait_for<T>(what: &str, mut ready: impl FnMut() -> Option<T>) -> T {
    let started = Instant::now();
    loop {
        if let Some(value) = ready() {
            return value;
        }
        assert!(started.elapsed() < PATIENCE, "timed out: {what}");
        thread::sleep(Duration::from_millis(5));
    }
}

/// An engine this test started. Killed, by pid, when dropped.
pub struct Engine {
    dir: TempDir,
    child: Child,
    /// Whether it keeps API keys in memory. The real program uses the Keychain.
    keys_in_memory: bool,
}

/// Set in the environment of a test binary that plays the engine.
pub const PLAY_THE_ENGINE: &str = "GOOBER_TEST_ENGINE";

/// Not a test. [`Engine::with_keys_in_memory`] runs this binary again with only
/// this in it.
#[test]
#[ignore = "started by other tests"]
fn engine_process() {
    play_the_engine(|_, _| {});
}

/// Be an engine with these methods beside its own, if that is what this
/// process was started for. Does not return then.
pub fn play_the_engine(extend: impl FnOnce(&Context, &mut Registry)) {
    play_the_engine_with(trash, extend);
}

/// A folder in the data directory. No test may reach the user's own Trash.
pub fn trash(data_dir: &Path) -> TrashCan {
    Arc::new(FolderTrash::new(data_dir.join("trash")))
}

/// The same with another Trash.
pub fn play_the_engine_with(
    trash: impl FnOnce(&Path) -> TrashCan,
    extend: impl FnOnce(&Context, &mut Registry),
) {
    play(Arc::new(MemoryStore::new()), trash, extend);
}

/// The same with another place for the keys.
pub fn play_the_engine_with_keys(keys: Secrets, extend: impl FnOnce(&Context, &mut Registry)) {
    play(keys, trash, extend);
}

fn play(
    keys: Secrets,
    trash: impl FnOnce(&Path) -> TrashCan,
    extend: impl FnOnce(&Context, &mut Registry),
) {
    if std::env::var_os(PLAY_THE_ENGINE).is_none() {
        return;
    }
    let ended = run_with(false, |_| Ok(keys), trash, extend);
    if let Err(err) = &ended {
        eprintln!("{err}");
    }
    // Nobody reads what the test runner would print now.
    std::process::exit(i32::from(ended.is_err()));
}

impl Engine {
    /// The engine as it is, except that it keeps API keys in memory.
    pub fn with_keys_in_memory() -> Self {
        let this = std::env::current_exe().expect("this binary");
        Self::played_by("common::engine_process", temp_dir(), Command::new(this))
    }

    /// Let this test binary be the engine, in a process of its own: the whole
    /// engine, with methods of the tests' beside its own and with API keys in
    /// memory. `test` is an ignored test that calls [`play_the_engine`], and
    /// `command` has to run this binary.
    pub fn played_by(test: &str, dir: TempDir, mut command: Command) -> Self {
        command
            .args(["--exact", test, "--ignored"])
            .env(PLAY_THE_ENGINE, "1");
        let mut engine = Self::start_in(dir, &mut command);
        engine.keys_in_memory = true;
        engine
    }

    pub fn start() -> Self {
        Self::start_in(temp_dir(), &mut Command::new(ENGINE))
    }

    /// Start `command`, which must become an engine, with its data in `dir`.
    pub fn start_in(dir: TempDir, command: &mut Command) -> Self {
        let log = File::options()
            .append(true)
            .create(true)
            .open(dir.path().join("log"))
            .expect("log file");
        let child = command
            .env("GOOBER_DATA_DIR", data_dir(&dir))
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(log)
            .spawn()
            .expect("start the engine");
        // From here on it is killed even if this fails.
        let mut engine = Self {
            dir,
            child,
            keys_in_memory: false,
        };
        let Some(line) = first_line(engine.child.stdout.take().expect("stdout")) else {
            panic!("the engine did not start:\n{}", engine.log());
        };
        let ready: Value = serde_json::from_str(&line).expect("a line of JSON");
        assert_eq!(ready["pid"], engine.pid());
        engine
    }

    pub fn pid(&self) -> u32 {
        self.child.id()
    }

    pub fn data_dir(&self) -> PathBuf {
        data_dir(&self.dir)
    }

    pub fn run_dir(&self) -> PathBuf {
        self.data_dir().join("run")
    }

    pub fn token(&self) -> String {
        fs::read_to_string(self.run_dir().join("token")).expect("token")
    }

    pub fn log(&self) -> String {
        fs::read_to_string(self.dir.path().join("log")).expect("log")
    }

    pub fn connect(&self) -> Client {
        let mut client = Client::connect(&self.run_dir()).expect("connect");
        client.may_send_keys = self.keys_in_memory;
        client
    }

    /// Connect as the app does.
    pub fn enter(&self) -> Client {
        let mut client = self.connect();
        client.send(&hello(&self.token()));
        let reply = client.receive().expect("a reply");
        assert!(reply["welcome"].is_object(), "{reply}");
        client
    }

    /// Open the stream connection that belongs to `control`.
    pub fn enter_stream(&self, control: &mut Client) -> Client {
        let bound = control.call("terminal.bind_stream", json!({}));
        let mut client = self.connect();
        client.send(&stream_hello(&self.token(), &bound["binding"]));
        let reply = client.receive().expect("a reply");
        assert!(reply["welcome"].is_object(), "{reply}");
        client
    }

    pub fn assert_alive(&self) {
        assert_eq!(self.enter().call("engine.ping", json!({})), json!({}));
    }

    pub fn signal(&self, signal: nix::sys::signal::Signal) {
        let pid = nix::unistd::Pid::from_raw(self.pid() as i32);
        nix::sys::signal::kill(pid, signal).expect("signal the engine");
    }

    /// Wait for the engine to end, and keep its directory.
    pub fn wait(mut self) -> (ExitStatus, TempDir) {
        let status = wait_for("the engine to end", || self.child.try_wait().expect("wait"));
        let dir = std::mem::replace(&mut self.dir, temp_dir());
        (status, dir)
    }
}

impl Drop for Engine {
    fn drop(&mut self) {
        // Does nothing to one that was already waited for.
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

/// The data directory inside a test's directory. The engine creates it.
pub fn data_dir(dir: &TempDir) -> PathBuf {
    dir.path().join("d")
}

/// The line an engine prints when it is ready, or `None` if it ends without
/// one. A test that plays the engine prints something of its own before it.
pub fn first_line(output: impl Read + Send + 'static) -> Option<String> {
    let (send, receive) = mpsc::channel();
    thread::spawn(move || {
        let lines = BufReader::new(output).lines().map_while(Result::ok);
        let mut ready = lines.filter_map(|line| Some(line[line.find('{')?..].to_owned()));
        let _ = send.send(ready.next().unwrap_or_default());
        // Goes on reading. A test binary that plays the engine prints a line
        // when it has run for a minute, and ends if nobody takes it.
        ready.for_each(drop);
    });
    let line = receive.recv_timeout(PATIENCE).expect("a line or the end");
    (!line.is_empty()).then_some(line)
}

pub fn hello(token: &str) -> Value {
    json!({
        "protocol": PROTOCOL_VERSION,
        "client_kind": "app",
        "channel": "control",
        "token": token,
    })
}

pub fn stream_hello(token: &str, binding: &Value) -> Value {
    let mut hello = hello(token);
    hello["channel"] = json!("stream");
    hello["binding"] = binding.clone();
    hello
}

pub struct Client {
    socket: UnixStream,
    decoder: FrameDecoder,
    next_id: u64,
    may_send_keys: bool,
}

impl Client {
    pub fn connect(run_dir: &Path) -> std::io::Result<Self> {
        let socket = UnixStream::connect(run_dir.join("engine.sock"))?;
        socket.set_read_timeout(Some(PATIENCE))?;
        Ok(Self {
            socket,
            decoder: FrameDecoder::default(),
            next_id: 0,
            may_send_keys: false,
        })
    }

    /// Write whatever the engine still takes. It may have hung up already.
    ///
    /// # Panics
    ///
    /// When this would make the real program use the Keychain of whoever runs
    /// the tests. Only an engine from [`Engine::played_by`] gets such requests.
    pub fn send_bytes(&mut self, bytes: &[u8]) {
        let has = |method: &[u8]| bytes.windows(method.len()).any(|part| part == method);
        let about_keys = has(b"\"secrets.") || has(b"\"litellm.");
        assert!(
            self.may_send_keys || !about_keys,
            "this engine uses the Keychain"
        );
        let _ = self.socket.write_all(bytes);
    }

    /// Nothing more will be sent. Answers can still be received.
    pub fn finish_sending(&mut self) {
        let _ = self.socket.shutdown(Shutdown::Write);
    }

    pub fn send(&mut self, message: &Value) {
        let frame = encode(FrameKind::Control, &[message.to_string().as_bytes()]);
        self.send_bytes(&frame.expect("encode"));
    }

    /// The next message, or `None` once the engine has closed the connection.
    pub fn receive(&mut self) -> Option<Value> {
        let frame = self.frame()?;
        Some(serde_json::from_slice(&frame.payload).expect("JSON"))
    }

    /// The same for a frame of any kind.
    pub fn frame(&mut self) -> Option<Frame> {
        let mut chunk = [0; 16 * 1024];
        loop {
            if let Some(frame) = self.decoder.next_frame().expect("a good frame") {
                return Some(frame);
            }
            match self.socket.read(&mut chunk) {
                Ok(0) => return None,
                Ok(length) => self.decoder.feed(&chunk[..length]),
                Err(err) if err.kind() == ErrorKind::WouldBlock => panic!("the engine is silent"),
                Err(_) => return None,
            }
        }
    }

    /// The next frame, if one comes within `wait`.
    pub fn frame_within(&mut self, wait: Duration) -> Option<Frame> {
        let deadline = Instant::now() + wait;
        let mut chunk = [0; 16 * 1024];
        let frame = loop {
            let frame = self.decoder.next_frame().expect("a good frame");
            let left = deadline.saturating_duration_since(Instant::now());
            if frame.is_some() || left.is_zero() {
                break frame;
            }
            self.socket.set_read_timeout(Some(left)).expect("a timeout");
            match self.socket.read(&mut chunk) {
                Ok(0) => panic!("the engine has closed the connection"),
                Ok(length) => self.decoder.feed(&chunk[..length]),
                Err(err) if err.kind() == ErrorKind::WouldBlock => {}
                Err(err) => panic!("{err}"),
            }
        };
        let patience = self.socket.set_read_timeout(Some(PATIENCE));
        patience.expect("a timeout");
        frame
    }

    pub fn call(&mut self, method: &str, params: Value) -> Value {
        self.next_id += 1;
        self.send(&json!({"id": self.next_id, "method": method, "params": params}));
        let mut answer = self.receive().expect("an answer");
        assert_eq!(answer["id"], self.next_id);
        answer["result"].take()
    }
}
