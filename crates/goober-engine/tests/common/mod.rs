//! A real engine in a directory of its own, and a client for it.
#![allow(dead_code)] // Not every test binary uses all of it.

use std::fs::{self, File};
use std::io::{BufRead, BufReader, ErrorKind, Read, Write};
use std::net::Shutdown;
use std::os::unix::net::UnixStream;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, ExitStatus, Stdio};
use std::sync::mpsc;
use std::thread;
use std::time::{Duration, Instant};

use goober_protocol::frame::{FrameDecoder, FrameKind, encode};
use goober_protocol::handshake::PROTOCOL_VERSION;
use serde_json::{Value, json};
use tempfile::TempDir;

/// Long enough for a busy machine. Only a failing test waits this long.
pub const PATIENCE: Duration = Duration::from_secs(30);

pub const ENGINE: &str = env!("CARGO_BIN_EXE_goober-engine");

/// A short path: the socket's has to fit in 103 bytes.
pub fn temp_dir() -> TempDir {
    tempfile::Builder::new()
        .prefix("gb-")
        .tempdir_in("/tmp")
        .expect("temporary directory")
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
}

impl Engine {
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
        let mut engine = Self { dir, child };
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
        Client::connect(&self.run_dir()).expect("connect")
    }

    /// Connect as the app does.
    pub fn enter(&self) -> Client {
        let mut client = self.connect();
        client.send(&hello(&self.token()));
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

pub struct Client {
    socket: UnixStream,
    decoder: FrameDecoder,
    next_id: u64,
}

impl Client {
    pub fn connect(run_dir: &Path) -> std::io::Result<Self> {
        let socket = UnixStream::connect(run_dir.join("engine.sock"))?;
        socket.set_read_timeout(Some(PATIENCE))?;
        Ok(Self {
            socket,
            decoder: FrameDecoder::default(),
            next_id: 0,
        })
    }

    /// Write whatever the engine still takes. It may have hung up already.
    pub fn send_bytes(&mut self, bytes: &[u8]) {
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
        let mut chunk = [0; 16 * 1024];
        loop {
            if let Some(frame) = self.decoder.next_frame().expect("a good frame") {
                return Some(serde_json::from_slice(&frame.payload).expect("JSON"));
            }
            match self.socket.read(&mut chunk) {
                Ok(0) => return None,
                Ok(length) => self.decoder.feed(&chunk[..length]),
                Err(err) if err.kind() == ErrorKind::WouldBlock => panic!("the engine is silent"),
                Err(_) => return None,
            }
        }
    }

    pub fn call(&mut self, method: &str, params: Value) -> Value {
        self.next_id += 1;
        self.send(&json!({"id": self.next_id, "method": method, "params": params}));
        let mut answer = self.receive().expect("an answer");
        assert_eq!(answer["id"], self.next_id);
        answer["result"].take()
    }
}
