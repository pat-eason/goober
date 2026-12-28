//! An engine that is signed in with a ChatGPT plan, and the two servers on this Mac
//! that stand for OpenAI's: the one for the sign-in, and the one that answers. The
//! second counts everything that reaches it.
//!
//! What it answers is written by hand from the names in OpenAI's pages. Nothing here
//! reaches OpenAI.
#![allow(dead_code)] // Not every test binary uses all of it.

use std::collections::VecDeque;
use std::io::{Read, Write};
use std::net::{Ipv4Addr, TcpListener, TcpStream};
use std::path::PathBuf;
use std::process::Command;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Condvar, Mutex, MutexGuard};
use std::thread;

use goober_chatgpt_auth::stub::{Script, Stub};
use serde_json::{Value, json};
use tempfile::TempDir;

use crate::chat::{self, MODEL, Talk};
use crate::common::{Engine, temp_dir, wait_for};
use crate::delivery::Follower;
use crate::workspace::{App, folders, id};

/// The provider that all of this is about.
pub const CHATGPT: &str = "chatgpt";

/// The access token of a first sign-in.
pub const TOKEN: &str = "stub-access-token";

/// What a request is answered with.
#[derive(Clone)]
pub enum Reply {
    /// A stream with all of these, and its end.
    Events(Vec<Value>),
    /// A stream with these, then nothing more until the engine hangs up.
    Open(Vec<Value>),
    /// A status and a body.
    Status(u16, Value),
    /// The end of the connection.
    HangUp,
}

/// The beginning of a reply. The model has not begun yet.
pub fn created() -> Value {
    json!({"type": "response.created", "response": {"id": "resp_1", "status": "in_progress"}})
}

pub fn delta(text: &str) -> Value {
    json!({"type": "response.output_text.delta", "delta": text})
}

/// 100 tokens in and 10 out, like the scripted providers.
pub fn completed() -> Value {
    let usage = json!({"input_tokens": 100, "output_tokens": 10});
    json!({"type": "response.completed", "response": {"status": "completed", "usage": usage}})
}

pub fn failed(code: &str) -> Value {
    let error = json!({"code": code, "message": "A canary of OpenAI's."});
    json!({"type": "response.failed", "response": {"status": "failed", "error": error}})
}

/// A whole reply.
pub fn says(text: &str) -> Reply {
    Reply::Events(vec![created(), delta(text), completed()])
}

/// What the model has thought before it asked for something. Only OpenAI can read it.
pub const THOUGHT: &str = "sealed-canary-qwzxvbkt";

/// The model asks for all of these: the name of a tool, and what it is to do.
pub fn asks(calls: &[(&str, Value)]) -> Reply {
    static COUNT: AtomicU64 = AtomicU64::new(0);
    let begins = |item: &Value| json!({"type": "response.output_item.added", "item": item});
    let ends = |item: Value| json!({"type": "response.output_item.done", "item": item});
    let thought = json!({
        "type": "reasoning", "id": "rs_1", "summary": [], "encrypted_content": THOUGHT,
    });
    let mut events = vec![created(), begins(&thought), ends(thought)];
    for (name, arguments) in calls {
        // Another one each time, as OpenAI has it.
        let id = COUNT.fetch_add(1, Ordering::Relaxed);
        let mut item = json!({
            "type": "function_call", "id": format!("fc_{id}"), "call_id": format!("call_{id}"),
            "namespace": "goober", "name": name, "arguments": "", "status": "in_progress",
        });
        events.push(begins(&item));
        item["arguments"] = json!(arguments.to_string());
        item["status"] = json!("completed");
        events.push(ends(item));
    }
    events.push(completed());
    Reply::Events(events)
}

/// A refusal with one of the codes of the pages.
pub fn refuses(status: u16, code: &str) -> Reply {
    let error = json!({"code": code, "message": "A canary of OpenAI's."});
    Reply::Status(status, json!({ "error": error }))
}

pub const USED_UP: &str = "subscription_sharing_usage_limit_exceeded";

/// A request that reached the server.
#[derive(Clone)]
pub struct Seen {
    pub head: String,
    pub body: Value,
}

impl Seen {
    /// What the tools have brought so far.
    pub fn brought(&self) -> Vec<String> {
        let input = self.body["input"].as_array().expect("a list").iter();
        let brought = input.filter(|it| it["type"] == "function_call_output");
        let text = |it: &Value| it["output"].as_str().expect("a text").to_owned();
        brought.map(text).collect()
    }

    /// The names of the tools that came with it.
    pub fn tools(&self) -> Vec<String> {
        let tools = self.body["tools"][0]["tools"].as_array();
        let name = |it: &Value| it["name"].as_str().expect("a name").to_owned();
        tools.map_or(Vec::new(), |all| all.iter().map(name).collect())
    }

    /// The token that it came with.
    pub fn token(&self) -> &str {
        let mut lines = self.head.lines();
        let found = lines.find_map(|line| {
            let (name, value) = line.split_once(": ")?;
            let is_it = name.eq_ignore_ascii_case("authorization");
            is_it.then(|| value.strip_prefix("Bearer ").expect("a token"))
        });
        found.expect("a token")
    }
}

#[derive(Default)]
struct State {
    connections: usize,
    seen: Vec<Seen>,
    replies: VecDeque<Reply>,
    models: Option<Reply>,
    /// What this token is answered with, whatever was asked.
    refused: Option<String>,
    hold_models: bool,
    over: bool,
}

#[derive(Default)]
struct Shared {
    state: Mutex<State>,
    changed: Condvar,
}

impl Shared {
    fn lock(&self) -> MutexGuard<'_, State> {
        self.state.lock().expect("no panic")
    }
}

/// The server that answers. It ends with the test binary.
pub struct OpenAi {
    pub port: u16,
    shared: Arc<Shared>,
}

impl OpenAi {
    pub fn start() -> Self {
        let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).expect("binds");
        let port = listener.local_addr().expect("an address").port();
        let shared = Arc::new(Shared::default());
        let for_all = Arc::clone(&shared);
        thread::spawn(move || {
            for connection in listener.incoming().map_while(Result::ok) {
                let shared = Arc::clone(&for_all);
                shared.lock().connections += 1;
                thread::spawn(move || serve(connection, &shared));
            }
        });
        Self { port, shared }
    }

    pub fn reply(&self, reply: Reply) {
        self.shared.lock().replies.push_back(reply);
    }

    /// What it answers when it is asked for its models.
    pub fn models(&self, status: u16, body: Value) {
        self.shared.lock().models = Some(Reply::Status(status, body));
    }

    /// Answer nobody who asks for the models, or everybody again.
    pub fn hold_models(&self, hold: bool) {
        self.shared.lock().hold_models = hold;
        self.shared.changed.notify_all();
    }

    /// From now on this token is not good any more.
    pub fn refuse(&self, token: &str) {
        self.shared.lock().refused = Some(token.to_owned());
    }

    /// It says nothing any more: every connection ends without an answer.
    pub fn go_away(&self, away: bool) {
        self.shared.lock().over = away;
    }

    pub fn connections(&self) -> usize {
        self.shared.lock().connections
    }

    /// The requests for a reply, and those for the models.
    pub fn seen(&self) -> Vec<Seen> {
        self.of("POST /v1/responses ")
    }

    pub fn asked_for_models(&self) -> Vec<Seen> {
        self.of("GET /v1/models ")
    }

    fn of(&self, what: &str) -> Vec<Seen> {
        let state = self.shared.lock();
        let all = state.seen.iter();
        all.filter(|it| it.head.starts_with(what))
            .cloned()
            .collect()
    }
}

/// As many bytes as they said, whether or not anybody reads them.
fn send(connection: &mut TcpStream, status: u16, more: &str, body: &str) {
    let length = body.len();
    let head = format!("HTTP/1.1 {status} X\r\ncontent-length: {length}\r\n{more}\r\n");
    let _ = connection.write_all((head + body).as_bytes());
}

fn serve(mut connection: TcpStream, shared: &Shared) {
    if shared.lock().over {
        return;
    }
    let mut bytes = Vec::new();
    while let Some(seen) = read(&mut connection, &mut bytes) {
        // One that was open before ends the same way.
        if shared.lock().over {
            return;
        }
        let is_list = seen.head.starts_with("GET /v1/models ");
        let is_reply = seen.head.starts_with("POST /v1/responses ");
        let token = seen.token().to_owned();
        let reply = {
            let mut state = shared.lock();
            state.seen.push(seen);
            if state.refused.as_ref() == Some(&token) {
                refuses(401, "token_expired")
            } else if is_list {
                let held = shared.changed.wait_while(state, |state| state.hold_models);
                let state = held.expect("no panic");
                let none = Reply::Status(200, json!({"models": []}));
                state.models.clone().unwrap_or(none)
            } else if is_reply {
                let next = state.replies.pop_front();
                next.unwrap_or_else(|| says("Hello."))
            } else {
                Reply::Status(404, json!({}))
            }
        };
        let (events, open) = match reply {
            Reply::Events(events) => (events, false),
            Reply::Open(events) => (events, true),
            Reply::Status(status, body) => {
                let kind = "content-type: application/json\r\n";
                send(&mut connection, status, kind, &body.to_string());
                continue;
            }
            Reply::HangUp => return,
        };
        let head =
            "HTTP/1.1 200 OK\r\ncontent-type: text/event-stream\r\nconnection: close\r\n\r\n";
        let events: String = events.iter().map(|it| format!("data: {it}\n\n")).collect();
        let _ = connection.write_all((head.to_owned() + &events).as_bytes());
        if open {
            // Until it hangs up.
            let _ = connection.read(&mut [0; 16]);
        }
        return;
    }
}

fn read(connection: &mut TcpStream, bytes: &mut Vec<u8>) -> Option<Seen> {
    loop {
        if let Some(end) = bytes.windows(4).position(|it| it == b"\r\n\r\n") {
            let head = String::from_utf8_lossy(&bytes[..end]).into_owned();
            let length = head.lines().find_map(|line| {
                let (name, value) = line.split_once(": ")?;
                let is_it = name.eq_ignore_ascii_case("content-length");
                is_it.then(|| value.parse::<usize>().expect("a length"))
            });
            let whole = end + 4 + length.unwrap_or(0);
            if bytes.len() >= whole {
                let body = serde_json::from_slice(&bytes[end + 4..whole]).unwrap_or(Value::Null);
                bytes.drain(..whole);
                return Some(Seen { head, body });
            }
        }
        let mut more = [0; 16 * 1024];
        let count = connection.read(&mut more).ok().filter(|count| *count > 0)?;
        bytes.extend_from_slice(&more[..count]);
    }
}

/// An engine, a connection to it, and both servers.
pub struct Stand {
    pub app: Follower,
    pub engine: Engine,
    pub sign_in: Stub,
    pub openai: OpenAi,
}

impl Stand {
    /// Nobody is signed in, and nothing was chosen.
    pub fn new() -> Self {
        Self::in_dir(temp_dir(), Stub::start(Script::default()), OpenAi::start())
    }

    fn in_dir(dir: TempDir, sign_in: Stub, openai: OpenAi) -> Self {
        let engine = chat::start_with(dir, |command: &mut Command| {
            // Writes everything down that it can.
            command.env("GOOBER_LOG", "trace");
        });
        let app = Follower::enter(&engine);
        let mut stand = Self {
            app,
            engine,
            sign_in,
            openai,
        };
        let stub = json!({
            "port": stand.sign_in.address().port(),
            // Longer than any test takes, however slow the machine is.
            "patience_ms": 3_600_000, "wait_ms": 3_600_000,
        });
        stand.app.call("fake_chatgpt.stub", stub);
        let port = json!({"port": stand.openai.port});
        stand.app.call("fake.chatgpt", port);
        stand
    }

    /// The user has signed in, which turns the plan on, and has chosen no limits.
    pub fn signed_in() -> Self {
        let mut stand = Self::new();
        stand.sign_in();
        stand.app.plan_limits(json!("off"), json!("off"));
        stand
    }

    /// End the engine like a crash does, and start another on the same data. Its
    /// Keychain is empty, because the one for tests is only in memory.
    pub fn after_a_crash(self) -> Self {
        self.engine.signal(nix::sys::signal::Signal::SIGKILL);
        let (_, dir) = self.engine.wait();
        Self::in_dir(dir, self.sign_in, self.openai)
    }

    pub fn sign_in(&mut self) {
        let notice = self.app.call("chatgpt.sign_in_notice", json!({}));
        let ticket = json!({"ticket": notice["ticket"]});
        let started = self.app.call("chatgpt.sign_in_start", ticket);
        let address = started["address"].as_str().expect("an address");
        let callback = self.sign_in.approve(address).expect("a valid address");
        callback.send().expect("answered");
        wait_for("the sign-in", || {
            let state = self.app.call("chatgpt.sign_in_state", json!({}));
            (state["phase"] == "signed_in").then_some(())
        });
    }

    pub fn sign_out(&mut self) {
        self.app.call("chatgpt.sign_out", json!({}));
    }

    pub fn turn(&mut self, on: bool) {
        let enabled = json!({"enabled": on});
        self.app.call("chatgpt.set_enabled", enabled);
    }

    /// A session with these agents. `name@provider` chooses another one than the plan.
    pub fn room(&mut self, agents: &[&str]) -> Room {
        let agents: Vec<_> = agents
            .iter()
            .map(|name| {
                let (handle, provider) = name.split_once('@').unwrap_or((name, CHATGPT));
                let agent = json!({
                    "handle": handle, "name": handle, "provider": provider, "model": MODEL,
                });
                id(&self.app.value("agent.create", agent)["agent"])
            })
            .collect();
        let all: Vec<_> = agents.iter().map(String::as_str).collect();
        let channel = self.app.channel(&all);
        let (dir, path) = folders();
        let project = id(&self.app.folder(&channel, "Pond", &path));
        let session = self.app.session(&project);
        self.app.subscribe(0);
        Room {
            project,
            session,
            agents,
            top: path,
            _dir: dir,
        }
    }

    /// The user says yes to everything that agents can do in this project.
    pub fn allow_all(&mut self, room: &Room) {
        // A machine with much to do can need longer than an agent waits.
        let live = json!({"live": true, "call_ms": 120_000});
        self.app.run("fake.reading", live);
        let project = json!({"id": room.project, "on": true});
        self.app.value("project.set_agent_reading", project);
        for agent in &room.agents {
            let on = json!({"id": agent, "on": true});
            self.app.value("agent.set_plan_documents", on);
        }
    }

    /// Say something, and wait until the round is over. All that was said.
    pub fn talk(&mut self, session: &str, text: &str) -> Vec<String> {
        self.app.say(session, text);
        self.app.until("burst.finished");
        self.app.lines(session)
    }

    /// Say something that nobody can answer. The question that this led to.
    pub fn held(&mut self, session: &str, text: &str) -> Value {
        self.app.say(session, text);
        self.app.until("burst.waiting");
        self.app.page(session)["burst"]["question"].clone()
    }

    /// End what goes on in this session.
    pub fn stop(&mut self, session: &str) {
        let burst = id(&self.app.page(session)["burst"]);
        self.app.call("burst.stop", json!({"id": burst}));
        self.app.until("burst.stopped");
    }

    /// What the last message in this session says about its cost.
    pub fn cost(&mut self, session: &str) -> Value {
        let messages = self.app.page(session)["messages"].clone();
        let last = messages.as_array().expect("a list").last().cloned();
        last.expect("a message")["cost"].clone()
    }

    /// Who has paid for each request, as the books say it.
    pub fn books(&mut self) -> Vec<String> {
        let rows = "SELECT provider, cost_micro_usd, cost_basis FROM usage_event ORDER BY seq";
        let rows = self.app.query(rows).into_iter();
        rows.map(|row| {
            assert_eq!(row[..2], [CHATGPT, "null"]);
            row[2].clone()
        })
        .collect()
    }

    /// How many requests plans have had today, and how many have a cost that nobody
    /// knows.
    pub fn counted(&mut self) -> (u64, u64) {
        let today = self.app.call("usage.today", json!({}));
        assert_eq!(today["spent_micro_usd"], 0);
        let number = |name: &str| today[name].as_u64().expect("a number");
        (number("plan_requests"), number("unpriced"))
    }
}

/// A session, and the agents in it in the order they were named.
pub struct Room {
    pub project: String,
    pub session: String,
    pub agents: Vec<String>,
    /// The folder of the project.
    pub top: PathBuf,
    _dir: TempDir,
}
