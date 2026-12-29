//! An engine with scripted providers and a few methods for looking behind the
//! protocol, and what the tests of the chat service share.
//!
//! The tests of this crate are built with `test-providers`, so no engine here
//! knows how to reach a real provider.
#![allow(dead_code)] // Not every test binary uses all of it.

use std::path::Path;
use std::process::Command;

use goober_engine::chat::{Draft, DraftPurpose, NewMessage, Place, Shown, store_message};
use goober_engine::threads::{BranchPoint, NewThread, fork_thread};
use goober_engine::workspace::WorkspaceError;
use goober_engine::{AppOrigin, Context, Registry, models};
use goober_protocol::chat::SendMessage;
use goober_protocol::message::ErrorBody;
use goober_protocol::models::ListModels;
use goober_protocol::threads::ThreadStatus;
use goober_store::{
    Actor, ContentKind, Id, NewEvent, RowChange, Store, StoreError, Value as Stored,
};
use rusqlite::types::ValueRef;
use serde::Deserialize;
use serde::de::DeserializeOwned;
use serde_json::{Value, json};
use tempfile::TempDir;

use crate::common::{Engine, play_the_engine, temp_dir};
use crate::delivery::Follower;
use crate::workspace::{App, folders, id, is_in_the_log};

/// Not a test. [`start`] runs this binary again with only this in it.
#[test]
#[ignore = "started by other tests"]
fn engine_process() {
    play_the_engine(add_methods);
}

pub fn start() -> Engine {
    start_in(temp_dir())
}

/// Start it with its data in `dir`, which an earlier one may have used.
pub fn start_in(dir: TempDir) -> Engine {
    start_with(dir, |_| {})
}

pub fn start_with(dir: TempDir, change: impl FnOnce(&mut Command)) -> Engine {
    let mut command = Command::new(std::env::current_exe().expect("this binary"));
    change(&mut command);
    Engine::played_by("chat::engine_process", dir, command)
}

/// End the engine like a crash does, and start another on the same data.
pub fn crash_and_restart(engine: Engine) -> Engine {
    engine.signal(nix::sys::signal::Signal::SIGKILL);
    let (_, dir) = engine.wait();
    start_in(dir)
}

#[derive(Deserialize)]
struct Query {
    sql: String,
}

#[derive(Deserialize)]
struct DraftOf {
    session: String,
    thread: Option<String>,
    purpose: String,
    /// The user was shown that a plan pays. Otherwise a large amount.
    #[serde(default)]
    on_plan: bool,
}

#[derive(Deserialize)]
struct Review {
    session: String,
    title: String,
    text: String,
    to: Vec<String>,
}

#[derive(Deserialize)]
struct SendAs {
    session: String,
    text: String,
    to: Vec<String>,
}

#[derive(Deserialize)]
struct SendWho {
    who: String,
    message: SendMessage,
}

#[derive(Deserialize)]
struct Branch {
    session: String,
    parent: Option<String>,
    from: String,
    /// Said in the thread.
    text: String,
    /// What comes back from it: a recap in the session, or a note in this one.
    recap: Option<String>,
    note_in: Option<String>,
    /// The instructions of a coding run that starts from it.
    brief: Option<String>,
}

/// What came out of a thread, in the main line or in another thread.
#[derive(Deserialize)]
struct BringBack {
    session: String,
    source: String,
    kind: String,
    into: Option<String>,
}

#[derive(Deserialize)]
struct Close {
    id: String,
    status: String,
}

#[derive(Deserialize)]
struct ListAs {
    who: String,
    list: ListModels,
}

pub fn add_methods(context: &Context, registry: &mut Registry) {
    on_store(context, registry, "test.query", |store, params: Query| {
        store.read(|r| {
            r.query(&params.sql, [], |row| {
                (0..row.as_ref().column_count())
                    .map(|column| Ok(shown(row.get_ref(column)?)))
                    .collect::<rusqlite::Result<Vec<_>>>()
            })
            .map(|rows| json!(rows))
        })
    });
    on_store(context, registry, "test.rebuild", |store, _: Value| {
        Ok(json!(is_in_the_log(store)?))
    });
    on_store(context, registry, "test.branch", |store, it: Branch| {
        Ok(json!(store.write(move |tx| branch(tx, it))?.value))
    });
    on_store(
        context,
        registry,
        "test.bring_back",
        |store, it: BringBack| Ok(json!(store.write(move |tx| bring_back(tx, it))?.value)),
    );
    // The state of a thread that a merge will set one day.
    on_store(context, registry, "test.close", |store, it: Close| {
        let status = ThreadStatus::from_name(&it.status).expect("a status");
        let thread = parse(&it.id);
        let set = [
            ("status", status.as_str().into()),
            ("updated_seq", Stored::SEQ),
        ];
        let row = RowChange::update("thread", [("id", (&thread).into())], set);
        let event = NewEvent::new(Actor::System, "test.closed", "thread", &thread).row(row);
        store.write(move |tx| tx.append(event))?;
        Ok(Value::Null)
    });

    let chat = context.chat.clone();
    registry.method("test.draft", move |_: AppOrigin, params: DraftOf| {
        let chat = chat.clone();
        async move {
            let purpose = match params.purpose.as_str() {
                "recap" => DraftPurpose::Recap,
                "tasks" => DraftPurpose::Tasks,
                _ => DraftPurpose::Handoff,
            };
            let draft = Draft {
                place: Place {
                    session: parse(&params.session),
                    thread: params.thread.as_deref().map(parse),
                },
                purpose,
                agent: None,
                instruction: "Sum up this conversation.".to_owned(),
                // These tests are about something else than the price.
                shown: match params.on_plan {
                    true => Shown::Plan { credits: None },
                    false => Shown::Money(Some(u64::MAX)),
                },
                model: None,
            };
            let done = chat.draft(draft).await.map_err(ErrorBody::from)?;
            Ok::<_, ErrorBody>(json!({
                "agent": done.agent.as_str(),
                "text": done.text,
                "complete": done.complete,
                "problem": done.problem,
            }))
        }
    });
    // The way a review and the assistant will call it.
    let chat = context.chat.clone();
    registry.method("test.send_as_assistant", move |_: AppOrigin, it: SendAs| {
        let chat = chat.clone();
        async move {
            let message = NewMessage {
                place: Place::main(parse(&it.session)),
                kind: "review",
                text: it.text,
                to: Some(it.to.iter().map(|id| parse(id)).collect()),
            };
            let sent = chat.send_message(Actor::Assistant, message).await;
            sent.map_err(ErrorBody::from)
        }
    });
    // What the app sends for the user, if somebody else could send it.
    let chat = context.chat.clone();
    registry.method("test.send_as", move |_: AppOrigin, it: SendWho| {
        let chat = chat.clone();
        async move {
            let who = match it.who.as_str() {
                "assistant" => Actor::Assistant,
                "mcp" => Actor::Mcp,
                "system" => Actor::System,
                _ => Actor::User,
            };
            let sent = chat.send_from_user(who, it.message).await;
            sent.map_err(ErrorBody::from)
        }
    });
    // The way the assistant and tools outside of Goober will read this list.
    let services = context.clone();
    registry.method("test.models_for_tool", move |_: AppOrigin, it: ListAs| {
        let services = services.clone();
        async move {
            let who = match it.who.as_str() {
                "assistant" => Actor::Assistant,
                _ => Actor::Mcp,
            };
            models::list_for_tool(&services, who, it.list).await
        }
    });
    // A thread at the end of a session and the first message in it, both or
    // neither, the way a review will open one.
    let (chat, database) = (context.chat.clone(), context.database.clone());
    registry.method("test.review", move |_: AppOrigin, it: Review| {
        let (chat, database) = (chat.clone(), database.clone());
        async move {
            let session = parse(&it.session);
            let from = Place::main(session.clone());
            let done = database.run(move |store| {
                store.write(move |tx| {
                    let new = NewThread {
                        from,
                        at: BranchPoint::End,
                        title: Some(it.title),
                        origin: Some("review"),
                    };
                    let thread = fork_thread(tx, Actor::User, new)?;
                    let message = NewMessage {
                        place: Place {
                            session,
                            thread: Some(thread),
                        },
                        kind: "review",
                        text: it.text,
                        to: Some(it.to.iter().map(|id| parse(id)).collect()),
                    };
                    let place = message.place.clone();
                    store_message(tx, Actor::User, message)?;
                    Ok::<_, WorkspaceError>(place)
                })
            });
            let place = done.await.map_err(ErrorBody::from)?.value;
            chat.start(place.clone());
            Ok::<_, ErrorBody>(place.thread.map(|thread| thread.to_string()))
        }
    });
}

fn parse(id: &str) -> Id {
    Id::parse(id).expect("an id")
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

fn shown(value: ValueRef<'_>) -> String {
    match value {
        ValueRef::Null => "null".to_owned(),
        ValueRef::Integer(it) => it.to_string(),
        ValueRef::Real(it) => it.to_string(),
        ValueRef::Text(it) | ValueRef::Blob(it) => String::from_utf8_lossy(it).into_owned(),
    }
}

/// The message that a merge will write one day.
fn bring_back(tx: &mut goober_store::WriteTx<'_>, it: BringBack) -> Result<String, StoreError> {
    let kind = match it.kind.as_str() {
        "recap" => "recap",
        "merge" => "merge",
        _ => "handoff",
    };
    let id = Id::new();
    let body = tx.text(ContentKind::RECAP, "What came out of it");
    let into = it.into.as_deref().map(parse);
    let row = RowChange::insert(
        "message",
        [("id", (&id).into())],
        [
            ("session_id", (&parse(&it.session)).into()),
            ("thread_id", into.as_ref().into()),
            ("kind", kind.into()),
            ("author", "user".into()),
            ("source_thread_id", (&parse(&it.source)).into()),
            ("body_content_id", (&body).into()),
            ("state", "complete".into()),
            ("created_seq", Stored::SEQ),
            ("placed_seq", Stored::SEQ),
        ],
    );
    tx.append(NewEvent::new(Actor::System, "test.added", "message", &id).row(row))?;
    Ok(id.to_string())
}

/// A thread with one message, and what was made from it, as a merge will write
/// it one day. Answers with the ids.
fn branch(tx: &mut goober_store::WriteTx<'_>, it: Branch) -> Result<Value, StoreError> {
    let (session, from) = (parse(&it.session), parse(&it.from));
    let parent = it.parent.as_deref().map(parse);
    let thread = Id::new();
    tx.append(
        NewEvent::new(Actor::System, "test.added", "thread", &thread).row(RowChange::insert(
            "thread",
            [("id", (&thread).into())],
            [
                ("session_id", (&session).into()),
                ("parent_thread_id", parent.as_ref().into()),
                ("fork_message_id", (&from).into()),
                ("status", "open".into()),
                ("created_seq", Stored::SEQ),
                ("updated_seq", Stored::SEQ),
            ],
        )),
    )?;
    let mut say = |text: String, kind: &'static str, thread: Option<&Id>, to: &Id, of| {
        let id = Id::new();
        let body = tx.text(ContentKind::MESSAGE, text);
        let row = RowChange::insert(
            "message",
            [("id", (&id).into())],
            [
                ("session_id", to.into()),
                ("thread_id", thread.into()),
                ("kind", kind.into()),
                ("author", "user".into()),
                ("source_thread_id", Option::<&Id>::into(of)),
                ("body_content_id", (&body).into()),
                ("state", "complete".into()),
                ("created_seq", Stored::SEQ),
                ("placed_seq", Stored::SEQ),
            ],
        );
        tx.append(NewEvent::new(Actor::System, "test.added", "message", &id).row(row))?;
        Ok::<_, StoreError>(id.to_string())
    };
    let message = say(it.text, "chat", Some(&thread), &session, None)?;
    let recap = it
        .recap
        .map(|text| say(text, "recap", None, &session, Some(&thread)));
    let recap = recap.transpose()?;
    let note = it.note_in.map(|other| {
        let text = "a note for later".to_owned();
        say(text, "handoff", None, &parse(&other), Some(&thread))
    });
    let note = note.transpose()?;
    let run = match it.brief {
        Some(brief) => Some(run(tx, &session, &thread, brief)?),
        None => None,
    };
    Ok(json!({
        "thread": thread.as_str(), "message": message, "recap": recap, "note": note, "run": run,
    }))
}

fn run(
    tx: &mut goober_store::WriteTx<'_>,
    session: &Id,
    thread: &Id,
    brief: String,
) -> Result<String, StoreError> {
    let project = tx.query(
        "SELECT project_id FROM session WHERE id = ?1",
        [session.as_str()],
        |row| row.get::<_, String>(0),
    )?;
    let project = Id::parse(&project[0])?;
    let id = Id::new();
    let (cwd, brief) = (
        tx.text(ContentKind::PATH, "/somewhere"),
        tx.text(ContentKind::BRIEF, brief),
    );
    let row = RowChange::insert(
        "coding_run",
        [("id", (&id).into())],
        [
            ("project_id", (&project).into()),
            ("session_id", session.into()),
            ("thread_id", thread.into()),
            ("tool", "a-tool".into()),
            ("cwd_content_id", (&cwd).into()),
            ("brief_content_id", (&brief).into()),
            ("state", "ended".into()),
            ("created_seq", Stored::SEQ),
            ("updated_seq", Stored::SEQ),
        ],
    );
    tx.append(NewEvent::new(Actor::System, "test.added", "coding_run", &id).row(row))?;
    Ok(id.to_string())
}

/// The model of every agent here. One token costs one millionth of a dollar,
/// whatever kind it is.
pub const MODEL: &str = "test-model";

/// A provider that is asked with a monthly plan of the user's.
pub const PLAN: &str = "claude_plan";

/// What a reply with the fake's usual usage costs: 100 tokens in and 10 out.
pub const REPLY_COST: u64 = 110;

/// What is set aside for a reply of full length, before the prompt is counted.
pub const FULL_REPLY: u64 = 4_096;

/// A session, and the agents in it in the order they were named.
pub struct Room {
    pub session: String,
    pub agents: Vec<String>,
    pub project: String,
    pub dir: TempDir,
}

/// What the tests do all the time.
pub trait Talk: App {
    fn push(&mut self) -> Value;

    /// The next pushed event or live message of this kind. What comes before it
    /// is dropped.
    fn until(&mut self, kind: &str) -> Value {
        loop {
            let pushed = self.push();
            if pushed["kind"] == kind {
                return pushed;
            }
        }
    }

    /// The next deltas, until this text is there.
    fn until_text(&mut self, text: &str) {
        let mut so_far = String::new();
        while !so_far.ends_with(text) {
            let delta = self.until("message.delta");
            so_far.push_str(delta["payload"]["text"].as_str().expect("a text"));
        }
    }

    fn run(&mut self, method: &str, params: Value) -> Value;

    /// Agents on the cheap model, one provider each if there are enough names.
    /// `name@provider` chooses one.
    fn room(&mut self, agents: &[&str]) -> Room {
        let agents: Vec<_> = agents
            .iter()
            .map(|name| {
                let (handle, provider) = name.split_once('@').unwrap_or((name, "openai"));
                // A plan has no key and no price.
                if provider != PLAN {
                    self.run(
                        "secrets.set",
                        json!({"provider": provider, "key": "fake-key"}),
                    );
                    self.cheap(provider, MODEL);
                }
                let params = json!({
                    "handle": handle, "name": handle, "provider": provider, "model": MODEL,
                });
                id(&self.value("agent.create", params)["agent"])
            })
            .collect();
        let all: Vec<_> = agents.iter().map(String::as_str).collect();
        let channel = self.channel(&all);
        let (dir, path) = folders();
        let project = id(&self.folder(&channel, "Pond", &path));
        let session = self.session(&project);
        Room {
            session,
            agents,
            project,
            dir,
        }
    }

    fn session(&mut self, project: &str) -> String {
        id(&self.value("session.create", json!({"project_id": project})))
    }

    fn cheap(&mut self, provider: &str, model: &str) {
        let one = 1_000_000;
        let price = json!({
            "provider": provider, "model": model,
            "input": one, "output": one, "cache_read": one, "cache_write": one,
        });
        self.run("price.set", price);
    }

    fn limits(&mut self, burst_ask: Value, daily_stop: Value) {
        let set = json!({"burst_ask": limit(burst_ask), "daily_stop": limit(daily_stop)});
        assert_eq!(self.run("limits.set", set.clone()), set);
    }

    fn no_limits(&mut self) {
        self.limits(json!("off"), json!("off"));
    }

    /// Those for plans: a number of requests, or `"off"`.
    fn plan_limits(&mut self, burst_ask: Value, daily_stop: Value) {
        let limit = |limit: Value| match limit.is_number() {
            true => json!({ "requests": limit }),
            false => limit,
        };
        let set = json!({"burst_ask": limit(burst_ask), "daily_stop": limit(daily_stop)});
        assert_eq!(self.run("limits.set_plan", set.clone()), set);
    }

    fn script(&mut self, provider: &str, replies: Value) {
        self.run(
            "fake.script",
            json!({"provider": provider, "replies": replies}),
        );
    }

    /// Plain replies from the usual provider.
    fn replies(&mut self, texts: &[&str]) {
        let replies: Vec<_> = texts.iter().map(|text| json!({"text": [text]})).collect();
        self.script("openai", json!(replies));
    }

    /// Go on with the oldest open reply.
    fn more(&mut self, provider: &str, mut reply: Value) {
        reply["provider"] = provider.into();
        self.run("fake.more", reply);
    }

    fn requests(&mut self, provider: &str) -> Vec<Value> {
        let requests = self.run("fake.requests", json!({"provider": provider}));
        requests.as_array().expect("a list").clone()
    }

    /// Returns the id of the message.
    fn say(&mut self, session: &str, text: &str) -> String {
        id(&self.value(
            "session.send_message",
            json!({"session_id": session, "text": text}),
        ))
    }

    fn page(&mut self, session: &str) -> Value {
        self.run("message.list", json!({"session_id": session}))
    }

    /// The conversation as lines of `author: text (state)`, the state left out
    /// when it is complete.
    fn lines(&mut self, session: &str) -> Vec<String> {
        lines_of(&self.page(session))
    }

    /// A thread from this message, which is in `parent` or in the main line.
    /// Returns its id.
    fn fork(&mut self, session: &str, parent: Option<&str>, from: &str) -> String {
        let params = json!({
            "session_id": session, "parent_thread_id": parent, "at_message_id": from,
        });
        id(&self.value("thread.fork", params))
    }

    /// The same three in a thread.
    fn say_in(&mut self, session: &str, thread: &str, text: &str) -> String {
        let params = json!({"session_id": session, "thread_id": thread, "text": text});
        id(&self.value("session.send_message", params))
    }

    fn page_in(&mut self, session: &str, thread: &str) -> Value {
        let params = json!({"session_id": session, "thread_id": thread});
        self.run("message.list", params)
    }

    fn lines_in(&mut self, session: &str, thread: &str) -> Vec<String> {
        lines_of(&self.page_in(session, thread))
    }

    /// A room in which something has been said already, and the ids of that: the
    /// user's message and the answer.
    fn started(&mut self, agents: &[&str]) -> (Room, Vec<String>) {
        let room = self.room(agents);
        self.no_limits();
        self.run("events.subscribe", json!({"since_seq": 0}));
        let said = self.talk(&room.session, None, "Hello.", &["Hello to you."]);
        (room, said)
    }

    /// Say something and wait until everybody has answered. Returns the ids of
    /// what is new.
    fn talk(
        &mut self,
        session: &str,
        thread: Option<&str>,
        text: &str,
        replies: &[&str],
    ) -> Vec<String> {
        self.replies(replies);
        let said = match thread {
            Some(thread) => self.say_in(session, thread, text),
            None => self.say(session, text),
        };
        self.until("burst.finished");
        let page = match thread {
            Some(thread) => self.page_in(session, thread),
            None => self.page(session),
        };
        let all = page["messages"].as_array().expect("a list").iter();
        all.map(id).skip_while(|id| *id != said).collect()
    }

    /// What the agent that spoke last would be shown in a line, as `role: text`.
    /// Asks for a draft, which changes nothing there, and leaves out what that
    /// adds.
    fn view(&mut self, session: &str, thread: Option<&str>) -> Vec<String> {
        self.replies(&["-"]);
        let draft = json!({"session": session, "thread": thread, "purpose": "recap"});
        self.run("test.draft", draft);
        let request = self.requests("openai").pop().expect("a request");
        let blocks = request["blocks"].as_array().expect("a list").iter();
        let text = |block: &Value, field: &str| block[field].as_str().expect("a text").to_owned();
        let blocks = blocks.map(|it| format!("{}: {}", text(it, "role"), text(it, "text")));
        let mut blocks: Vec<_> = blocks.collect();
        let last = blocks.pop().expect("the instruction");
        assert!(last.contains("Sum up this conversation."), "{last}");
        blocks
    }

    /// End a thread the way the user would who agrees with what the preview
    /// says. The mode is in `how`. Answers with the result, or with the code of
    /// the refusal.
    fn merge(&mut self, thread: &str, mut how: Value) -> Result<Value, String> {
        let shown = self.try_run("thread.merge.preview", json!({"id": thread}))?;
        if how["mode"] != "handoff" {
            how["into_thread_id"] = shown["value"]["into"]["id"].clone();
        }
        let params = json!({"id": thread, "seq": shown["seq"], "how": how});
        let merged = self.try_run("thread.merge.confirm", params)?;
        Ok(merged["value"].clone())
    }

    /// The answer, or the code of the refusal.
    fn try_run(&mut self, method: &str, params: Value) -> Result<Value, String>;

    /// One number from the database.
    fn number(&mut self, sql: &str) -> u64 {
        let rows = self.query(sql);
        rows[0][0].parse().expect("a number")
    }
}

impl Talk for Follower {
    fn push(&mut self) -> Value {
        self.next()
    }

    fn run(&mut self, method: &str, params: Value) -> Value {
        self.call(method, params)
    }

    fn try_run(&mut self, method: &str, params: Value) -> Result<Value, String> {
        let answer = self.ask(method, params);
        match answer["error"]["code"].as_str() {
            Some(code) => Err(code.to_owned()),
            None => Ok(answer["result"].clone()),
        }
    }
}

fn limit(limit: Value) -> Value {
    match limit.is_number() {
        true => json!({ "micro_usd": limit }),
        false => limit,
    }
}

fn lines_of(page: &Value) -> Vec<String> {
    let messages = page["messages"].as_array().expect("a list").iter();
    let waiting = page["waiting"].as_array().expect("a list").iter();
    messages.chain(waiting).map(line).collect()
}

pub fn line(message: &Value) -> String {
    let text = match &message["body"] {
        Value::Null => "-",
        Value::String(purged) => purged,
        body => body["text"].as_str().expect("a text"),
    };
    let state = message["state"].as_str().expect("a state");
    let state = match message["end"]["code"].as_str() {
        Some(code) => format!(" ({state}: {code})"),
        None if state == "complete" => String::new(),
        None => format!(" ({state})"),
    };
    format!(
        "{}: {text}{state}",
        message["author"].as_str().unwrap_or("?")
    )
}

/// The blocks of a request as `role: text`.
pub fn blocks(request: &Value) -> Vec<String> {
    let blocks = request["blocks"].as_array().expect("a list").iter();
    let blocks = blocks.map(|block| {
        let text = |field: &str| block[field].as_str().expect("a text").trim_end().to_owned();
        format!("{}: {}", text("role"), text("text"))
    });
    blocks.collect()
}

/// Ask the database with the system's own program, as a person would.
pub fn sqlite3(data_dir: &Path, sql: &str) -> String {
    let done = Command::new("/usr/bin/sqlite3")
        .arg("-readonly")
        .arg(data_dir.join("goober.db"))
        .arg(sql)
        .output()
        .expect("runs");
    let said = String::from_utf8_lossy(&done.stdout).into_owned();
    let failed = String::from_utf8_lossy(&done.stderr).into_owned();
    assert!(done.status.success(), "{failed}");
    said.trim().to_owned()
}
