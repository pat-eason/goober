//! What the tests about the work area share: how to write a layout down, and how
//! to look at one.
#![allow(dead_code)] // Not every test binary uses all of it.

use std::fs;
use std::path::{Path, PathBuf};

use goober_store::Id;
use serde_json::{Value, json};

use crate::agents::{Tool, Yard};
use crate::common::{Engine, wait_for};
use crate::delivery::Follower;
use crate::projws;
use crate::workspace::{App, id};

pub fn new_id() -> String {
    Id::new().to_string()
}

pub fn tab(kind: &str, of: impl Into<Value>) -> Value {
    json!({"id": new_id(), "kind": kind, "ref": of.into(), "flags": null})
}

/// The tab of a file, as `work_layout.file_ref` answered.
pub fn file_tab(file: &Value, preview: bool) -> Value {
    let mut tab = tab("file", file["ref"].clone());
    tab["flags"] = json!({"folder": file["folder_id"], "preview": preview, "view": "whole"});
    tab
}

/// Tabs of which the first is shown.
pub fn stack(tabs: &[Value]) -> Value {
    let active = tabs.first().map(|it| it["id"].clone());
    json!({"stack": {"id": new_id(), "tabs": tabs, "active": active}})
}

pub fn split(a: Value, b: Value) -> Value {
    json!({"split": {"id": new_id(), "direction": "row", "ratio": 0.5, "a": a, "b": b}})
}

pub fn session(id: &str) -> Value {
    json!({ "session": id })
}

/// All stacks, from the left and the top on.
pub fn stacks(layout: &Value) -> Vec<Value> {
    let split = &layout["split"];
    if split.is_null() {
        return vec![layout["stack"].clone()];
    }
    let mut all = stacks(&split["a"]);
    all.extend(stacks(&split["b"]));
    all
}

/// What there is a tab of, as `kind id`.
pub fn tabs(layout: &Value) -> Vec<String> {
    let text = |it: &Value| it.as_str().unwrap_or("-").to_owned();
    stacks(layout)
        .iter()
        .flat_map(|stack| stack["tabs"].as_array().expect("tabs").clone())
        .map(|tab| format!("{} {}", text(&tab["kind"]), text(&tab["ref"])))
        .collect()
}

/// A drawer that differs from the first one in every field but the last two.
pub fn drawer(more: Value) -> Value {
    let mut drawer = json!({
        "open": true, "part": "changes", "width": 512, "selection": null,
        "compare": "since_base", "folder": null,
    });
    for (name, value) in more.as_object().expect("an object") {
        drawer[name] = value.clone();
    }
    drawer
}

/// What the tests ask for all the time.
pub trait Arrange: App {
    fn ask_for(&mut self, method: &str, params: Value) -> Value;

    /// An answer that has to come.
    fn get_of(&mut self, method: &str, params: Value) -> Value {
        let mut answer = self.ask_for(method, params);
        assert!(answer["error"].is_null(), "{method}: {answer}");
        answer["result"].take()
    }

    fn layout(&mut self, place: &Value) -> Value {
        self.get_of("work_layout.get", json!({ "place": place }))
    }

    /// The kinds and ids of the tabs in a place.
    fn tabs_in(&mut self, place: &Value) -> Vec<String> {
        tabs(&self.layout(place)["layout"])
    }

    /// Arrange a place, as a window that knows how it is now.
    fn set(&mut self, place: &Value, layout: Value) -> Value {
        let base = self.layout(place)["version"].clone();
        let params = json!({"place": place, "layout": layout, "base_version": base});
        self.get_of("work_layout.set", params)
    }

    fn set_drawer(&mut self, place: &Value, drawer: Value) -> Value {
        let now = self.layout(place);
        let params = json!({
            "place": place, "layout": now["layout"], "drawer": drawer,
            "base_version": now["version"],
        });
        self.ask_for("work_layout.set", params)
    }

    /// The code for a layout that must not be kept, and nothing is changed.
    fn set_refused(&mut self, place: &Value, layout: Value) -> String {
        let before = self.layout(place);
        let params = json!({
            "place": place, "layout": layout, "base_version": before["version"],
        });
        let answer = self.ask_for("work_layout.set", params);
        let code = answer["error"]["code"].as_str();
        let code = code.unwrap_or_else(|| panic!("was kept: {answer}"));
        assert_eq!(self.layout(place), before);
        code.to_owned()
    }

    fn elsewhere(&mut self, project: &str) -> Vec<Value> {
        let list = self.get_of("work_layout.elsewhere", json!({"project_id": project}));
        list.as_array().expect("a list").clone()
    }

    /// Where a program has its tab.
    fn place_of(&mut self, kind: &str, id: &str) -> Value {
        let found = self.get_of("work_layout.find", json!({"kind": kind, "ref": id}));
        found["place"].clone()
    }

    /// A shell that does nothing, in the folder of a project or in none.
    fn shell(&mut self, project: Option<&str>) -> String {
        self.program(project, &["/bin/cat"])
    }

    fn program(&mut self, project: Option<&str>, argv: &[&str]) -> String {
        let params = json!({"argv": argv, "project_id": project, "cols": 80, "rows": 24});
        id(&self.value("terminal.spawn", params))
    }

    fn state_of(&mut self, terminal: &str) -> Value {
        self.value("terminal.get", json!({"id": terminal}))["state"].clone()
    }

    /// Wait until a terminal shows this.
    fn wait_until_shown(&mut self, terminal: &str, text: &str) {
        wait_for(text, || {
            let seen = self.get_of("test.terminal", json!({"id": terminal}));
            seen["text"].to_string().contains(text).then_some(())
        });
    }

    fn wait_until_ended(&mut self, terminal: &str) {
        wait_for("the program to end", || {
            (self.state_of(terminal) != "running").then_some(())
        });
    }

    fn new_session(&mut self, project: &str) -> String {
        let agent = self.query("SELECT id FROM agent").into_iter().flatten();
        let agent = match agent.into_iter().next() {
            Some(agent) => agent,
            None => self.agent("sage"),
        };
        let params = json!({"project_id": project, "agents": [agent]});
        id(&self.value("session.create", params))
    }

    fn file_ref(&mut self, session: &str, folder: &str, path: &str) -> Value {
        let params = json!({"session_id": session, "folder_id": folder, "path": path});
        self.get_of("work_layout.file_ref", params)
    }

    fn file_refused(&mut self, session: &str, folder: &str, path: &str) -> String {
        let params = json!({"session_id": session, "folder_id": folder, "path": path});
        self.code("work_layout.file_ref", params)
    }
}

impl Arrange for Follower {
    fn ask_for(&mut self, method: &str, params: Value) -> Value {
        self.ask(method, params)
    }
}

/// What a window is told of this kind until somebody makes the agent `last`.
/// Messages come on their own time, also after the answer to what caused them.
/// But they keep their order, so all that happened before that agent is in this.
pub fn told(window: &mut Follower, kind: &str, last: &str) -> Vec<Value> {
    let mut told = Vec::new();
    loop {
        let message = window.next();
        if message["entity_id"] == last {
            return told;
        }
        if message["kind"] == kind {
            told.push(message);
        }
    }
}

/// Wait until a run is in this state, and knows its conversation. It learns that
/// a moment later, and cannot go on without it once its program has ended.
pub fn until_it_can_resume(yard: &mut Yard, run: &str, state: &str) {
    wait_for("a run that can go on", || {
        let found = yard.get(run);
        (found["state"] == state && found["can_resume"] == true).then_some(())
    });
}

/// A project with a repository. One coding run at a time can work in a folder,
/// so each one here gets a build worktree.
pub struct Shop {
    pub project: String,
    /// Its worktree.
    pub folder: PathBuf,
    pub repository: String,
    commit: String,
}

impl Shop {
    pub fn new(yard: &mut Yard) -> Self {
        let (main, repository) = yard.scene.repository("shop");
        let made = yard.scene.project(&repository, "one", json!({}));
        Self {
            project: id(&made),
            folder: projws::path(&made),
            repository,
            commit: projws::git(&main, &["rev-parse", "HEAD"]).trim().to_owned(),
        }
    }

    /// Returns the id of the build worktree, and where it is.
    pub fn build(&self, yard: &mut Yard, name: &str) -> (String, PathBuf) {
        let folder = yard.scene.real.join(name);
        fs::create_dir(&folder).expect("creates");
        let row = json!({
            "kind": "build_worktree", "project": self.project, "path": folder,
            "branch": format!("goober/{name}"), "base": self.commit,
        });
        let id = yard.scene.add_row(row);
        (id.as_str().expect("an id").to_owned(), folder)
    }

    pub fn start(&self, yard: &mut Yard, name: &str) -> (String, Tool) {
        let (_, folder) = self.build(yard, name);
        yard.start(json!({"project_id": self.project, "folder": folder}))
    }
}

/// The one workspace that a project made by these tests has.
pub fn folder_of(app: &mut Follower, project: &str) -> String {
    let project = app.value("project.get", json!({"id": project}));
    id(&project["workspace"])
}

/// The same project in the same engine, for a second window.
pub fn another_window(engine: &Engine) -> Follower {
    Follower::enter(engine)
}

/// The database, for what no method does. The engine must have nothing to do.
pub fn database(data: &Path) -> rusqlite::Connection {
    let path: PathBuf = data.join("goober.db");
    let db = rusqlite::Connection::open(path).expect("opens");
    let waits = db.busy_timeout(std::time::Duration::from_secs(60));
    waits.expect("a timeout");
    db
}

/// Put something into a stored layout that the engine did not write.
pub fn store_layout(yard: &Yard, session: &str, layout: &str) {
    let db = database(&yard.scene.engine.data_dir());
    // It would not let some of it in.
    db.execute_batch("DROP TRIGGER IF EXISTS work_layout_stays_without_text")
        .expect("drops");
    let changed = db.execute(
        "UPDATE work_layout SET layout = ?2 WHERE place_id = ?1",
        [session, layout],
    );
    assert_eq!(changed.expect("updates"), 1);
}

/// All that is stored of the arrangement, as one text.
pub fn all_stored(app: &mut Follower) -> String {
    let rows = app.query(
        "SELECT place_kind || ' ' || place_id || ' ' || coalesce(layout, '') || ' '
           || coalesce(drawer, '') FROM work_layout
         UNION ALL SELECT kind || ref || place_kind || place_id FROM work_layout_ref",
    );
    rows.into_iter().flatten().collect::<Vec<_>>().join("\n")
}

/// The code of this crate below `src`, by its path from there.
pub fn sources(crate_dir: &Path) -> Vec<(String, String)> {
    fn walk(top: &Path, dir: &Path, found: &mut Vec<(String, String)>) {
        let entries = fs::read_dir(dir).expect("lists");
        for entry in entries.map(|it| it.expect("an entry").path()) {
            if entry.is_dir() {
                walk(top, &entry, found);
            } else if entry.extension().is_some_and(|it| it == "rs") {
                let name = entry.strip_prefix(top).expect("is below").display();
                found.push((name.to_string(), fs::read_to_string(&entry).expect("reads")));
            }
        }
    }
    let top = crate_dir.join("src");
    let mut found = Vec::new();
    walk(&top, &top, &mut found);
    found.sort();
    assert!(!found.is_empty());
    found
}
