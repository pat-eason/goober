//! What the tests about removing workspaces need: a Trash that can do the wrong
//! thing, and rows that other services write.

use std::fs;
use std::os::unix::fs::symlink;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use goober_engine::{Context, Registry, TrashCan};
use goober_store::{
    Actor, ContentKind, Id, NewEvent, RowChange, Store, StoreError, Value as Stored,
};
use goober_trash::{FolderTrash, NotTrashed, Trash, TrashedItem};
use serde::Deserialize;
use serde_json::{Value, json};

use super::{Scene, git, try_git};
use crate::common;
use crate::workspace::{self, App};

/// The folder `trash` in the data directory. The file `trash-does` beside it
/// says what goes wrong.
struct OddTrash {
    data_dir: PathBuf,
    folder: FolderTrash,
}

pub fn trash(data_dir: &Path) -> TrashCan {
    Arc::new(OddTrash {
        data_dir: data_dir.to_owned(),
        folder: FolderTrash::new(data_dir.join("trash")),
    })
}

impl Trash for OddTrash {
    fn trash(&self, path: &Path) -> Result<TrashedItem, NotTrashed> {
        let does = fs::read_to_string(self.data_dir.join("trash-does"));
        let does = does.unwrap_or_default();
        let name = path.file_name().expect("a name").to_str().expect("text");
        let beside = |what: &str| path.with_file_name(format!("{name}-{what}"));
        match does.as_str() {
            "" => {}
            "fail" => return Err(NotTrashed),
            "die before" => die(),
            "die after" => {
                self.folder.trash(path).expect("moves it");
                die();
            }
            // The system moves it and does not say where to.
            "say nothing" => {
                self.folder.trash(path).expect("moves it");
                return Ok(TrashedItem {
                    resulting_path: None,
                });
            }
            "swap" => {
                fs::rename(path, beside("away")).expect("rename");
                fs::rename(beside("other"), path).expect("rename");
            }
            "swap with a link" => {
                fs::rename(path, beside("away")).expect("rename");
                symlink(beside("other"), path).expect("link");
            }
            other => panic!("the Trash cannot do this: {other}"),
        }
        self.folder.trash(path)
    }
}

/// As when the power goes.
fn die() -> ! {
    let _ = nix::sys::signal::raise(nix::sys::signal::Signal::SIGKILL);
    unreachable!("it is dead");
}

#[derive(Deserialize)]
struct Row {
    /// The table.
    kind: String,
    project: String,
    path: Option<String>,
    state: Option<String>,
    branch: Option<String>,
    base: Option<String>,
}

pub fn add_methods(context: &Context, registry: &mut Registry) {
    workspace::on_store(context, registry, "test.row", add_row);
    workspace::on_store(context, registry, "test.state", set_state);
    let removal = context.removal.clone();
    registry.method(
        "test.roll_back",
        move |_: goober_engine::AppOrigin, id: String| {
            let removal = removal.clone();
            async move {
                let done = removal.roll_back_build_worktree(id).await;
                let done = done.map_err(goober_protocol::message::ErrorBody::from)?;
                Ok::<_, goober_protocol::message::ErrorBody>(json!({
                    "folder": done.folder_trashed, "branch": done.branch_deleted,
                }))
            }
        },
    );
}

/// What the services of terminals, coding agents, the chat and handoffs write.
fn add_row(store: &Store, row: Row) -> Result<Value, StoreError> {
    let done = store.write(move |tx| {
        let id = Id::new();
        let project = Id::parse(&row.project)?;
        let state = |or: &'static str| {
            let all = [
                "running", "exited", "lost", "parked", "ended", "idle", "working", "done", "ready",
            ];
            let state = row.state.as_deref().unwrap_or(or);
            *all.iter().find(|it| **it == state).expect("a state")
        };
        let mut add = |table: &'static str, set: Vec<(&'static str, Stored)>| {
            let row = RowChange::insert(table, [("id", (&id).into())], set);
            tx.append(NewEvent::new(Actor::System, "test.added", table, &id).row(row))
        };
        match row.kind.as_str() {
            "burst" => {
                let session = Id::parse(row.path.as_deref().expect("a session"))?;
                add(
                    "burst",
                    vec![
                        ("session_id", (&session).into()),
                        ("state", state("running").into()),
                        ("created_seq", Stored::SEQ),
                    ],
                )?;
            }
            "terminal" | "coding_run" => {
                let path = tx.text(ContentKind::PATH, row.path.clone().expect("a path"));
                let mut set = vec![
                    ("project_id", (&project).into()),
                    ("cwd_content_id", (&path).into()),
                    ("created_seq", Stored::SEQ),
                ];
                let table = if row.kind == "terminal" {
                    set.push(("owner", "shell".into()));
                    set.push(("state", state("running").into()));
                    "terminal"
                } else {
                    set.push(("tool", "claude".into()));
                    set.push(("state", state("working").into()));
                    set.push(("updated_seq", Stored::SEQ));
                    "coding_run"
                };
                let row = RowChange::insert(table, [("id", (&id).into())], set);
                tx.append(NewEvent::new(Actor::System, "test.added", table, &id).row(row))?;
            }
            "build_worktree" => {
                let repository = tx.query(
                    "SELECT repository_id FROM workspace WHERE project_id = ?1",
                    [project.as_str()],
                    |row| row.get::<_, String>(0),
                )?;
                let repository = Id::parse(&repository[0])?;
                let path = tx.text(ContentKind::PATH, row.path.clone().expect("a path"));
                let branch = tx.text(ContentKind::BRANCH, row.branch.clone().expect("a branch"));
                let base = tx.text(ContentKind::BRANCH, "refs/heads/main");
                let name = tx.text(ContentKind::NAME, "build");
                let set = vec![
                    ("project_id", (&project).into()),
                    ("repository_id", (&repository).into()),
                    ("base_ref_content_id", (&base).into()),
                    (
                        "base_commit",
                        Stored::commit(row.base.as_deref().expect("a commit"))?,
                    ),
                    ("created_by_goober", true.into()),
                    ("state", state("ready").into()),
                    ("name_content_id", (&name).into()),
                    ("path_content_id", (&path).into()),
                    ("branch_content_id", (&branch).into()),
                    ("created_seq", Stored::SEQ),
                    ("updated_seq", Stored::SEQ),
                ];
                let row = RowChange::insert("build_worktree", [("id", (&id).into())], set);
                let added = NewEvent::new(Actor::System, "test.added", "build_worktree", &id);
                tx.append(added.row(row))?;
            }
            other => panic!("no such row: {other}"),
        }
        Ok::<_, StoreError>(id.to_string())
    })?;
    Ok(json!(done.value))
}

#[derive(Deserialize)]
struct Set {
    table: String,
    id: String,
    state: Option<String>,
    /// Whether Goober made the folder of a workspace.
    ours: Option<bool>,
}

fn set_state(store: &Store, set: Set) -> Result<Value, StoreError> {
    store.write(move |tx| {
        let tables = ["terminal", "coding_run", "burst", "workspace"];
        let table = tables.iter().find(|it| **it == set.table);
        let table = *table.expect("a table");
        let id = Id::parse(&set.id)?;
        let mut row = Vec::new();
        if let Some(state) = &set.state {
            let states = ["exited", "ended", "parked", "finished", "waiting"];
            let state = states.iter().find(|it| *it == state).expect("a state");
            row.push(("state", (*state).into()));
        }
        if let Some(ours) = set.ours {
            row.push(("created_by_goober", ours.into()));
        }
        let row = RowChange::update(table, [("id", (&id).into())], row);
        tx.append(NewEvent::new(Actor::System, "test.changed", table, &id).row(row))?;
        Ok::<_, StoreError>(())
    })?;
    Ok(json!({}))
}

impl Scene {
    /// Where the Trash of this engine is.
    pub fn trash(&self) -> PathBuf {
        self.root().with_file_name("trash")
    }

    /// What is in it.
    pub fn trashed(&self) -> Vec<String> {
        let entries = fs::read_dir(self.trash()).into_iter().flatten();
        let names = entries.map(|it| it.expect("an entry").file_name());
        let mut names: Vec<_> = names
            .map(|it| it.to_str().expect("text").to_owned())
            .collect();
        names.sort();
        names
    }

    /// Make the Trash do something wrong from now on.
    pub fn trash_does(&self, what: &str) {
        fs::write(self.root().with_file_name("trash-does"), what).expect("write");
    }

    pub fn report(&mut self, project: &Value) -> Value {
        let id = &project["workspace"]["id"];
        self.app.call("workspace.report", json!({"id": id}))
    }

    /// Remove a workspace whose report the user has seen a moment before.
    pub fn remove(&mut self, project: &Value) -> Value {
        let seen = self.report(project)["seen"].take();
        self.agree(project, &seen)
    }

    /// Remove a workspace whose report had this `seen`.
    pub fn agree(&mut self, project: &Value, seen: &Value) -> Value {
        let params = json!({"id": project["workspace"]["id"], "seen": seen});
        self.app.call("workspace.remove", params)
    }

    pub fn remove_refused(&mut self, project: &Value, seen: &Value) -> String {
        let params = json!({"id": project["workspace"]["id"], "seen": seen});
        self.app.code("workspace.remove", params)
    }

    pub fn recover(&mut self, project: &Value) -> Value {
        let id = &project["workspace"]["id"];
        self.app.call("workspace.recover", json!({"id": id}))
    }

    /// The project as it is now.
    pub fn now(&mut self, project: &Value) -> Value {
        self.app.value("project.get", json!({"id": project["id"]}))
    }

    pub fn add_row(&mut self, row: Value) -> Value {
        self.app.call("test.row", row)
    }
}

/// The names in one group of a report. None when there is no such group.
pub fn group(report: &Value, kind: &str) -> Option<Vec<String>> {
    let groups = report["groups"].as_array().expect("groups");
    let group = groups.iter().find(|it| it["kind"] == kind)?;
    let items = group["items"].as_array().expect("items");
    let texts = items.iter().map(|it| it["text"].as_str().expect("text"));
    Some(texts.map(str::to_owned).collect())
}

/// The kinds of groups in a report.
pub fn kinds(report: &Value) -> Vec<String> {
    let groups = report["groups"].as_array().expect("groups");
    let kinds = groups.iter().map(|it| it["kind"].as_str().expect("a kind"));
    kinds.map(str::to_owned).collect()
}

/// The worktrees that git has a record of, by the names of their folders.
pub fn records(main: &Path) -> Vec<String> {
    names(&git(main, &LIST))
}

/// Waits until git has only these records. The engine may be taking one away
/// meanwhile, and git refuses to list a record that goes while it looks.
pub fn until_records(main: &Path, wanted: &[&str]) {
    common::wait_for("the record to be cleared", || {
        let listed = try_git(main, &LIST).ok()?;
        (names(&listed) == wanted).then_some(())
    });
}

const LIST: [&str; 3] = ["worktree", "list", "--porcelain"];

fn names(listed: &str) -> Vec<String> {
    let paths = listed.lines().filter_map(|it| it.strip_prefix("worktree "));
    let names = paths.map(|it| Path::new(it).file_name().expect("a name"));
    let mut names: Vec<_> = names
        .map(|it| it.to_str().expect("text").to_owned())
        .collect();
    names.sort();
    names
}
