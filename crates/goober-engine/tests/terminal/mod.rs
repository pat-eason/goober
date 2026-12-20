//! An engine whose terminals can be looked at from behind, and an app that uses
//! them through both of its connections.
#![allow(dead_code)] // Not every test binary uses all of it.

use std::collections::{BTreeSet, HashMap};
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::Duration;

use goober_engine::terminal::Terminals;
use goober_engine::{AppOrigin, Context, Registry};
use goober_protocol::frame::{Credit, FrameKind};
use goober_protocol::message::ErrorBody;
use goober_protocol::workspace::ById;
use goober_store::{
    Actor, ContentKind, Id, NewEvent, RowChange, Store, StoreError, Value as Stored, WriteTx,
};
use rusqlite::types::ValueRef;
use serde::Deserialize;
use serde::de::DeserializeOwned;
use serde_json::{Value, json};
use tempfile::TempDir;

use crate::common::{Client, Engine, PATIENCE, play_the_engine, temp_dir, wait_for};

/// Plenty for everything a test prints.
pub const MUCH: u32 = 64 * 1024 * 1024;

/// Not a test. [`start`] runs this binary again with only this in it.
#[test]
#[ignore = "started by other tests"]
fn engine_process() {
    play_the_engine(add_methods);
}

/// An engine for a user whose home folder is empty and whose shell is `sh`, so
/// that nobody's own start-up files run.
pub fn start() -> Engine {
    start_with(temp_dir(), |_| {})
}

/// The same with its data in `dir`, after `change` has had a look at how.
pub fn start_with(dir: TempDir, change: impl FnOnce(&mut Command)) -> Engine {
    start_as("terminal::engine_process", dir, change)
}

/// The same, played by another ignored test.
pub fn start_as(test: &str, dir: TempDir, change: impl FnOnce(&mut Command)) -> Engine {
    let home = home(&dir);
    std::fs::create_dir_all(&home).expect("makes a home");
    let mut command = Command::new(std::env::current_exe().expect("this binary"));
    command
        .env_clear()
        .env("HOME", &home)
        .env("SHELL", "/bin/sh");
    change(&mut command);
    Engine::played_by(test, dir, command)
}

/// The home folder of whoever uses an engine with its data in `dir`.
pub fn home(dir: &TempDir) -> PathBuf {
    dir.path().join("home")
}

// What tests can see that the app cannot --------------------------------------

#[derive(Deserialize)]
struct Query {
    sql: String,
}

#[derive(Deserialize)]
struct Token {
    token: String,
}

#[derive(Deserialize)]
struct Seed {
    path: String,
    state: String,
    /// The path and state of a build worktree.
    build: Option<(String, String)>,
}

#[derive(Deserialize)]
struct Change {
    project: String,
    state: String,
}

pub fn add_methods(context: &Context, registry: &mut Registry) {
    let mut look = |name, look: fn(&Terminals, &str) -> Option<Value>| {
        let terminals = context.terminals.clone();
        registry.method(name, move |_: AppOrigin, params: ById| {
            let seen = look(&terminals, &params.id);
            async { Ok::<_, ErrorBody>(seen) }
        });
    };
    look("test.look", |terminals, id| {
        let look = terminals.look(id)?;
        Some(json!({
            "pid": look.pid,
            "output_bytes": look.output_bytes,
            "input_bytes": look.input_bytes,
            "finishing": look.finishing,
            "status": look.status.map(|status| format!("{status:?}")),
        }))
    });
    look("test.screen", |terminals, id| {
        let screen = terminals.screen(id)?;
        Some(json!({"text": screen.text(), "all": format!("{screen:?}")}))
    });
    look("test.answers", |terminals, id| {
        Some(json!(*terminals.answers(id)?.borrow()))
    });
    let terminals = context.terminals.clone();
    registry.method("test.hook_terminal", move |_: AppOrigin, params: Token| {
        let owner = terminals.hook_terminal(&params.token);
        async move { Ok::<_, ErrorBody>(owner.map(|id| id.to_string())) }
    });
    on_store(context, registry, "test.query", |store, params: Query| {
        table(store, &params.sql).map(|rows| json!(rows))
    });
    on_store(context, registry, "test.seed", seed);
    on_store(context, registry, "test.change", change);
}

fn on_store<P: DeserializeOwned + Send + 'static>(
    context: &Context,
    registry: &mut Registry,
    name: &'static str,
    job: fn(&Store, P) -> Result<Value, StoreError>,
) {
    let database = context.database.clone();
    registry.method(name, move |_: AppOrigin, params: P| {
        let database = database.clone();
        async move {
            let done = database.run(move |store| job(store, params)).await;
            done.map_err(|err| ErrorBody::new(err.code(), err.to_string()))
        }
    });
}

/// The rows of a query, each a list of texts.
fn table(store: &Store, sql: &str) -> Result<Vec<Vec<String>>, StoreError> {
    store.read(|r| {
        r.query(sql, [], |row| {
            (0..row.as_ref().column_count())
                .map(|column| {
                    Ok(match row.get_ref(column)? {
                        ValueRef::Null => "null".to_owned(),
                        ValueRef::Integer(it) => it.to_string(),
                        ValueRef::Real(it) => it.to_string(),
                        ValueRef::Text(it) | ValueRef::Blob(it) => {
                            String::from_utf8_lossy(it).into_owned()
                        }
                    })
                })
                .collect()
        })
    })
}

type Set = (&'static str, Stored);

const CREATED: Set = ("created_seq", Stored::SEQ);
const UPDATED: Set = ("updated_seq", Stored::SEQ);

/// A state that a workspace can be in.
fn state(name: &str) -> Stored {
    const STATES: [&str; 8] = [
        "creating",
        "setup_running",
        "ready",
        "setup_failed",
        "missing",
        "removing",
        "trashed",
        "forgotten",
    ];
    let known = STATES.into_iter().find(|it| *it == name);
    known.expect("a state").into()
}

fn add(tx: &mut WriteTx<'_>, table: &'static str, set: Vec<Set>) -> Result<Id, StoreError> {
    let id = Id::new();
    let row = RowChange::insert(table, [("id", (&id).into())], set);
    tx.append(NewEvent::new(Actor::System, "test.added", table, &id).row(row))?;
    Ok(id)
}

/// A project whose workspace is at this path and in this state. Answers with
/// its id.
fn seed(store: &Store, params: Seed) -> Result<Value, StoreError> {
    let done = store.write(move |tx| {
        let name = tx.text(ContentKind::NAME, "Garden");
        let channel = add(
            tx,
            "channel",
            vec![
                ("name_content_id", (&name).into()),
                ("color", "green".into()),
                ("icon", "leaf".into()),
                CREATED,
                UPDATED,
            ],
        )?;
        let name = tx.text(ContentKind::NAME, "Shed");
        let project = add(
            tx,
            "project",
            vec![
                ("channel_id", (&channel).into()),
                ("name_content_id", (&name).into()),
                ("color", "green".into()),
                ("icon", "leaf".into()),
                CREATED,
                UPDATED,
            ],
        )?;
        let name = tx.text(ContentKind::NAME, "shed");
        let path = tx.text(ContentKind::PATH, params.path);
        add(
            tx,
            "workspace",
            vec![
                ("project_id", (&project).into()),
                ("kind", "folder".into()),
                ("created_by_goober", false.into()),
                ("state", state(&params.state)),
                ("name_content_id", (&name).into()),
                ("path_content_id", (&path).into()),
                CREATED,
                UPDATED,
            ],
        )?;
        if let Some((path, its_state)) = params.build {
            build(tx, &project, path, state(&its_state))?;
        }
        Ok::<_, StoreError>(project.to_string())
    })?;
    Ok(json!(done.value))
}

fn build(
    tx: &mut WriteTx<'_>,
    project: &Id,
    path: String,
    state: Stored,
) -> Result<(), StoreError> {
    let name = tx.text(ContentKind::NAME, "repository");
    let common = tx.text(ContentKind::PATH, Id::new().to_string());
    let main = tx.text(ContentKind::PATH, "/somewhere");
    let repository = add(
        tx,
        "repository",
        vec![
            ("git_common_dir_content_id", (&common).into()),
            ("main_path_content_id", (&main).into()),
            ("name_content_id", (&name).into()),
            CREATED,
            UPDATED,
        ],
    )?;
    let name = tx.text(ContentKind::NAME, "build");
    let path = tx.text(ContentKind::PATH, path);
    let branch = tx.text(ContentKind::BRANCH, "build");
    let base = tx.text(ContentKind::BRANCH, "main");
    add(
        tx,
        "build_worktree",
        vec![
            ("project_id", project.into()),
            ("repository_id", (&repository).into()),
            ("base_ref_content_id", (&base).into()),
            ("base_commit", Stored::commit(&"0123456789".repeat(4))?),
            ("created_by_goober", true.into()),
            ("state", state),
            ("name_content_id", (&name).into()),
            ("path_content_id", (&path).into()),
            ("branch_content_id", (&branch).into()),
            CREATED,
            UPDATED,
        ],
    )?;
    Ok(())
}

/// Put the workspace of a project into another state.
fn change(store: &Store, params: Change) -> Result<Value, StoreError> {
    store.write(move |tx| {
        let project = Id::parse(&params.project)?;
        tx.append(
            NewEvent::new(Actor::System, "test.changed", "project", &project).row(
                RowChange::update(
                    "workspace",
                    [("project_id", (&project).into())],
                    [("state", state(&params.state)), UPDATED],
                ),
            ),
        )?;
        Ok::<_, StoreError>(())
    })?;
    Ok(Value::Null)
}

// The app ---------------------------------------------------------------------

/// What one view has received.
#[derive(Default)]
pub struct Seen {
    /// The snapshot first, and then what came after it.
    pub bytes: Vec<u8>,
    /// How much of it is the snapshot.
    pub snapshot: usize,
    pub ended: bool,
}

impl Seen {
    pub fn live(&self) -> &[u8] {
        &self.bytes[self.snapshot.min(self.bytes.len())..]
    }

    pub fn shows(&self, text: &str) -> bool {
        String::from_utf8_lossy(&self.bytes).contains(text)
    }
}

pub struct App {
    pub control: Client,
    pub stream: Client,
    next_id: u64,
    last_view: u32,
    pub views: HashMap<u32, Seen>,
    /// Every method that was asked for something.
    pub called: BTreeSet<String>,
}

impl App {
    pub fn enter(engine: &Engine) -> Self {
        let mut control = engine.enter();
        let stream = engine.enter_stream(&mut control);
        Self {
            control,
            stream,
            // Far from what the client itself counted so far.
            next_id: 1_000,
            last_view: 0,
            views: HashMap::new(),
            called: BTreeSet::new(),
        }
    }

    /// Send a request without waiting for the answer.
    pub fn send(&mut self, method: &str, params: Value) -> u64 {
        self.next_id += 1;
        self.called.insert(method.to_owned());
        let request = json!({"id": self.next_id, "method": method, "params": params});
        self.control.send(&request);
        self.next_id
    }

    pub fn ask(&mut self, method: &str, params: Value) -> Value {
        let id = self.send(method, params);
        let answer = self.control.receive().expect("an answer");
        assert_eq!(answer["id"], id);
        answer
    }

    /// A request that has to work.
    pub fn call(&mut self, method: &str, params: Value) -> Value {
        let mut answer = self.ask(method, params);
        assert!(answer["error"].is_null(), "{method}: {answer}");
        answer["result"].take()
    }

    /// The code of one that must not.
    pub fn code(&mut self, method: &str, params: Value) -> String {
        let answer = self.ask(method, params);
        let code = answer["error"]["code"].as_str().map(str::to_owned);
        code.unwrap_or_else(|| panic!("{method} was not refused: {answer}"))
    }

    pub fn query(&mut self, sql: &str) -> Vec<Vec<String>> {
        let rows = self.call("test.query", json!({ "sql": sql }));
        serde_json::from_value(rows).expect("rows")
    }

    /// Start a program on a terminal of 80 by 24. Returns its id.
    pub fn spawn(&mut self, argv: &[&str]) -> String {
        self.spawn_with(json!({"argv": argv, "cols": 80, "rows": 24}))
    }

    pub fn spawn_with(&mut self, params: Value) -> String {
        let started = self.call("terminal.spawn", params);
        let id = started["value"]["id"].as_str().expect("an id");
        id.to_owned()
    }

    /// Attach to a terminal and return the number of the view.
    pub fn attach(&mut self, id: &str, credit: u32) -> u32 {
        self.last_view += 1;
        let view = self.last_view;
        let params = json!({"id": id, "view": view, "credit": credit});
        let attached = self.call("terminal.attach", params);
        let snapshot = attached["snapshot_bytes"].as_u64().expect("a size");
        self.views.entry(view).or_default().snapshot = snapshot as usize;
        view
    }

    pub fn grant(&mut self, view: u32, bytes: u32) {
        self.stream.send_bytes(&Credit { view, bytes }.encode());
    }

    pub fn input(&mut self, id: &str, data: &str) {
        self.call("terminal.input", json!({"id": id, "data": data}));
    }

    pub fn look(&mut self, id: &str) -> Value {
        self.call("test.look", json!({ "id": id }))
    }

    /// How much a terminal has printed.
    pub fn printed(&mut self, id: &str) -> u64 {
        self.look(id)["output_bytes"].as_u64().expect("a number")
    }

    /// Wait until a terminal has printed more than `enough` bytes. However slowly,
    /// as long as it goes on.
    pub fn wait_for_output(&mut self, id: &str, enough: u64) {
        let mut now = self.printed(id);
        while now <= enough {
            now = wait_for("more output", || {
                Some(self.printed(id)).filter(|more| *more > now)
            });
        }
    }

    /// Take in one frame.
    fn take(&mut self, kind: FrameKind, payload: &[u8]) {
        assert_eq!(kind, FrameKind::Output);
        let (number, output) = payload.split_first_chunk().expect("a view");
        let seen = self.views.entry(u32::from_be_bytes(*number)).or_default();
        assert!(!seen.ended, "output after the end");
        seen.ended = output.is_empty();
        seen.bytes.extend(output);
    }

    /// Read until `enough` of what `view` has received.
    #[track_caller]
    pub fn read_until(&mut self, view: u32, enough: impl Fn(&Seen) -> bool) -> &Seen {
        while !self.views.get(&view).is_some_and(&enough) {
            let Some(frame) = self.stream.frame_within(PATIENCE) else {
                let seen = self.views.get(&view);
                let bytes = seen.map(|it| String::from_utf8_lossy(&it.bytes).into_owned());
                panic!("still waiting after {bytes:?}");
            };
            self.take(frame.kind, &frame.payload);
        }
        &self.views[&view]
    }

    /// Read until `view` shows `text`.
    #[track_caller]
    pub fn read_to(&mut self, view: u32, text: &str) {
        self.read_until(view, |seen| seen.shows(text));
    }

    /// Read whatever comes until nothing has come for `quiet`.
    pub fn read_rest(&mut self, quiet: Duration) {
        while let Some(frame) = self.stream.frame_within(quiet) {
            self.take(frame.kind, &frame.payload);
        }
    }

    /// Wait until the terminal is in this state, and return it.
    pub fn wait_for_state(&mut self, id: &str, state: &str) -> Value {
        wait_for(state, || {
            let found = self.call("terminal.get", json!({ "id": id }));
            let terminal = found["value"].clone();
            (terminal["state"] == state).then_some(terminal)
        })
    }
}

/// Wait until a program has made this file, and return what is in it.
pub fn read_file(path: &Path) -> String {
    wait_for("a file", || {
        let text = std::fs::read_to_string(path).ok()?;
        text.ends_with('\n').then_some(text)
    })
}

/// A script for `perl`, with `await(NAME)`: wait until that file is in the
/// directory given as the first argument.
///
/// Not for `sh`, which opens the terminal a second time when it starts. macOS
/// treats the end of such a program differently.
pub fn perl(script: &str) -> String {
    format!(
        "$| = 1; sub await {{ until (-e \"$ARGV[0]/$_[0]\") \
         {{ select(undef, undef, undef, 0.01) }} }} {script}"
    )
}
