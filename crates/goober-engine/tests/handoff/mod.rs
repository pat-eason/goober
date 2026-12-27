//! A project with a session, and a stand-in for the coding tool that builds it.
//!
//! What is asked of one coding tool is asked of the other, so most tests run once
//! for each. No test starts a real one: see `agents/mod.rs` and `codex/mod.rs`.
#![allow(dead_code)] // Not every test binary uses all of it.

use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

use serde_json::{Value, json};

use crate::agents::{Tool, Yard};
use crate::codex;
use crate::common::wait_for;
use crate::delivery::Follower;
use crate::projws::{self, Scene, git};
use crate::workspace::{App, id};

pub const TOOLS: [&str; 2] = ["claude", "codex"];

pub const FIRST_LINE: &str = codex::FIRST_LINE;

/// One session of one project, and its coding tool.
pub struct Desk {
    pub yard: Yard,
    pub tool: &'static str,
    pub project: String,
    /// Where the project is, as the drive spells it.
    pub folder: PathBuf,
    pub session: String,
}

impl Desk {
    /// A project in a folder without git.
    pub fn new(tool: &'static str) -> Self {
        let yard = match tool {
            "claude" => Yard::new(),
            _ => codex::yard(),
        };
        let (project, folder) = (yard.project.clone(), yard.folder.clone());
        Self::at(yard, tool, project, folder)
    }

    /// The same, and the engine writes everything into its log that it ever would.
    pub fn tracing(tool: &'static str) -> Self {
        let mut yard = Yard::with(|command| {
            command.env("GOOBER_LOG", "trace");
        });
        let program = yard.home().join("bin").join(tool);
        match tool {
            "claude" => yard.install(&program),
            _ => codex::install(&program),
        }
        let (project, folder) = (yard.project.clone(), yard.folder.clone());
        let mut desk = Self::at(yard, tool, project.clone(), folder);
        desk.use_tool(&project);
        desk
    }

    /// A project in a worktree of a repository. The repository comes too.
    pub fn in_repository(tool: &'static str) -> (Self, PathBuf) {
        let mut desk = Self::new(tool);
        let (main, repository) = desk.scene().repository("shop");
        let made = desk.scene().project(&repository, "one", json!({}));
        let (project, folder) = (id(&made), projws::path(&made));
        desk.use_tool(&project);
        (Self::at(desk.yard, tool, project, folder), main)
    }

    /// A project in a checkout of the owner's own.
    pub fn in_checkout(tool: &'static str) -> Self {
        let desk = Self::new(tool);
        let folder = projws::repository(&desk.folder);
        git(&folder, &["switch", "-q", "-c", "work"]);
        desk
    }

    fn at(mut yard: Yard, tool: &'static str, project: String, folder: PathBuf) -> Self {
        let session = session(&mut yard.scene.app, &project);
        Self {
            yard,
            tool,
            project,
            folder,
            session,
        }
    }

    pub fn use_tool(&mut self, project: &str) {
        let tool = json!({"id": project, "coding_tool": self.tool});
        self.app().value("project.update", tool);
    }

    pub fn scene(&mut self) -> &mut Scene {
        &mut self.yard.scene
    }

    pub fn app(&mut self) -> &mut Follower {
        &mut self.yard.scene.app
    }

    /// Kill the engine, or end it in the ordinary way, and start the next one, which
    /// tells the handoff of the runs that this one leaves.
    pub fn next_engine(self, killed: bool) -> Self {
        self.with_own_recovery();
        Self {
            yard: self.yard.next_engine(killed),
            ..self
        }
    }

    /// Kill it, and do this to its data before the next one starts.
    pub fn killed(self, meanwhile: impl FnOnce(&Path)) -> Self {
        self.with_own_recovery();
        let scene = self.yard.scene.after_a_crash(meanwhile);
        let mut yard = Yard { scene, ..self.yard };
        yard.waits(json!({}));
        Self { yard, ..self }
    }

    fn with_own_recovery(&self) {
        let own = self.yard.home().join(projws::errand::OWN_RECOVERY);
        fs::write(own, "").expect("writes");
    }

    pub fn data(&self) -> PathBuf {
        self.yard.scene.engine.data_dir()
    }

    // The plan ----------------------------------------------------------------

    pub fn add_task(&mut self, title: &str) -> Value {
        self.add_task_with(title, json!({}))
    }

    pub fn add_task_with(&mut self, title: &str, more: Value) -> Value {
        let params = json!({
            "project_id": self.project, "session_id": self.session, "title": title,
        });
        self.app().value("tasks.add", with(params, more))
    }

    pub fn edit_task(&mut self, task: &Value, title: &str) -> Value {
        let params = json!({
            "task_id": task["id"], "revision": task["revision"], "title": title,
            "details": "", "done_when": "",
        });
        self.app().value("tasks.edit", params)
    }

    pub fn task(&mut self, task: &Value) -> Value {
        self.app().value("tasks.get", json!({"id": task["id"]}))
    }

    /// The user confirms all open tasks. Gives the id of that.
    pub fn confirm_tasks(&mut self) -> String {
        let session = self.session.clone();
        self.confirm_tasks_of(&session, &[])
    }

    /// The same without these.
    pub fn confirm_tasks_of(&mut self, session: &str, leave_out: &[&Value]) -> String {
        let params = json!({
            "project_id": self.project, "session_id": session, "tool": self.tool,
        });
        let mut review = self.app().value("tasks.review", params);
        for task in leave_out {
            let params = json!({
                "review_id": review["review_id"], "task_id": task["id"], "leave_out": true,
            });
            review = self.app().value("tasks.leave_out", params);
        }
        let tasks = review["tasks"].as_array().expect("a list").iter();
        let seen: Vec<_> = tasks.map(|it| it["task"]["id"].clone()).collect();
        let params = json!({"review_id": review["review_id"], "items_seen": seen});
        let confirmed = self.app().value("tasks.confirm", params);
        text(&confirmed["confirmation_id"])
    }

    /// The user asks something with these answers. It is open.
    pub fn ask(&mut self, question: &str, answers: &[&str]) -> Value {
        let params = json!({
            "project_id": self.project, "session_id": self.session,
            "question": question, "answers": answers,
        });
        self.app().value("decisions.add", params)
    }

    /// And chooses the answer at this place.
    pub fn choose(&mut self, decision: &Value, position: u32) -> Value {
        let params = json!({
            "decision_id": decision["id"], "revision": decision["revision"],
            "position": position,
        });
        self.app().value("decisions.answer", params)
    }

    /// A thread of the session, from something that was said in it. There is no key,
    /// so nobody answers.
    pub fn thread(&mut self) -> String {
        let off = json!({"burst_ask": "off", "daily_stop": "off"});
        self.app().call("limits.set", off);
        let said = json!({"session_id": self.session, "text": "What about the export?"});
        let said = id(&self.app().value("session.send_message", said));
        let params = json!({"session_id": self.session, "at_message_id": said});
        wait_for("the message has had its turn", || {
            let answer = self.app().ask("thread.fork", params.clone());
            match answer["error"]["code"].as_str() {
                None => Some(id(&answer["result"]["value"])),
                Some(code) => {
                    assert_eq!(code, "branch_point_not_ready");
                    None
                }
            }
        })
    }

    // The handoff -------------------------------------------------------------

    /// What `handoff.preview` takes for a build with only a brief.
    pub fn params(&self, brief: &str) -> Value {
        json!({
            "session_id": self.session,
            "brief_source": {"kind": "text", "text": brief},
            "tasks": {"kind": "none"},
        })
    }

    /// The answer, whatever it is.
    pub fn ask_preview(&mut self, params: Value) -> Value {
        self.app().value("handoff.preview", params)
    }

    pub fn preview_with(&mut self, params: Value) -> Value {
        let shown = self.ask_preview(params);
        assert_eq!(shown["outcome"], "preview", "{shown}");
        shown
    }

    pub fn preview(&mut self, brief: &str) -> Value {
        self.preview_with(self.params(brief))
    }

    /// With the tasks of a confirmation.
    pub fn preview_tasks(&mut self, brief: &str, confirmation: &str) -> Value {
        let tasks = confirmed(confirmation);
        self.preview_with(with(self.params(brief), json!({ "tasks": tasks })))
    }

    pub fn preview_refused(&mut self, params: Value) -> String {
        self.app().code("handoff.preview", params)
    }

    /// The answer, whatever it is.
    pub fn confirm(&mut self, preview: &Value) -> Value {
        self.app().value("handoff.confirm", start(preview))
    }

    pub fn confirm_refused(&mut self, preview: &Value) -> String {
        self.app().code("handoff.confirm", start(preview))
    }

    /// Start it. Gives the answer and the tool, once that has said that it runs.
    pub fn begin(&mut self, preview: &Value) -> (Value, Tool) {
        let begun = self.confirm(preview);
        assert_eq!(begun["outcome"], "started", "{begun}");
        let tool = Tool::of(&self.yard, &begun["run"]);
        (begun, tool)
    }

    /// Nothing is started, and this is what the answer says is different.
    pub fn is_changed(&mut self, preview: &Value, code: &str, what: &[&str]) {
        let answer = self.confirm(preview);
        let expected = json!({"outcome": "changed", "code": code, "what": what});
        assert_eq!(answer, expected);
        assert_eq!(
            self.confirm_refused(preview),
            "preview_over",
            "and once only"
        );
    }

    /// What a run was started with, as far as the tasks go.
    pub fn of_run(&mut self, run: &str) -> Value {
        let of_run = self.app().value("tasks.of_run", json!({"id": run}));
        of_run["kickoff"].clone()
    }

    /// Both stand-ins end when they are told to.
    pub fn quit(&mut self, run: &str, tool: &mut Tool) {
        tool.tell(json!({"exit": 0}));
        self.yard.until(run, "ended");
    }

    /// How many there are of something, such as `coding_run WHERE state = 'lost'`.
    pub fn count(&mut self, from: &str) -> usize {
        let rows = self.app().query(&format!("SELECT count(*) FROM {from}"));
        rows[0][0].parse().expect("a number")
    }

    /// In how many terminals a stand-in was ever started.
    pub fn started(&self) -> usize {
        codex::started(&self.yard)
    }

    /// There is no run and nothing that says that somebody was asked or told.
    pub fn nothing_was_started(&mut self) {
        for table in ["coding_run", "terminal", "task_kickoff"] {
            assert_eq!(self.count(table), 0, "{table}");
        }
        for table in ["task_asked", "decision_asked"] {
            assert_eq!(self.count(table), 0, "{table}");
        }
        let briefs = "content WHERE kind = 'brief' AND body IS NOT NULL";
        assert_eq!(self.count(briefs), 0);
        assert_eq!(self.started(), 0);
    }
}

/// Ask or change the engine's database from outside, with the system's own program.
pub fn sql(data: &Path, sql: &str) -> String {
    let done = Command::new("/usr/bin/sqlite3")
        .args(["-cmd", ".timeout 10000"])
        .arg(data.join("goober.db"))
        .arg(sql)
        .output()
        .expect("runs");
    let failed = String::from_utf8_lossy(&done.stderr).into_owned();
    assert!(done.status.success() && failed.is_empty(), "{failed}");
    String::from_utf8_lossy(&done.stdout).trim().to_owned()
}

/// Whether somebody is in the middle of writing to it at this moment.
pub fn is_being_written(data: &Path) -> bool {
    let done = Command::new("/usr/bin/sqlite3")
        .args(["-cmd", ".timeout 0"])
        .arg(data.join("goober.db"))
        .arg("BEGIN IMMEDIATE; ROLLBACK;")
        .output()
        .expect("runs");
    let failed = String::from_utf8_lossy(&done.stderr);
    assert!(
        failed.is_empty() || failed.contains("locked"),
        "another fault: {failed}"
    );
    !failed.is_empty()
}

/// Another session of a project, with the one agent that there is.
pub fn session(app: &mut Follower, project: &str) -> String {
    let agent = app.query("SELECT id FROM agent LIMIT 1");
    let agent = agent.into_iter().flatten().next();
    let agent = agent.unwrap_or_else(|| app.agent("ana"));
    let params = json!({"project_id": project, "agents": [agent]});
    id(&app.value("session.create", params))
}

pub fn confirmed(confirmation: &str) -> Value {
    json!({"kind": "confirmed", "confirmation_id": confirmation})
}

pub fn without(tasks: &[&Value]) -> Value {
    let ids: Vec<_> = tasks.iter().map(|it| it["id"].clone()).collect();
    json!({"kind": "without_open", "task_ids": ids})
}

/// What `handoff.confirm` takes.
pub fn start(preview: &Value) -> Value {
    json!({"preview_id": preview["preview_id"], "cols": 80, "rows": 24})
}

/// The same with these fields, whether they were there or not.
pub fn with(mut params: Value, more: Value) -> Value {
    for (name, value) in more.as_object().expect("an object") {
        params[name] = value.clone();
    }
    params
}

pub fn text(value: &Value) -> String {
    value.as_str().expect("a text").to_owned()
}

/// The last argument, which is where a text goes.
pub fn sent(tool: &Tool) -> String {
    tool.argv().pop().expect("arguments")
}

/// A list of tasks or decisions as their ids.
pub fn ids(list: &Value) -> Vec<String> {
    let list = list.as_array().expect("a list").iter();
    let it = |value: &Value| value.get("task_id").unwrap_or(&value["id"]).clone();
    list.map(|value| text(&it(value))).collect()
}
