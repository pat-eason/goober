//! What the tests of the decisions share: agents that ask, a build that is told
//! what was decided, and those who act for the user or are connected.
#![allow(dead_code)] // Not every test binary uses all of it.

use std::collections::BTreeSet;
use std::process::Command;
use std::sync::Arc;

use goober_engine::agents::{Entered, Errand};
use goober_engine::decisions::{
    Caller, Decisions, NewDecision, for_envelope, given, not_started, record, since_preview,
};
use goober_engine::tasks::{Asks, Handoff, KickoffBrief, TaskError};
use goober_engine::workspace::WorkspaceError;
use goober_engine::{AppOrigin, Context, Registry};
use goober_protocol::decisions::HandoffDecisions;
use goober_protocol::message::{Empty, ErrorBody};
use goober_store::{
    Actor, ContentId, ContentKind, Id, NewEvent, RowChange, Store, StoreError, Value as V, WriteTx,
};
use serde::Deserialize;
use serde_json::{Value, json};
use tempfile::TempDir;

use crate::chat::{self, Room, Talk};
use crate::common::{Engine, play_the_engine, temp_dir};
use crate::delivery::Follower;
use crate::tasks::{Plan, kickoff};
use crate::workspace::{App, folders, id};

/// Not a test. [`start`] runs this binary again with only this in it.
#[test]
#[ignore = "started by other tests"]
fn engine_process() {
    play_the_engine(|context, registry| {
        chat::add_methods(context, registry);
        kickoff::add_methods(context, registry);
        add_methods(context, registry);
    });
}

pub fn start() -> Engine {
    start_in(temp_dir())
}

pub fn start_in(dir: TempDir) -> Engine {
    start_with_log(dir, "debug")
}

/// One that writes down as much as `log` says.
pub fn start_with_log(dir: TempDir, log: &str) -> Engine {
    let mut command = Command::new(std::env::current_exe().expect("this binary"));
    command.env("GOOBER_LOG", log);
    Engine::played_by("decisions::engine_process", dir, command)
}

/// End the engine like a crash does, and start another on the same data.
pub fn crash_and_restart(engine: Engine) -> Engine {
    engine.signal(nix::sys::signal::Signal::SIGKILL);
    let (_, dir) = engine.wait();
    start_in(dir)
}

#[derive(Clone, Deserialize)]
struct Build {
    session: String,
    brief: String,
}

/// A preview of a handoff that the user has looked at.
#[derive(Clone, Deserialize)]
struct Previewed {
    session: String,
    held: HandoffDecisions,
}

/// A caller as a test names it: the id of a pairing, or the assistant without
/// one.
#[derive(Deserialize)]
struct By {
    pairing: Option<String>,
    #[serde(default)]
    from_own_terminal: bool,
}

impl By {
    fn caller(&self) -> Caller {
        match &self.pairing {
            None => Caller::Assistant,
            Some(pairing) => Caller::Outside {
                pairing: Id::parse(pairing).expect("an id"),
                from_own_terminal: self.from_own_terminal,
            },
        }
    }
}

#[derive(Deserialize)]
struct Raise {
    by: By,
    project: String,
    session: Option<String>,
    question: String,
    answers: Vec<String>,
    opinion: Option<(usize, String)>,
}

#[derive(Deserialize)]
struct Ask {
    by: By,
    decision: String,
}

#[derive(Deserialize)]
struct Reads {
    by: By,
    project: String,
}

#[derive(Deserialize)]
struct Pair {
    tier: String,
    /// None for all of them.
    projects: Option<Vec<String>>,
}

#[derive(Deserialize)]
struct Time {
    time: Option<i64>,
}

/// What a handoff does for the builds that it has entered and that never started.
struct TakesBack;

impl Errand for TakesBack {
    fn enter(
        &self,
        _: &mut WriteTx<'_>,
        _: &Entered<'_>,
    ) -> Result<Option<String>, WorkspaceError> {
        Ok(None)
    }

    fn started(&self, _: &mut WriteTx<'_>, _: &Id) -> Result<(), WorkspaceError> {
        Ok(())
    }

    fn not_started(&self, tx: &mut WriteTx<'_>, run: &Id) -> Result<(), WorkspaceError> {
        Ok(not_started(tx, run, None)?)
    }
}

fn add_methods(context: &Context, registry: &mut Registry) {
    context.agents.set_recovery(Arc::new(TakesBack));
    // A build from the plan of a session, with what the engine says that it is
    // told, as a handoff will start one.
    let (database, tasks) = (context.database.clone(), context.tasks.clone());
    registry.method("test.build", move |origin: AppOrigin, it: Build| {
        let (database, kickoffs) = (database.clone(), tasks.kickoffs(&origin));
        async move {
            let job = move |store: &Store| {
                store.write(move |tx| {
                    let run = Id::new();
                    let session = Id::parse(&it.session)?;
                    let project = tx.query(
                        "SELECT project_id FROM session WHERE id = ?1",
                        [&it.session],
                        |row| row.get::<_, String>(0),
                    )?;
                    let project = Id::parse(&project[0])?;
                    let given = given(tx, &session)?;
                    let text = kickoffs.text(
                        tx,
                        &Handoff {
                            project: &project,
                            session: &session,
                            tool: kickoff::TOOL,
                            asks: &Asks::Nothing,
                            brief: Some(KickoffBrief::Text(&it.brief)),
                            decisions: &for_envelope(&given),
                        },
                    )?;
                    let cwd = tx.text(ContentKind::PATH, "/somewhere");
                    let brief = tx.text(ContentKind::BRIEF, it.brief.as_str());
                    let row = RowChange::insert(
                        "coding_run",
                        [("id", (&run).into())],
                        [
                            ("project_id", (&project).into()),
                            ("session_id", (&session).into()),
                            ("tool", "a-tool".into()),
                            ("cwd_content_id", (&cwd).into()),
                            ("brief_content_id", (&brief).into()),
                            ("state", "working".into()),
                            ("created_seq", V::SEQ),
                            ("updated_seq", V::SEQ),
                        ],
                    );
                    let mut event = NewEvent::new(Actor::User, "test.built", "coding_run", &run);
                    event = event.row(row);
                    for row in record(&run, None, &given)? {
                        event = event.row(row);
                    }
                    tx.append(event)?;
                    Ok::<_, TaskError>(json!({"run": run.as_str(), "text": text}))
                })
            };
            let done = database.run(job).await.map_err(ErrorBody::from)?;
            Ok::<Value, ErrorBody>(done.value)
        }
    });
    // What a confirmed handoff asks first about the decisions in its preview.
    let database = context.database.clone();
    registry.method("test.since_preview", move |_: AppOrigin, it: Previewed| {
        let database = database.clone();
        async move {
            let job = move |store: &Store| {
                store.write(move |tx| since_preview(tx, &Id::parse(&it.session)?, &it.held))
            };
            let new = database.run(job).await.map_err(ErrorBody::from)?;
            Ok::<HandoffDecisions, ErrorBody>(new.value)
        }
    });
    let decisions = context.decisions.clone();
    registry.method("test.raise", move |_: AppOrigin, it: Raise| {
        let decisions = decisions.clone();
        async move {
            let new = NewDecision {
                project: it.project,
                session: it.session,
                question: it.question,
                answers: it.answers,
                opinion: it.opinion,
            };
            let raised = decisions.raise(it.by.caller(), new).await;
            let raised = raised.map_err(ErrorBody::from)?;
            Ok::<_, ErrorBody>(json!({
                "outcome": raised.outcome, "decision": raised.decision, "says": raised.says,
            }))
        }
    });
    let decisions = context.decisions.clone();
    registry.method("test.can_ask", move |_: AppOrigin, it: Ask| {
        let decisions = decisions.clone();
        async move {
            let can = decisions.can_ask_for_answer(it.by.caller(), it.decision);
            can.await.map_err(ErrorBody::from)?;
            Ok::<_, ErrorBody>(Empty {})
        }
    });
    let decisions = context.decisions.clone();
    registry.method("test.reads", move |_: AppOrigin, it: Reads| {
        let decisions = decisions.clone();
        async move { reads(&decisions, it).await.map_err(ErrorBody::from) }
    });
    chat::on_store(context, registry, "test.pair", pair);
    chat::on_store(context, registry, "test.lose", lose);
    let inbox = context.inbox.clone();
    registry.method("test.inbox_time", move |_: AppOrigin, it: Time| {
        inbox.set_time(it.time);
        async { Ok::<_, ErrorBody>(Empty {}) }
    });
}

async fn reads(decisions: &Decisions, it: Reads) -> Result<Value, TaskError> {
    Ok(match it.by.caller() {
        Caller::Assistant => {
            let read = decisions.for_assistant(it.project).await?;
            json!({"text": read.text(), "all": format!("{read:?}")})
        }
        Caller::Outside { pairing, .. } => {
            let read = decisions.for_outside(pairing, it.project).await?;
            json!({"text": read.text(), "all": format!("{read:?}")})
        }
    })
}

#[derive(Deserialize)]
struct Lose {
    decision: String,
    /// `question`, `why`, or the place of an answer.
    text: String,
}

/// Delete one text of a decision and leave the decision as it is. No command of
/// today does that.
fn lose(store: &Store, it: Lose) -> Result<Value, StoreError> {
    let lost = store.write(move |tx| {
        let text = tx.query(
            "SELECT CASE ?2 WHEN 'question' THEN v.question_content_id
               WHEN 'why' THEN v.why_content_id
               ELSE (SELECT text_content_id FROM decision_option AS o
                 WHERE o.decision_id = v.decision_id AND o.revision = v.revision
                   AND o.position = CAST(?2 AS INTEGER)) END
             FROM decision_version AS v WHERE v.decision_id = ?1 AND v.revision = 1",
            [&it.decision, &it.text],
            |row| row.get::<_, String>(0),
        )?;
        tx.purge(Actor::User, [&ContentId::parse(&text[0])?])
    })?;
    Ok(json!(lost.value))
}

/// A tool that the user has connected.
fn pair(store: &Store, it: Pair) -> Result<Value, StoreError> {
    let made = store.write(move |tx| {
        let id = Id::new();
        let name = tx.text(ContentKind::NAME, "Some editor");
        let scope = if it.projects.is_none() { "all" } else { "some" };
        let row = [
            ("team_id", "TEAM".into()),
            ("signing_identifier", (&id).into()),
            ("name_content_id", (&name).into()),
            ("tier", V::token(&it.tier)?),
            ("project_scope", scope.into()),
            ("state", "active".into()),
            ("created_seq", V::SEQ),
        ];
        let mut event = NewEvent::new(Actor::User, "test.paired", "mcp_pairing", &id);
        event = event.row(RowChange::insert(
            "mcp_pairing",
            [("id", (&id).into())],
            row,
        ));
        for project in it.projects.iter().flatten() {
            let project = Id::parse(project)?;
            let key = [
                ("pairing_id", (&id).into()),
                ("project_id", (&project).into()),
            ];
            event = event.row(RowChange::insert("mcp_pairing_project", key, []));
        }
        tx.append(event)?;
        Ok::<_, StoreError>(id.to_string())
    })?;
    Ok(json!(made.value))
}

/// A room in which nothing was said yet, with limits off.
pub fn room(app: &mut Follower, agents: &[&str]) -> Room {
    crate::tasks::room(app, agents)
}

/// Another project beside that of the room, with a session in which these agents
/// take part. Answers with the folder, the project and the session.
pub fn another_project(app: &mut Follower, agents: &[String]) -> (TempDir, String, String) {
    let channel = app
        .query("SELECT channel_id FROM project LIMIT 1")
        .remove(0);
    let (dir, path) = folders();
    let project = id(&app.folder(&channel[0], "Other", &path));
    let session = another_session(app, &project, agents);
    (dir, project, session)
}

/// Another session of a project, with these agents.
pub fn another_session(app: &mut Follower, project: &str, agents: &[String]) -> String {
    let session = app.session(project);
    for agent in agents {
        let sql = format!(
            "SELECT count(*) FROM session_agent WHERE session_id = '{session}'
               AND agent_id = '{agent}'"
        );
        if app.number(&sql) == 0 {
            let params = json!({"session_id": session, "agent_id": agent});
            app.value("session.add_agent", params);
        }
    }
    session
}

/// A reply that asks this at its end.
pub fn asking(question: &str, answers: &[&str]) -> String {
    let answers: String = answers.iter().map(|it| format!("\n- {it}")).collect();
    format!("I can't settle this.\n\nDECISION: {question}{answers}")
}

/// The same with what the agent would take.
pub fn asking_with(question: &str, answers: &[&str], take: usize, why: &str) -> String {
    format!(
        "{}\ntake: {take} | because: {why}",
        asking(question, answers)
    )
}

/// What the tests of the decisions do all the time.
pub trait Decide: Plan {
    /// Of all plans.
    fn decisions(&mut self, project: &str) -> Value {
        self.decisions_in(project, &json!("all"))
    }

    fn decisions_in(&mut self, project: &str, scope: &Value) -> Value {
        let params = json!({"project_id": project, "scope": scope});
        self.value("decisions.list", params)
    }

    /// The open ones as `Decision 1: What?`.
    fn open(&mut self, project: &str) -> Vec<String> {
        shown(&self.decisions(project)["open"])
    }

    fn past(&mut self, project: &str, state: &str) -> Vec<String> {
        let params = json!({"project_id": project, "scope": "all", "state": state});
        shown(&self.call_it("decisions.past", params)["items"])
    }

    fn decision(&mut self, id: &str) -> Value {
        self.value("decisions.get", json!({"id": id}))
    }

    /// The only open one.
    fn the_open_one(&mut self, project: &str) -> Value {
        let open = self.decisions(project)["open"].clone();
        assert_eq!(open.as_array().expect("a list").len(), 1, "{open}");
        open[0].clone()
    }

    /// Choose an answer the way a user does who has just seen it.
    fn choose(&mut self, decision: &Value, position: u32) -> Result<Value, String> {
        self.choose_and(decision, position, None)
    }

    fn choose_and(
        &mut self,
        decision: &Value,
        position: u32,
        go_on_with: Option<&str>,
    ) -> Result<Value, String> {
        let params = json!({
            "decision_id": decision["id"], "revision": decision["revision"],
            "position": position, "go_on_with": go_on_with,
        });
        let decided = self.try_run("decisions.answer", params)?;
        Ok(decided["value"].clone())
    }

    /// Answer it in the user's own words, as somebody does who has just seen it.
    fn answer_own(&mut self, decision: &Value, text: &str) -> Result<Value, String> {
        let params = json!({
            "decision_id": decision["id"], "revision": decision["revision"], "own_text": text,
        });
        let decided = self.try_run("decisions.answer", params)?;
        Ok(decided["value"].clone())
    }

    /// Give it these texts, as somebody does who has just seen it.
    fn edit(
        &mut self,
        decision: &Value,
        question: &str,
        answers: &[&str],
    ) -> Result<Value, String> {
        let params = json!({
            "decision_id": decision["id"], "revision": decision["revision"],
            "question": question, "answers": answers,
        });
        let edited = self.try_run("decisions.edit", params)?;
        Ok(edited["value"].clone())
    }

    /// The user asks something themselves.
    fn asks_own(
        &mut self,
        project: &str,
        session: Option<&str>,
        question: &str,
        answers: &[&str],
    ) -> Result<Value, String> {
        let params = json!({
            "project_id": project, "session_id": session, "question": question,
            "answers": answers,
        });
        let added = self.try_run("decisions.add", params)?;
        Ok(added["value"].clone())
    }

    /// Take another of its answers than the one that is shown as the user's.
    fn change_to(&mut self, decision: &Value, position: u32) -> Result<Value, String> {
        self.change_by(decision, &json!({ "position": position }))
    }

    /// The same in the user's own words.
    fn change_own(&mut self, decision: &Value, text: &str) -> Result<Value, String> {
        self.change_by(decision, &json!({ "own_text": text }))
    }

    fn change_by(&mut self, decision: &Value, how: &Value) -> Result<Value, String> {
        let mut params = how.clone();
        params["decision_id"] = decision["id"].clone();
        params["revision"] = decision["revision"].clone();
        params["from"] = decision["decided"]["position"].clone();
        let changed = self.try_run("decisions.change", params)?;
        Ok(changed["value"].clone())
    }

    /// Open it again as it is on the screen.
    fn reopen(&mut self, decision: &Value) -> Result<Value, String> {
        let open = self.try_run("decisions.reopen", as_shown(decision))?;
        Ok(open["value"].clone())
    }

    /// Drop it as it is on the screen.
    fn drop_it(&mut self, decision: &Value) -> Result<Value, String> {
        let dropped = self.try_run("decisions.drop", as_shown(decision))?;
        Ok(dropped["value"].clone())
    }

    /// Everything that is stored of one version of it, to see that it stays.
    fn version(&mut self, decision: &Value, revision: u32) -> Vec<Vec<String>> {
        let of = format!(
            "decision_id = '{}' AND revision = {revision}",
            text(&decision["id"])
        );
        let mut rows = self.query(&format!(
            "SELECT v.id, v.question_content_id, c.body, v.written_by, v.agent_id, v.pairing_id,
               v.source_message_id, v.recommended_position, v.why_content_id, w.body, v.created_seq
             FROM decision_version AS v LEFT JOIN content AS c ON c.id = v.question_content_id
               LEFT JOIN content AS w ON w.id = v.why_content_id
             WHERE {of}"
        ));
        assert_eq!(rows.len(), 1, "there is a version {revision}");
        rows.extend(self.query(&format!(
            "SELECT o.id, o.position, o.text_content_id, c.body, o.written_by, o.agent_id,
               o.pairing_id, o.named_agent_id, o.source_message_id, o.created_seq
             FROM decision_option AS o LEFT JOIN content AS c ON c.id = o.text_content_id
             WHERE {of} ORDER BY o.position"
        )));
        rows
    }

    fn put_into(&mut self, decision: &Value, to: Option<&str>) -> Result<Value, String> {
        let params = json!({
            "decision_id": decision["id"], "revision": decision["revision"],
            "from_session": decision["plan_session_id"], "to_session": to,
        });
        let moved = self.try_run("decisions.move", params)?;
        Ok(moved["value"].clone())
    }

    /// What Goober says below the messages of a session that asked something.
    fn below(&mut self, session: &str) -> Vec<String> {
        let blocks = self.call_it("decisions.blocks", json!({"session_id": session}));
        let blocks = blocks["items"].as_array().expect("a list").iter();
        blocks
            .map(|it| it["says"].as_str().expect("a sentence").to_owned())
            .collect()
    }

    /// The last of these, for the message that was just written.
    fn last_below(&mut self, session: &str) -> Option<String> {
        self.below(session).pop()
    }

    fn for_handoff(&mut self, session: &str) -> Value {
        self.value("decisions.for_handoff", json!({"id": session}))
    }

    /// Start a build from the plan of a session. Answers with the run, and with
    /// the text that its tool gets.
    fn build(&mut self, session: &str) -> (String, String) {
        let begun = self.call_it("test.build", json!({"session": session, "brief": "Do it."}));
        let text = |it: &Value| it.as_str().expect("a text").to_owned();
        (text(&begun["run"]), text(&begun["text"]))
    }

    /// What a run was told of decisions, and how it is now, in words.
    fn of_run_now(&mut self, run: &str) -> Vec<String> {
        let of_run = self.value("decisions.of_run", json!({"id": run}));
        let decisions = of_run["decisions"].as_array().expect("a list").iter();
        decisions
            .map(|it| {
                let says = it["says"].as_str().unwrap_or("the same");
                format!("Decision {}, {}: {says}", it["number"], text(&it["then"]))
            })
            .collect()
    }

    /// The messages that told the agents of decisions, everywhere, the oldest
    /// first. Those that were deleted are `purged`.
    fn told(&mut self) -> Vec<String> {
        let sql = "SELECT id FROM message WHERE kind = 'decision' ORDER BY created_seq";
        let ids: Vec<_> = self.query(sql).into_iter().flatten().collect();
        let mut told = Vec::new();
        for id in ids {
            let message = self.value("message.get", json!({"id": id}));
            assert_eq!(message["author"], "system");
            told.push(
                message["body"]["text"]
                    .as_str()
                    .unwrap_or("purged")
                    .to_owned(),
            );
        }
        told
    }

    fn inbox(&mut self) -> Value {
        self.value("inbox.items", json!({}))
    }

    /// The items about decisions, by the decision's number.
    fn in_inbox(&mut self) -> Vec<Value> {
        let inbox = self.inbox();
        let items = inbox["items"].as_array().expect("a list").iter();
        items
            .filter(|it| it["kind"] == "decision_open")
            .cloned()
            .collect()
    }

    /// Where something waits in a project, as `kind of tab id: why`.
    fn marks(&mut self, project: &str) -> (u64, BTreeSet<String>) {
        let marks = self.call_it("work_layout.marks", json!({"project_id": project}));
        let mut waiting = 0;
        let mut tabs = BTreeSet::new();
        for place in marks.as_array().expect("a list") {
            waiting += place["waiting"].as_u64().expect("a number");
            for tab in place["tabs"].as_array().expect("a list") {
                let why = tab["waiting"]["why"].as_str().unwrap_or("unsure");
                let kind = tab["kind"].as_str().expect("a kind");
                tabs.insert(format!("{kind} {}: {why}", text(&tab["ref"])));
            }
        }
        (waiting, tabs)
    }

    /// Choose in the inbox.
    fn click(&mut self, item: &Value, answer: &Value) -> Result<Value, String> {
        let params = json!({"id": item["id"], "version": item["version"], "answer": answer});
        let answered = self.try_run("inbox.answer", params)?;
        Ok(answered["value"].clone())
    }
}

impl Decide for Follower {}

pub fn text(value: &Value) -> String {
    value.as_str().expect("a text").to_owned()
}

/// What a client says about a decision that is on its screen.
pub fn as_shown(decision: &Value) -> Value {
    json!({
        "decision_id": decision["id"], "revision": decision["revision"],
        "state": decision["state"], "position": decision["decided"]["position"],
    })
}

/// Who wrote each of its answers, by kind.
pub fn writers(decision: &Value) -> Vec<String> {
    let answers = decision["answers"].as_array().expect("a list").iter();
    answers.map(|it| text(&it["written_by"]["kind"])).collect()
}

pub fn shown(decisions: &Value) -> Vec<String> {
    let decisions = decisions.as_array().expect("a list").iter();
    decisions.map(show).collect()
}

pub fn show(decision: &Value) -> String {
    let question = decision["question"]["text"].as_str().unwrap_or("purged");
    format!("Decision {}: {question}", decision["number"])
}

/// The texts of its answers, in order.
pub fn answers(decision: &Value) -> Vec<String> {
    let answers = decision["answers"].as_array().expect("a list").iter();
    answers
        .map(|it| it["text"]["text"].as_str().unwrap_or("purged").to_owned())
        .collect()
}

/// What an agent asked, once it is there. It is read after the reply was stored
/// and before the burst is over.
pub fn ask(app: &mut Follower, session: &str, thread: Option<&str>, reply: &str) -> Value {
    let message = app.says(session, thread, reply);
    let sql = format!("SELECT decision_id FROM decision_block WHERE message_id = '{message}'");
    let asked = app.query(&sql).pop().map(|mut row| row.remove(0));
    let decision = asked.filter(|it| !it.is_empty());
    let decision = decision.unwrap_or_else(|| panic!("nothing was asked: {reply}"));
    app.decision(&decision)
}
