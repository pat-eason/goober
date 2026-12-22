//! An engine that writes events when told to, and a client that follows them.
//!
//! The engine here is this test binary, started again as a process of its own:
//! the whole engine, with a few methods of the tests' beside its own.
#![allow(dead_code)] // Not every test binary uses all of it.

use std::collections::{BTreeMap, VecDeque};
use std::path::PathBuf;
use std::process::Command;
use std::time::{Duration, Instant};

use goober_engine::spawn::{Environment, Program};
use goober_engine::{AppOrigin, Context, Registry};
use goober_protocol::message::{Empty, ErrorBody};
use goober_store::{Actor, ContentId, ContentKind, Id, NewEvent, PurgeOutcome, Store, StoreError};
use goober_store::{RowChange, Value as Stored};
use serde::Deserialize;
use serde_json::{Value, json};
use tempfile::TempDir;

use crate::common::{Client, Engine, play_the_engine, temp_dir};

/// Not a test. [`start`] runs this binary again with only this in it.
#[test]
#[ignore = "started by other tests"]
fn engine_process() {
    play_the_engine(add_methods);
}

pub fn start() -> Engine {
    let command = Command::new(std::env::current_exe().expect("this binary"));
    start_as(temp_dir(), command)
}

/// Start it with its data in `dir` and with this file mode mask, as a user with
/// that mask would.
pub fn start_under(mask: &str, dir: TempDir) -> Engine {
    let mut command = Command::new("/bin/sh");
    command
        .args(["-c", "umask \"$0\"; exec \"$@\"", mask])
        .arg(std::env::current_exe().expect("this binary"));
    start_as(dir, command)
}

fn start_as(dir: TempDir, command: Command) -> Engine {
    Engine::played_by("delivery::engine_process", dir, command)
}

#[derive(Deserialize)]
struct Append {
    count: usize,
    /// How many ids each event carries beside its own.
    #[serde(default)]
    ids: usize,
}

#[derive(Deserialize)]
struct Text {
    text: String,
}

#[derive(Deserialize)]
struct MakeFiles {
    dir: PathBuf,
    terminal: bool,
}

#[derive(Deserialize)]
struct Live {
    kind: String,
    payload: Value,
}

fn add_methods(context: &Context, registry: &mut Registry) {
    on_store(context, registry, "test.append", append);
    on_store(context, registry, "test.roll_back", roll_back);
    on_store(context, registry, "test.write_text", write_text);
    on_store(context, registry, "test.purge_text", purge_text);
    on_store(context, registry, "test.snapshot", snapshot);
    registry.method("test.tasks", |_: AppOrigin, _: Empty| async {
        let runtime = tokio::runtime::Handle::current().metrics();
        Ok::<_, ErrorBody>(runtime.num_alive_tasks())
    });
    registry.method("test.repeat", |_: AppOrigin, params: Text| async {
        Ok::<_, ErrorBody>(params.text)
    });
    registry.method("test.make_files", |_: AppOrigin, params: MakeFiles| async {
        make_files(params)
            .await
            .map_err(|err| ErrorBody::new("make_files", err.to_string()))
    });
    let subscriptions = context.subscriptions.clone();
    registry.method("test.live", move |_: AppOrigin, live: Live| {
        let sent = subscriptions.live(&live.kind, live.payload);
        async move { sent.map_err(|err| ErrorBody::new("live", err.to_string())) }
    });
}

/// Let a child of the engine make a file and a directory in `dir`, the way a
/// program does that says nothing about their modes.
async fn make_files(params: MakeFiles) -> Result<bool, Box<dyn std::error::Error + Send + Sync>> {
    let program = Program::new("/bin/sh", Environment::new())
        .args(["-c", "echo x >file && /bin/mkdir directory"])
        .dir(params.dir);
    if !params.terminal {
        return Ok(program.spawn()?.wait().await?.success());
    }
    let pair = nix::pty::openpty(None, None)?;
    let device = nix::unistd::ttyname(&pair.slave)?;
    let mut child = program.terminal(device).spawn()?;
    Ok(child.wait().await?.success())
}

fn on_store<P>(
    context: &Context,
    registry: &mut Registry,
    name: &'static str,
    job: fn(&Store, P) -> Result<Value, StoreError>,
) where
    P: for<'de> Deserialize<'de> + Send + 'static,
{
    let database = context.database.clone();
    registry.method(name, move |_: AppOrigin, params: P| {
        let database = database.clone();
        async move {
            let done = database.run(move |store| job(store, params)).await;
            done.map_err(|err| ErrorBody::new(err.code(), err.to_string()))
        }
    });
}

/// One commit for each event. Says how long they took.
fn append(store: &Store, params: Append) -> Result<Value, StoreError> {
    let mut times = Vec::with_capacity(params.count);
    let mut last = 0;
    for number in 0..params.count {
        let started = Instant::now();
        let done = store.write(move |tx| {
            let more: Vec<Id> = (0..params.ids).map(|_| Id::new()).collect();
            let mut event = NewEvent::new(Actor::User, "test.noted", "test", &Id::new())
                .data("number", number as i64);
            if !more.is_empty() {
                event = event.data("more", Stored::ids(&more));
            }
            tx.append(event)
        })?;
        times.push(started.elapsed());
        last = done.last_seq;
    }
    let times: Vec<_> = times.iter().map(Duration::as_micros).collect();
    Ok(json!({"seq": last, "times_us": times}))
}

/// The same on a store of this process, with no engine around it.
pub fn append_alone(store: &Store, count: usize) -> Value {
    append(store, Append { count, ids: 0 }).expect("appends")
}

/// Appends an event and then changes its mind.
fn roll_back(store: &Store, _: Empty) -> Result<Value, StoreError> {
    let failed = store.write(|tx| {
        tx.append(NewEvent::new(
            Actor::User,
            "test.undone",
            "test",
            &Id::new(),
        ))?;
        Err::<(), _>(StoreError::Nested)
    });
    Ok(json!(failed.is_err()))
}

/// A profile with this text. Answers with the id of the text.
fn write_text(store: &Store, params: Text) -> Result<Value, StoreError> {
    let done = store.write(move |tx| {
        let text = tx.text(ContentKind::PROFILE, params.text);
        let id = Id::new();
        tx.append(
            NewEvent::new(Actor::User, "profile.created", "profile", &id)
                .data("name_content_id", &text)
                .row(RowChange::insert(
                    "profile",
                    [("id", (&id).into())],
                    [
                        ("name_content_id", (&text).into()),
                        ("updated_seq", Stored::SEQ),
                    ],
                )),
        )?;
        Ok::<_, StoreError>(text.to_string())
    })?;
    Ok(json!(done.value))
}

fn purge_text(store: &Store, params: Text) -> Result<Value, StoreError> {
    let outcome = store.purge(Actor::User, &[ContentId::parse(&params.text)?])?;
    Ok(json!(outcome == PurgeOutcome::Finished))
}

/// What a service would answer with: the state, and the event it goes up to.
fn snapshot(store: &Store, _: Empty) -> Result<Value, StoreError> {
    let state = store.read(|r| {
        r.query(
            "SELECT count(*), coalesce(max(seq), 0) FROM events",
            [],
            |row| Ok((row.get::<_, i64>(0)?, row.get::<_, i64>(1)?)),
        )
    })?;
    let (count, seq) = state.first().copied().unwrap_or_default();
    Ok(json!({"count": count, "seq": seq}))
}

/// A client that keeps pushed messages apart from answers.
pub struct Follower {
    client: Client,
    next_id: u64,
    pushed: VecDeque<Value>,
}

impl Follower {
    pub fn enter(engine: &Engine) -> Self {
        Self {
            client: engine.enter(),
            next_id: 0,
            pushed: VecDeque::new(),
        }
    }

    /// Send a request without waiting for the answer.
    pub fn send(&mut self, method: &str, params: Value) -> u64 {
        self.next_id += 1;
        let request = json!({"id": self.next_id, "method": method, "params": params});
        self.client.send(&request);
        self.next_id
    }

    /// The answer to `id`. What is pushed before it is kept.
    pub fn answer(&mut self, id: u64) -> Value {
        loop {
            let message = self.client.receive().expect("an answer");
            if message["push"].is_string() {
                self.pushed.push_back(message);
            } else {
                assert_eq!(message["id"], id);
                return message;
            }
        }
    }

    /// The answers to these, whichever comes first.
    pub fn answers<const N: usize>(&mut self, ids: [u64; N]) -> [Value; N] {
        let mut found = BTreeMap::new();
        while found.len() < N {
            let message = self.client.receive().expect("an answer");
            match message["id"].as_u64() {
                Some(id) => {
                    assert!(ids.contains(&id), "{message}");
                    found.insert(id, message);
                }
                None => self.pushed.push_back(message),
            }
        }
        ids.map(|id| found.remove(&id).expect("one for each"))
    }

    /// Wait until the engine has closed the connection.
    pub fn wait_for_the_end(&mut self) {
        while self.client.receive().is_some() {}
    }

    pub fn ask(&mut self, method: &str, params: Value) -> Value {
        let id = self.send(method, params);
        self.answer(id)
    }

    /// Like `ask`, for a request that has to work.
    pub fn call(&mut self, method: &str, params: Value) -> Value {
        let mut answer = self.ask(method, params);
        assert!(answer["error"].is_null(), "{method}: {answer}");
        answer["result"].take()
    }

    pub fn subscribe(&mut self, since_seq: u64) -> u64 {
        let answer = self.call("events.subscribe", json!({"since_seq": since_seq}));
        answer["seq"].as_u64().expect("a number")
    }

    /// The error code for trying to subscribe like this.
    pub fn refused(&mut self, params: Value) -> String {
        let answer = self.ask("events.subscribe", params);
        answer["error"]["code"]
            .as_str()
            .expect("an error")
            .to_owned()
    }

    /// Append this many events and return the last answer. Not all in one
    /// request: a slow machine may need longer for thousands of commits than a
    /// client waits for an answer.
    pub fn append(&mut self, count: usize) -> Value {
        let mut left = count;
        loop {
            let now = left.min(500);
            let answer = self.call("test.append", json!({"count": now}));
            left -= now;
            if left == 0 {
                return answer;
            }
        }
    }

    /// The next pushed message.
    pub fn next(&mut self) -> Value {
        if let Some(message) = self.pushed.pop_front() {
            return message;
        }
        let message = self.client.receive().expect("a message");
        assert!(message["push"].is_string(), "{message}");
        message
    }

    /// Wait for an event of this kind. The answer to a request that is under way can
    /// come before it and is dropped.
    pub fn until_told(&mut self, kind: &str) {
        let mut pushed = std::mem::take(&mut self.pushed).into_iter();
        while pushed
            .next()
            .unwrap_or_else(|| self.client.receive().expect("a message"))["kind"]
            != kind
        {}
        self.pushed = pushed.collect();
    }

    /// The number of the next message, which has to be an event.
    pub fn next_seq(&mut self) -> u64 {
        let message = self.next();
        assert_eq!(message["push"], "event", "{message}");
        message["seq"].as_u64().expect("a number")
    }

    /// Receive exactly the events after `after` up to `last`, in order.
    pub fn follow(&mut self, after: u64, last: u64) {
        for expected in after + 1..=last {
            assert_eq!(self.next_seq(), expected);
        }
    }

    /// How many messages were pushed before the answers received so far.
    pub fn pushed_already(&self) -> usize {
        self.pushed.len()
    }

    /// What has been pushed by the time the engine answers another request.
    pub fn pushed_so_far(&mut self) -> Vec<Value> {
        self.call("engine.ping", json!({}));
        self.pushed.drain(..).collect()
    }

    /// Check that nothing is pushed any more, whatever happens.
    pub fn assert_silent(&mut self) {
        self.append(10);
        self.call("test.live", json!({"kind": "test.live", "payload": 1}));
        // Long enough for the events to be read and sent, if they would be.
        std::thread::sleep(Duration::from_millis(100));
        assert_eq!(self.pushed_so_far(), Vec::<Value>::new());
    }
}
