//! What the tests about the files of a workspace share.

use std::path::Path;
use std::sync::Arc;

use goober_engine::files::{IgnoreProvider, Ignored, Marks};
use goober_engine::workspace::WorkspaceError;
use goober_engine::{AppOrigin, Context, Registry};
use goober_protocol::files::FileMark;
use goober_protocol::message::{Empty, ErrorBody};
use goober_store::{
    Actor, ContentKind, Id, NewEvent, RowChange, Store, StoreError, Value as Stored,
};
use serde::Deserialize;
use serde_json::{Value, json};

use super::Scene;
use crate::delivery::Follower;
use crate::workspace::{self, App, id};

/// Ignores every path with one of these names in it, or cannot tell.
struct Names(Option<Vec<String>>);

impl IgnoreProvider for Names {
    fn ignored(&self, _: &Id, paths: Vec<String>) -> Ignored<'_> {
        Box::pin(async move {
            let names = self.0.as_ref();
            let names = names.ok_or_else(|| WorkspaceError::refused("test_broken", "broken"))?;
            let ignored = |path: &String| path.split('/').any(|it| names.iter().any(|n| n == it));
            Ok(paths.iter().map(ignored).collect())
        })
    }

    fn marks(&self, workspace: &Id, folder: String, names: Vec<String>) -> Marks<'_> {
        let paths = names.iter().map(|name| format!("{folder}/{name}"));
        let ignored = self.ignored(workspace, paths.collect());
        Box::pin(async move {
            let ignored = ignored.await?.into_iter();
            Ok(Some(
                ignored.map(|it| it.then_some(FileMark::Ignored)).collect(),
            ))
        })
    }
}

#[derive(Deserialize)]
struct Ignore {
    names: Option<Vec<String>>,
}

#[derive(Deserialize)]
struct Build {
    project: String,
    path: String,
}

pub fn add_methods(context: &Context, registry: &mut Registry) {
    let files = context.files.clone();
    registry.method("test.ignore", move |_: AppOrigin, params: Ignore| {
        files.provide_ignored(Arc::new(Names(params.names)));
        async { Ok::<_, ErrorBody>(Empty {}) }
    });
    let files = context.files.clone();
    registry.method("test.watching", move |_: AppOrigin, _: Empty| {
        let watching = files.watching();
        async move { Ok::<_, ErrorBody>(watching) }
    });
    workspace::on_store(context, registry, "test.add_build", add_build);
}

/// A worktree that a build has for itself. Another service will make these.
fn add_build(store: &Store, build: Build) -> Result<Value, StoreError> {
    let done = store.write(move |tx| {
        let (id, project) = (Id::new(), Id::parse(&build.project)?);
        let found = tx.query(
            "SELECT repository_id, base_commit FROM workspace WHERE project_id = ?1",
            [project.as_str()],
            |row| Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?)),
        )?;
        let (repository, commit) = &found[0];
        let repository = Id::parse(repository)?;
        let path = tx.text(ContentKind::PATH, build.path);
        let branch = tx.text(ContentKind::BRANCH, "build");
        let base = tx.text(ContentKind::BRANCH, "refs/heads/main");
        let name = tx.text(ContentKind::NAME, "build");
        let set = [
            ("project_id", (&project).into()),
            ("repository_id", (&repository).into()),
            ("base_ref_content_id", (&base).into()),
            ("base_commit", Stored::commit(commit)?),
            ("created_by_goober", true.into()),
            ("state", "ready".into()),
            ("name_content_id", (&name).into()),
            ("path_content_id", (&path).into()),
            ("branch_content_id", (&branch).into()),
            ("created_seq", Stored::SEQ),
            ("updated_seq", Stored::SEQ),
        ];
        let row = RowChange::insert("build_worktree", [("id", (&id).into())], set);
        let event = NewEvent::new(Actor::System, "test.added", "build_worktree", &id);
        tx.append(event.row(row))?;
        Ok::<_, StoreError>(id.to_string())
    });
    Ok(json!(done?.value))
}

/// What the tests ask about files.
pub trait Look: App {
    fn ask_for(&mut self, method: &str, params: Value) -> Value;

    fn list(&mut self, workspace: &str, folder: &str) -> Value {
        let params = json!({"workspace_id": workspace, "folder": folder});
        self.ask_for("files.list", params)
    }

    /// What is in a folder, as `kind name`.
    fn names(&mut self, workspace: &str, folder: &str) -> Vec<String> {
        let list = self.list(workspace, folder);
        let entries = list["result"]["entries"].as_array();
        let entries = entries.unwrap_or_else(|| panic!("{list}")).iter();
        let text = |it: &Value| it.as_str().expect("a text").to_owned();
        entries
            .map(|it| format!("{} {}", text(&it["kind"]), text(&it["name"])))
            .collect()
    }

    fn read(&mut self, workspace: &str, path: &str) -> Value {
        let params = json!({"workspace_id": workspace, "path": path});
        self.ask_for("files.read", params)
    }

    /// The text of a file, or why there is none.
    fn text(&mut self, workspace: &str, path: &str) -> Result<String, String> {
        let read = self.read(workspace, path);
        let text = |it: &Value| it.as_str().map(str::to_owned);
        if let Some(code) = text(&read["error"]["code"]) {
            return Err(code);
        }
        let content = &read["result"];
        let state = text(&content["state"]).expect("a state");
        text(&content["text"]["text"]).ok_or(state)
    }

    /// Tried again when it took too long: on a busy Mac the system can need more
    /// time to begin than the engine waits, and that is not what a test is about.
    fn watch(&mut self, workspace: &str) -> Value {
        let mut tries = 0;
        loop {
            let answer = self.ask_for("files.watch", json!({"workspace_id": workspace}));
            tries += 1;
            if tries == 12 || answer["error"]["code"] != "files_timeout" {
                return answer;
            }
        }
    }

    fn unwatch(&mut self, workspace: &str) {
        let done = self.ask_for("files.unwatch", json!({"workspace_id": workspace}));
        assert_eq!(done["result"], json!({}), "{done}");
    }

    fn watching(&mut self) -> Value {
        self.ask_for("test.watching", json!({}))["result"].clone()
    }
}

impl Look for Follower {
    fn ask_for(&mut self, method: &str, params: Value) -> Value {
        self.ask(method, params)
    }
}

impl Scene {
    /// A project in a folder as it is. Returns the id of its workspace.
    pub fn in_folder(&mut self, name: &str) -> String {
        let path = self.real.join(name);
        std::fs::create_dir_all(&path).expect("create");
        self.workspace_at(&path)
    }

    pub fn workspace_at(&mut self, path: &Path) -> String {
        let made = self.app.folder(&self.channel, "A folder", path);
        id(&made["workspace"])
    }
}
