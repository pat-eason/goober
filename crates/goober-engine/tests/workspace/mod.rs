//! An engine with a few methods for looking behind the protocol, and what the
//! tests of the workspace service share.
#![allow(dead_code)] // Not every test binary uses all of it.

use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::hash::{BuildHasher, RandomState};
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::Duration;

use goober_engine::workspace::{Rows, WorkspaceError};
use goober_engine::{AppOrigin, Context, Registry};
use goober_protocol::message::ErrorBody;
use goober_protocol::workspace::{RenameProject, StoredText};
use goober_store::{Actor, ContentId, Id, Store, StoreError};
use rusqlite::types::ValueRef;
use serde::Deserialize;
use serde::de::DeserializeOwned;
use serde_json::{Value, json};
use tempfile::TempDir;

use crate::common::{Engine, play_the_engine, temp_dir};
use crate::delivery::Follower;

mod seed;
mod settings;
pub mod worktrees;

/// Not a test. [`start`] runs this binary again with only this in it.
#[test]
#[ignore = "started by other tests"]
fn engine_process() {
    play_the_engine(|context, registry| {
        worktrees::provide(context);
        add_methods(context, registry);
    });
}

pub fn start() -> Engine {
    start_with(temp_dir(), |_| {})
}

/// Start it with its data in `dir`, after `change` has had a look at how.
pub fn start_with(dir: TempDir, change: impl FnOnce(&mut Command)) -> Engine {
    let mut command = Command::new(std::env::current_exe().expect("this binary"));
    change(&mut command);
    Engine::played_by("workspace::engine_process", dir, command)
}

#[derive(Deserialize)]
struct Query {
    sql: String,
}

#[derive(Deserialize)]
struct Ids {
    ids: Vec<String>,
}

#[derive(Deserialize)]
struct One {
    id: String,
}

pub fn add_methods(context: &Context, registry: &mut Registry) {
    on_store(context, registry, "test.query", |store, params: Query| {
        store.read(|r| Ok(json!(table(r, &params.sql)?)))
    });
    on_store(context, registry, "test.rebuild", |store, _: Value| {
        Ok(json!(is_in_the_log(store)?))
    });
    on_store(context, registry, "test.purge", |store, params: Ids| {
        let ids: Result<Vec<_>, _> = params.ids.iter().map(|id| ContentId::parse(id)).collect();
        let outcome = store.purge(Actor::User, &ids?)?;
        Ok(json!(format!("{outcome:?}")))
    });
    on_store(context, registry, "test.seed", seed::seed);
    settings::add_methods(context, registry);

    // The way the assistant will call it: as somebody who is not the user.
    let workspace = context.workspace.clone();
    registry.method("test.rename_as_assistant", {
        move |_: AppOrigin, params: RenameProject| {
            let workspace = workspace.clone();
            async move {
                let renamed = workspace.rename_project(Actor::Assistant, params).await;
                renamed.map_err(ErrorBody::from)
            }
        }
    });
    let workspace = context.workspace.clone();
    registry.method("test.participants", move |_: AppOrigin, params: One| {
        let workspace = workspace.clone();
        async move {
            let id = Id::parse(&params.id).map_err(WorkspaceError::from)?;
            let found = workspace.participants(id).await?;
            Ok::<_, ErrorBody>(found.map(|it| {
                let about = |about: Option<(ContentId, StoredText)>| about.map(|(_, text)| text);
                json!({
                    "state": it.state,
                    "profile": about(it.profile),
                    "profile_now": about(it.profile_now),
                    "lead": it.lead.map(|lead| lead.to_string()),
                    "agents": it.agents.iter().map(|agent| json!({
                        "id": agent.id.as_str(),
                        "handle": agent.handle,
                        "provider": agent.provider,
                        "model": agent.model,
                        "persona": agent.persona,
                        "archived": agent.archived,
                    })).collect::<Vec<_>>(),
                })
            }))
        }
    });
}

pub fn on_store<P: DeserializeOwned + Send + 'static>(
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
fn table(db: &impl Rows, sql: &str) -> Result<Vec<Vec<String>>, StoreError> {
    db.rows(sql, [], |row| {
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
}

/// Whether a rebuild from the log makes the tables as they were.
///
/// What is written while they are compared would look like a difference: when a
/// program ends, its run and its terminal say so one after the other. So this waits
/// until nothing is written, and looks again if something was anyway.
pub fn is_in_the_log(store: &Store) -> Result<bool, StoreError> {
    let last = |store: &Store| store.read(|r| table(r, "SELECT max(seq) FROM events"));
    loop {
        let until = last(store)?;
        std::thread::sleep(Duration::from_millis(20));
        let before = dump(store)?;
        if last(store)? != until {
            continue;
        }
        store.rebuild_projections()?;
        let after = dump(store)?;
        if last(store)? == until {
            return Ok(before == after);
        }
    }
}

/// Everything that a rebuild has to bring back.
fn dump(store: &Store) -> Result<BTreeMap<String, Vec<Vec<String>>>, StoreError> {
    store.read(|r| {
        let names = table(
            r,
            "SELECT name FROM sqlite_schema WHERE type = 'table' AND name NOT LIKE 'sqlite_%'
               AND name NOT LIKE 'search_%' AND name NOT IN ('events', 'content', 'purge_pending')",
        )?;
        let names = names.into_iter().flatten();
        names
            .map(|name| {
                let mut rows = table(r, &format!("SELECT * FROM \"{name}\""))?;
                rows.sort();
                Ok((name, rows))
            })
            .collect()
    })
}

/// What the tests ask the engine for.
pub trait App {
    /// The value of a call that has to work.
    fn value(&mut self, method: &str, params: Value) -> Value;
    /// The code and the message of one that must not.
    fn refusal(&mut self, method: &str, params: Value) -> (String, String);
    fn code(&mut self, method: &str, params: Value) -> String {
        self.refusal(method, params).0
    }
    fn query(&mut self, sql: &str) -> Vec<Vec<String>>;
    fn agent(&mut self, handle: &str) -> String;
    fn channel(&mut self, agents: &[&str]) -> String;
    /// A project in an existing folder.
    fn folder(&mut self, channel: &str, name: &str, path: &Path) -> Value;
}

impl App for Follower {
    fn value(&mut self, method: &str, params: Value) -> Value {
        self.call(method, params)["value"].take()
    }

    fn refusal(&mut self, method: &str, params: Value) -> (String, String) {
        let answer = self.ask(method, params);
        let text = |field: &str| answer["error"][field].as_str().map(str::to_owned);
        let refused = text("code").zip(text("message"));
        refused.unwrap_or_else(|| panic!("{method} was not refused: {answer}"))
    }

    fn query(&mut self, sql: &str) -> Vec<Vec<String>> {
        let rows = self.call("test.query", json!({ "sql": sql }));
        serde_json::from_value(rows).expect("rows")
    }

    fn agent(&mut self, handle: &str) -> String {
        let params = json!({
            "handle": handle, "name": "An agent", "provider": "anthropic", "model": "claude-opus-5",
        });
        id(&self.value("agent.create", params)["agent"])
    }

    fn channel(&mut self, agents: &[&str]) -> String {
        id(&self.value(
            "channel.create",
            json!({"name": "Garden", "agents": agents}),
        ))
    }

    fn folder(&mut self, channel: &str, name: &str, path: &Path) -> Value {
        self.value("project.create", folder_params(channel, name, path))
    }
}

pub fn folder_params(channel: &str, name: &str, path: &Path) -> Value {
    json!({
        "channel_id": channel,
        "name": name,
        "workspace": {"kind": "folder", "path": path},
    })
}

pub fn id(value: &Value) -> String {
    value["id"].as_str().expect("an id").to_owned()
}

/// A directory of the test's own, beside the engine's data and not around it.
/// Its path is the drive's own spelling.
pub fn folders() -> (TempDir, PathBuf) {
    let dir = temp_dir();
    let real = dir.path().canonicalize().expect("exists");
    (dir, real)
}

/// Text that can be recognised from any eight letters of it, and that is a
/// valid name, handle, branch and folder.
#[derive(Clone, Debug)]
pub struct Canary(pub String);

/// What a canary is made of. Without vowels, so that no word gets in the way.
const LETTERS: &[u8; 16] = b"bcdfghjkmpqtvwxz";
const PIECE: usize = 8;

impl Canary {
    pub fn new() -> Self {
        let random = RandomState::new();
        let letter = |place: u64| {
            let number = random.hash_one((place, std::process::id()));
            char::from(LETTERS[(number % 16) as usize])
        };
        Self((0..24).map(letter).collect())
    }

    pub fn is_in(&self, bytes: &[u8]) -> bool {
        !found_in(bytes, &[self]).is_empty()
    }
}

/// Which of these have a piece in `bytes`, by their number.
fn found_in(bytes: &[u8], canaries: &[&Canary]) -> BTreeSet<usize> {
    let mut pieces = HashMap::new();
    for (number, canary) in canaries.iter().enumerate() {
        pieces.extend(canary.0.as_bytes().windows(PIECE).map(|it| (it, number)));
    }
    let lower = bytes.to_ascii_lowercase();
    let runs = lower.split(|byte| !LETTERS.contains(byte));
    runs.flat_map(|run| run.windows(PIECE))
        .filter_map(|piece| pieces.get(piece).copied())
        .collect()
}

/// The files under `dir` that hold a piece of any of these, by name.
pub fn files_with(dir: &Path, canaries: &[&Canary]) -> Vec<String> {
    let mut found = Vec::new();
    let mut entries: Vec<_> = std::fs::read_dir(dir)
        .expect("lists")
        .map(|entry| entry.expect("an entry").path())
        .collect();
    entries.sort();
    for path in entries {
        if path.is_dir() {
            found.extend(files_with(&path, canaries));
        } else if path.is_file() {
            let bytes = std::fs::read(&path).expect("reads");
            for number in found_in(&bytes, canaries) {
                let name = path.file_name().expect("a name").to_string_lossy();
                found.push(format!("{name}: {}", canaries[number].0));
            }
        }
    }
    found
}
