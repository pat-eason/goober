//! What the tests of the tasks share.
#![allow(dead_code)] // Not every test binary uses all of it.

use std::process::Command;

use goober_engine::{AppOrigin, Context, Registry};
use goober_protocol::message::ErrorBody;
use goober_store::{Actor, ContentKind, Id, NewEvent, RowChange, StoreError, Value as Stored};
use serde::Deserialize;
use serde_json::{Value, json};
use tempfile::TempDir;

use crate::chat::{self, Room, Talk};
use crate::common::{Engine, play_the_engine, temp_dir};
use crate::delivery::Follower;
use crate::workspace::id;

pub mod kickoff;

/// Not a test. [`start`] runs this binary again with only this in it.
#[test]
#[ignore = "started by other tests"]
fn engine_process() {
    play_the_engine(|context, registry| {
        chat::add_methods(context, registry);
        add_methods(context, registry);
        kickoff::add_methods(context, registry);
    });
}

/// An engine with the methods of the chat's tests, and a few more.
pub fn start() -> Engine {
    start_in(temp_dir())
}

pub fn start_in(dir: TempDir) -> Engine {
    let mut command = Command::new(std::env::current_exe().expect("this binary"));
    command.env("GOOBER_LOG", "debug");
    Engine::played_by("tasks::engine_process", dir, command)
}

/// End the engine like a crash does, and start another on the same data.
pub fn crash_and_restart(engine: Engine) -> Engine {
    engine.signal(nix::sys::signal::Signal::SIGKILL);
    let (_, dir) = engine.wait();
    start_in(dir)
}

#[derive(Deserialize)]
struct Asked {
    session: String,
    brief: String,
    /// Ids of tasks.
    tasks: Vec<String>,
}

/// A coding run that was asked for some tasks, as a handoff will start one.
fn add_methods(context: &Context, registry: &mut Registry) {
    let database = context.database.clone();
    registry.method("test.hand_off", move |_: AppOrigin, it: Asked| {
        let database = database.clone();
        async move {
            let done = database.run(move |store| store.write(move |tx| hand_off(tx, &it)));
            let done = done.await.map(|done| done.value);
            done.map_err(|err: StoreError| ErrorBody::new(err.code(), err.to_string()))
        }
    });
}

fn hand_off(tx: &mut goober_store::WriteTx<'_>, it: &Asked) -> Result<String, StoreError> {
    let session = Id::parse(&it.session)?;
    let project = tx.query(
        "SELECT project_id FROM session WHERE id = ?1",
        [&it.session],
        |row| row.get::<_, String>(0),
    )?;
    let project = Id::parse(&project[0])?;
    let run = Id::new();
    let cwd = tx.text(ContentKind::PATH, "/somewhere");
    let brief = tx.text(ContentKind::BRIEF, it.brief.as_str());
    let mut event =
        NewEvent::new(Actor::System, "test.added", "coding_run", &run).row(RowChange::insert(
            "coding_run",
            [("id", (&run).into())],
            [
                ("project_id", (&project).into()),
                ("session_id", (&session).into()),
                ("tool", "a-tool".into()),
                ("cwd_content_id", (&cwd).into()),
                ("brief_content_id", (&brief).into()),
                ("state", "working".into()),
                ("created_seq", Stored::SEQ),
                ("updated_seq", Stored::SEQ),
            ],
        ));
    for task in &it.tasks {
        let revision = tx.query(
            "SELECT current_revision FROM task WHERE id = ?1",
            [task],
            |row| row.get::<_, i64>(0),
        )?;
        let task = Id::parse(task)?;
        event = event
            .row(RowChange::insert(
                "task_asked",
                [
                    ("coding_run_id", (&run).into()),
                    ("task_id", (&task).into()),
                ],
                [
                    ("revision", revision[0].into()),
                    ("created_seq", Stored::SEQ),
                ],
            ))
            .row(RowChange::update(
                "task",
                [("id", (&task).into())],
                [("state", "asked".into())],
            ));
    }
    tx.append(event)?;
    Ok(run.to_string())
}

/// A reply that ends with a list of these lines.
pub fn with_list(lines: &[&str]) -> String {
    let lines: Vec<_> = lines.iter().map(|line| format!("- {line}")).collect();
    format!("Agreed.\n\nTASKS:\n{}", lines.join("\n"))
}

/// A line of such a list.
pub fn line(title: &str) -> String {
    format!("{title} | Some details | done when: it is there")
}

/// From the list to a build.
pub trait Build: Plan {
    /// The plan of the first session of a project.
    fn review(&mut self, project: &str) -> Value {
        let session = self.first_session(project).expect("a session");
        self.review_of(project, &session)
    }

    fn review_of(&mut self, project: &str, session: &str) -> Value {
        let params = json!({
            "project_id": project, "session_id": session, "tool": kickoff::TOOL,
        });
        self.value("tasks.review", params)
    }

    fn leave_out(&mut self, review: &Value, task: &str, leave_out: bool) -> Value {
        let params = json!({
            "review_id": review["review_id"], "task_id": task, "leave_out": leave_out,
        });
        self.value("tasks.leave_out", params)
    }

    /// Say yes as somebody who has read all of it.
    fn confirm(&mut self, review: &Value) -> Result<Value, String> {
        let params = json!({"review_id": review["review_id"], "items_seen": in_review(review)});
        let confirmed = self.try_run("tasks.confirm", params)?;
        Ok(confirmed["value"].clone())
    }

    /// Confirm the tasks as they are, and return the id for the start.
    fn confirmed(&mut self, project: &str) -> String {
        let session = self.first_session(project).expect("a session");
        self.confirmed_of(project, &session)
    }

    fn confirmed_of(&mut self, project: &str, session: &str) -> String {
        let review = self.review_of(project, session);
        let confirmed = self.confirm(&review).expect("confirms");
        assert_eq!(confirmed["outcome"], "confirmed", "{confirmed}");
        let id = confirmed["confirmation_id"].as_str().expect("an id");
        id.to_owned()
    }

    /// Start the stand-in for a coding tool, with the background `Do it.`
    fn begin(&mut self, project: &str, confirmation: Option<&str>) -> Result<Value, String> {
        self.begin_with(project, confirmation, Some("Do it."), "")
    }

    fn begin_with(
        &mut self,
        project: &str,
        confirmation: Option<&str>,
        brief: Option<&str>,
        fails: &str,
    ) -> Result<Value, String> {
        let params = json!({
            "project": project, "session": self.first_session(project),
            "confirmation": confirmation, "brief": brief, "fails": fails,
        });
        self.try_run("test.start", params)
    }

    /// Start with the plan of this session.
    fn begin_of(
        &mut self,
        project: &str,
        session: &str,
        confirmation: Option<&str>,
    ) -> Result<Value, String> {
        let params = json!({
            "project": project, "session": session, "confirmation": confirmation,
            "brief": "Do it.",
        });
        self.try_run("test.start", params)
    }

    /// What a run was started with. Its text begins with the fixed line, which these
    /// tests do not send, so they get what comes after it.
    fn of_run(&mut self, run: &Value) -> Value {
        const FIRST: &str = "The user sent the text below from Goober.\n\n";
        let mut kickoff = self.value("tasks.of_run", json!({"id": run}))["kickoff"].clone();
        if let Some(text) = kickoff["text"].as_str() {
            kickoff["text"] = text.strip_prefix(FIRST).expect("the line").into();
        }
        kickoff
    }
}

impl Build for Follower {}

/// The ids of the tasks that a review has.
pub fn in_review(review: &Value) -> Vec<String> {
    let tasks = review["tasks"].as_array().expect("a list").iter();
    tasks.map(|it| id(&it["task"])).collect()
}

/// What the tests of the tasks do all the time.
pub trait Plan: Talk {
    /// Of all plans.
    fn list(&mut self, project: &str) -> Value {
        self.list_in(project, &json!("all"))
    }

    fn list_in(&mut self, project: &str, scope: &Value) -> Value {
        let params = json!({"project_id": project, "scope": scope});
        self.value("tasks.list", params)
    }

    /// The oldest session of a project.
    fn first_session(&mut self, project: &str) -> Option<String> {
        let sql = format!(
            "SELECT id FROM session WHERE project_id = '{project}' AND kind = 'chat'
             ORDER BY created_seq LIMIT 1"
        );
        self.query(&sql).pop().map(|row| row[0].clone())
    }

    /// The list as `#number title (state)`.
    fn listed(&mut self, project: &str) -> Vec<String> {
        shown(&self.list(project)["tasks"])
    }

    fn waiting(&mut self, project: &str) -> Vec<String> {
        shown(&self.list(project)["suggestions"])
    }

    fn dropped(&mut self, project: &str) -> Vec<String> {
        let params = json!({"project_id": project, "scope": "all", "state": "dropped"});
        shown(&self.call_it("tasks.past", params)["items"])
    }

    fn call_it(&mut self, method: &str, params: Value) -> Value;

    fn task(&mut self, id: &str) -> Value {
        self.value("tasks.get", json!({"id": id}))
    }

    /// Into the plan of the first session of the project, if it has one.
    fn add(&mut self, project: &str, title: &str) -> Value {
        let session = self.first_session(project);
        self.add_to(project, session.as_deref(), title)
    }

    fn add_to(&mut self, project: &str, session: Option<&str>, title: &str) -> Value {
        let params = json!({"project_id": project, "session_id": session, "title": title});
        self.value("tasks.add", params)
    }

    /// Move a task from the plan that it is in.
    fn move_to(&mut self, task: &str, to: Option<&str>) -> Result<Value, String> {
        let now = self.task(task);
        let params = json!({
            "task_id": task, "revision": now["revision"],
            "from_session": now["plan_session_id"], "to_session": to,
        });
        let moved = self.try_run("tasks.move", params)?;
        Ok(moved["value"].clone())
    }

    /// Accept it the way a user does who has just seen it.
    fn accept(&mut self, task: &Value) -> Result<Value, String> {
        let mut params = json!({"task_id": task["id"], "revision": task["revision"]});
        if let Some(target) = task["suggestion"]["target"]["task_id"].as_str() {
            params["replaces_revision"] = self.task(target)["revision"].clone();
        }
        let accepted = self.try_run("tasks.accept", params)?;
        Ok(accepted["value"].clone())
    }

    /// Let an agent say this, and return its message.
    fn says(&mut self, session: &str, thread: Option<&str>, reply: &str) -> String {
        let said = self.talk(session, thread, "Go on.", &[reply]);
        said[1].clone()
    }
}

impl Plan for Follower {
    fn call_it(&mut self, method: &str, params: Value) -> Value {
        self.call(method, params)
    }
}

pub fn shown(tasks: &Value) -> Vec<String> {
    let tasks = tasks.as_array().expect("a list").iter();
    tasks.map(show).collect()
}

pub fn show(task: &Value) -> String {
    let title = task["title"]["text"].as_str().unwrap_or("purged");
    let state = task["state"].as_str().expect("a state");
    format!("#{} {title} ({state})", task["number"])
}

/// A room in which nothing was said yet, with limits off.
pub fn room(app: &mut Follower, agents: &[&str]) -> Room {
    let room = app.room(agents);
    app.no_limits();
    app.run("events.subscribe", json!({"since_seq": 0}));
    room
}

/// The first suggestion that waits.
pub fn first(app: &mut Follower, project: &str) -> Value {
    app.list(project)["suggestions"][0].clone()
}

/// The ids in a list.
pub fn ids(list: &Value) -> Vec<String> {
    list.as_array().expect("a list").iter().map(id).collect()
}
