//! An engine with a conversation in it, and a look at its index from outside.
#![allow(dead_code)] // Not every test binary uses all of it.

use std::collections::BTreeMap;
use std::path::Path;
use std::process::Command;
use std::sync::{Mutex, mpsc};

use goober_engine::search::Search;
use goober_engine::{AppOrigin, Context, Registry};
use goober_protocol::message::ErrorBody;
use goober_store::{Actor, ContentKind, Id, NewEvent, RowChange, StoreError, Value as Stored};
use serde::Deserialize;
use serde_json::{Value, json};
use tempfile::TempDir;

use crate::chat::{self, on_store};
use crate::common::{Engine, play_the_engine, temp_dir};
use crate::delivery::Follower;

/// What the index knows and what it should know.
#[path = "../../../goober-search/tests/common/mod.rs"]
pub mod index;

/// Not a test. [`start`] runs this binary again with only this in it.
#[test]
#[ignore = "started by other tests"]
fn engine_process() {
    play_the_engine(|context, registry| {
        chat::add_methods(context, registry);
        add_methods(context, registry);
    });
}

pub fn start() -> Engine {
    start_with(temp_dir(), |_| {})
}

/// Start it with its data in `dir`, for a user whose shell is `sh` and who has
/// no start-up files.
pub fn start_with(dir: TempDir, change: impl FnOnce(&mut Command)) -> Engine {
    let home = dir.path().join("home");
    std::fs::create_dir_all(&home).expect("makes a home");
    let mut command = Command::new(std::env::current_exe().expect("this binary"));
    command.env("HOME", &home).env("SHELL", "/bin/sh");
    change(&mut command);
    Engine::played_by("search::engine_process", dir, command)
}

/// End it like a crash does, and start another on the same data.
pub fn crash_and_restart(engine: Engine) -> Engine {
    engine.signal(nix::sys::signal::Signal::SIGKILL);
    let (_, dir) = engine.wait();
    start_with(dir, |_| {})
}

#[derive(Deserialize)]
struct Files {
    workspace: String,
    paths: Vec<String>,
}

/// Texts that only later services will write, by the names used below.
#[derive(Deserialize)]
struct Private {
    workspace: String,
    texts: BTreeMap<String, String>,
}

fn add_methods(context: &Context, registry: &mut Registry) {
    // The way the service for changes will call it.
    let search: Search = context.search.clone();
    registry.method("test.files", move |_: AppOrigin, params: Files| {
        let search = search.clone();
        async move {
            let workspace = Id::parse(&params.workspace).expect("an id");
            let done = search.replace_files(workspace, params.paths).await;
            let done = done.map_err(ErrorBody::from)?;
            Ok::<_, ErrorBody>(json!({"files": done.files, "left_out": done.left_out}))
        }
    });
    // Keeps the only thread that writes busy until `test.release`.
    static HELD: Mutex<Option<mpsc::Sender<()>>> = Mutex::new(None);
    let database = context.database.clone();
    registry.method("test.hold", move |_: AppOrigin, _: Value| {
        let (release, released) = mpsc::channel();
        *HELD.lock().expect("no panic") = Some(release);
        let database = database.clone();
        async move {
            let (begun, has_begun) = tokio::sync::oneshot::channel();
            tokio::spawn(async move {
                let hold = move |store: &goober_store::Store| {
                    store.write(move |_| {
                        let _ = begun.send(());
                        let _ = released.recv();
                        Ok::<_, StoreError>(())
                    })
                };
                database.run(hold).await
            });
            has_begun.await.expect("the write begins");
            Ok::<_, ErrorBody>(Value::Null)
        }
    });
    registry.method("test.release", |_: AppOrigin, _: Value| {
        HELD.lock().expect("no panic").take();
        async { Ok::<_, ErrorBody>(Value::Null) }
    });
    on_store(context, registry, "test.private", |store, it: Private| {
        store.write(move |tx| private(tx, it))?;
        Ok(Value::Null)
    });
}

fn private(tx: &mut goober_store::WriteTx<'_>, it: Private) -> Result<(), StoreError> {
    let texts = it.texts;
    let text = |tx: &mut goober_store::WriteTx<'_>, name: &str, kind| {
        tx.text(kind, texts.get(name).map_or("something", String::as_str))
    };
    let add = |tx: &mut goober_store::WriteTx<'_>, table: &'static str, set: Vec<_>| {
        let id = Id::new();
        let row = RowChange::insert(table, [("id", (&id).into())], set);
        tx.append(NewEvent::new(Actor::System, "test.added", table, &id).row(row))?;
        Ok::<_, StoreError>(id)
    };
    let created = ("created_seq", Stored::SEQ);
    let updated = ("updated_seq", Stored::SEQ);

    let [git, path, name] = ["git", "path", "name"].map(|name| text(tx, name, ContentKind::PATH));
    let setup = text(tx, "setup command", ContentKind::SETUP_COMMAND);
    add(
        tx,
        "repository",
        vec![
            ("git_common_dir_content_id", (&git).into()),
            ("main_path_content_id", (&path).into()),
            ("name_content_id", (&name).into()),
            ("setup_content_id", (&setup).into()),
            created.clone(),
            updated.clone(),
        ],
    )?;

    let workspace = Id::parse(&it.workspace)?;
    let anchor = text(tx, "anchor", ContentKind::COMMENT_ANCHOR);
    let quote = text(tx, "quoted line", ContentKind::COMMENT_QUOTE);
    let comment = text(tx, "review comment", ContentKind::COMMENT_BODY);
    add(
        tx,
        "review_comment",
        vec![
            ("workspace_id", (&workspace).into()),
            ("state", "draft".into()),
            ("anchor_status", "current".into()),
            ("anchor_content_id", (&anchor).into()),
            ("quote_content_id", (&quote).into()),
            ("body_content_id", (&comment).into()),
            created.clone(),
        ],
    )?;

    let title = text(tx, "assistant title", ContentKind::TITLE);
    let own = add(
        tx,
        "session",
        vec![
            ("kind", "assistant".into()),
            ("title_content_id", (&title).into()),
            created.clone(),
            updated,
        ],
    )?;
    for (name, kind, author) in [
        ("assistant message", "chat", "assistant"),
        ("assistant tool message", "assistant_tool", "assistant"),
        ("said to the assistant", "chat", "user"),
    ] {
        let body = text(tx, name, ContentKind::MESSAGE);
        add(
            tx,
            "message",
            vec![
                ("session_id", (&own).into()),
                ("kind", kind.into()),
                ("author", author.into()),
                ("body_content_id", (&body).into()),
                ("state", "complete".into()),
                created.clone(),
                ("placed_seq", Stored::SEQ),
            ],
        )?;
    }
    let args = text(tx, "assistant arguments", ContentKind::ASSISTANT_ARGS);
    let result = text(tx, "assistant result", ContentKind::ASSISTANT_RESULT);
    add(
        tx,
        "assistant_action",
        vec![
            ("session_id", (&own).into()),
            ("principal", "assistant".into()),
            ("tool", "rename".into()),
            ("group_id", "tidy".into()),
            ("tier", "card".into()),
            ("args_content_id", (&args).into()),
            ("result_content_id", (&result).into()),
            ("state", "executed".into()),
            created,
        ],
    )?;
    Ok(())
}

/// What the tests ask about all the time.
pub trait Finds {
    fn search(&mut self, params: Value) -> Value;

    /// The ids of what is found, as `kind id`.
    fn finds(&mut self, text: &str) -> Vec<String> {
        let found = self.search(json!({ "text": text }));
        let groups = found["groups"].as_array().expect("a list").iter();
        let hits = groups.flat_map(|group| {
            let kind = group["kind"].as_str().expect("a kind");
            let hits = group["hits"].as_array().expect("a list").iter();
            hits.map(move |hit| format!("{kind} {}", hit["id"].as_str().expect("an id")))
        });
        hits.collect()
    }
}

impl Finds for Follower {
    fn search(&mut self, params: Value) -> Value {
        self.call("search.query", params)
    }
}

/// The files under `dir` with any two letters of this text in a row.
pub fn files_with_letters(dir: &Path, canary: &index::Canary) -> Vec<String> {
    let mut found = Vec::new();
    for entry in std::fs::read_dir(dir).expect("lists") {
        let path = entry.expect("an entry").path();
        if path.is_dir() {
            found.extend(files_with_letters(&path, canary));
        } else if path.is_file() {
            let bytes = std::fs::read(&path).expect("reads");
            if canary.pieces_in(&bytes) > 0 {
                found.push(path.display().to_string());
            }
        }
    }
    found
}

/// Every byte of the index's own tables.
pub fn index_bytes(data_dir: &Path) -> Vec<u8> {
    let db = index::raw(data_dir);
    let mut bytes = Vec::new();
    for sql in [
        "SELECT block FROM search_fts_data",
        "SELECT CAST(term AS BLOB) FROM search_fts_idx",
        "SELECT sz FROM search_fts_docsize",
        "SELECT CAST(concat(k, v) AS BLOB) FROM search_fts_config",
        "SELECT CAST(concat_ws('|', kind, ref_id, scope_id) AS BLOB) FROM search_doc",
        "SELECT CAST(concat_ws('|', title, body) AS BLOB) FROM search_text",
    ] {
        let mut rows = db.prepare(sql).expect("prepares");
        let rows = rows.query_map([], |row| row.get::<_, Vec<u8>>(0));
        for row in rows.expect("runs") {
            bytes.extend(row.expect("reads"));
            bytes.push(0);
        }
    }
    bytes
}
