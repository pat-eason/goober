//! A stand-in for a LiteLLM proxy that counts everything that reaches it, and
//! an engine with a few more ways to its settings than the app has.
#![allow(dead_code)] // Not every test binary uses all of it.

use std::collections::VecDeque;
use std::io::{Read, Write};
use std::net::{SocketAddr, TcpListener, TcpStream};
use std::process::Command;
use std::sync::{Arc, Condvar, Mutex, MutexGuard};
use std::thread;

use goober_engine::settings::{SETTINGS, SettingsError, set_own};
use goober_engine::{AppOrigin, Context, Registry};
use goober_protocol::litellm::{SetLiteLlm, SetLiteLlmModels};
use goober_protocol::message::{Empty, ErrorBody};
use goober_store::Actor;
use serde::Deserialize;
use serde_json::{Value, json};

use crate::chat::{self, MODEL, Talk};
use crate::common::{Engine, play_the_engine, temp_dir, wait_for};
use crate::delivery::Follower;
use crate::workspace::{folders, id};

/// Not a test. [`start`] runs this binary again with only this in it.
#[test]
#[ignore = "started by other tests"]
fn engine_process() {
    play_the_engine(|context, registry| {
        chat::add_methods(context, registry);
        add_methods(context, registry);
    });
}

/// Writes everything down that it can.
pub fn start() -> Engine {
    let mut command = Command::new(std::env::current_exe().expect("this binary"));
    command.env("GOOBER_LOG", "trace");
    Engine::played_by("litellm::engine_process", temp_dir(), command)
}

#[derive(Deserialize)]
struct Own {
    key: String,
    value: Value,
}

fn add_methods(context: &Context, registry: &mut Registry) {
    // As another version of Goober could have left it, past the service.
    let database = context.database.clone();
    registry.method("test.own", move |_: AppOrigin, params: Own| {
        let database = database.clone();
        async move {
            let spec = SETTINGS.iter().find(|spec| spec.key == params.key);
            let key = spec.expect("a setting").key;
            let done = database.run(move |store| {
                store.write(move |tx| {
                    set_own(tx, Actor::User, key, &params.value)?;
                    Ok::<_, SettingsError>(())
                })
            });
            done.await.map(|_| Empty {}).map_err(ErrorBody::from)
        }
    });
    // The commands of the service, by somebody who acts for the user.
    for (name, actor) in [("assistant", Actor::Assistant), ("mcp", Actor::Mcp)] {
        let name = |verb: &str| -> &'static str { format!("test.{name}_{verb}").leak() };
        let it = context.litellm.clone();
        registry.method(name("set"), move |_: AppOrigin, params: SetLiteLlm| {
            let it = it.clone();
            async move { it.set(actor, params).await.map_err(ErrorBody::from) }
        });
        let it = context.litellm.clone();
        registry.method(
            name("set_models"),
            move |_: AppOrigin, params: SetLiteLlmModels| {
                let it = it.clone();
                async move { it.set_models(actor, params).await.map_err(ErrorBody::from) }
            },
        );
        let it = context.litellm.clone();
        registry.method(name("remove"), move |_: AppOrigin, _: Empty| {
            let it = it.clone();
            async move { it.remove(actor).await.map_err(ErrorBody::from) }
        });
    }
}

/// What is sent to the next request for a reply.
#[derive(Clone)]
pub enum Reply {
    /// All at once, and the end of the connection.
    Whole(String),
    /// The head and this, then nothing until [`Proxy::let_go`], then the rest.
    Held(String, String),
    /// A status and a body.
    Status(u16, String),
}

/// A reply that says `text`, with what the proxy claims it has used.
pub fn says(text: &str, usage: Value) -> String {
    let events = [
        json!({"choices": [{"index": 0, "delta": {"content": text}}]}),
        json!({"choices": [{"index": 0, "delta": {}, "finish_reason": "stop"}]}),
        json!({"choices": [], "usage": usage}),
    ];
    let events: String = events.iter().map(|it| format!("data: {it}\n\n")).collect();
    events + "data: [DONE]\n\n"
}

/// A reply that asks for these tools, each with its arguments.
pub fn calls(calls: &[(&str, Value)]) -> String {
    let calls = calls.iter().enumerate().map(|(at, (name, arguments))| {
        json!({
            "index": at, "id": format!("call_{at}"), "type": "function",
            "function": {"name": name, "arguments": arguments.to_string()},
        })
    });
    let calls: Vec<_> = calls.collect();
    let events = [
        json!({"choices": [{"index": 0, "delta": {"tool_calls": calls}}]}),
        json!({"choices": [{"index": 0, "delta": {}, "finish_reason": "tool_calls"}]}),
        json!({"choices": [], "usage": usual()}),
    ];
    let events: String = events.iter().map(|it| format!("data: {it}\n\n")).collect();
    events + "data: [DONE]\n\n"
}

/// 100 tokens in and 10 out, like the scripted providers.
pub fn usual() -> Value {
    json!({"prompt_tokens": 100, "completion_tokens": 10, "total_tokens": 110})
}

#[derive(Clone)]
pub struct Seen {
    pub head: String,
    pub body: Value,
}

impl Seen {
    pub fn key(&self) -> Option<&str> {
        self.head.lines().find_map(|line| {
            let (name, value) = line.split_once(": ")?;
            let is_it = name.eq_ignore_ascii_case("authorization");
            is_it.then(|| value.strip_prefix("Bearer ").unwrap_or(value))
        })
    }
}

#[derive(Default)]
struct State {
    connections: usize,
    bytes: usize,
    seen: Vec<Seen>,
    replies: VecDeque<Reply>,
    models: Option<(u16, String)>,
    /// What it knows about them, and who asked for that.
    about: Option<String>,
    asked_about: Vec<Seen>,
    go: bool,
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

pub struct Proxy {
    pub at: SocketAddr,
    shared: Arc<Shared>,
}

impl Proxy {
    pub fn start() -> Self {
        let listener = TcpListener::bind("127.0.0.1:0").expect("binds");
        let at = listener.local_addr().expect("an address");
        let shared = Arc::new(Shared::default());
        let for_all = Arc::clone(&shared);
        // Ends with the test binary.
        thread::spawn(move || {
            for connection in listener.incoming().map_while(Result::ok) {
                let shared = Arc::clone(&for_all);
                shared.lock().connections += 1;
                thread::spawn(move || serve(connection, &shared));
            }
        });
        Self { at, shared }
    }

    pub fn address(&self) -> String {
        format!("http://{}", self.at)
    }

    /// Under the name that people use.
    pub fn by_name(&self) -> String {
        format!("http://localhost:{}", self.at.port())
    }

    /// Connections, and bytes that came in.
    pub fn touched(&self) -> (usize, usize) {
        let state = self.shared.lock();
        (state.connections, state.bytes)
    }

    pub fn seen(&self) -> Vec<Seen> {
        self.shared.lock().seen.clone()
    }

    pub fn reply(&self, reply: Reply) {
        self.shared.lock().replies.push_back(reply);
    }

    pub fn say(&self, text: &str) {
        self.reply(Reply::Whole(says(text, usual())));
    }

    /// What it answers when it is asked for its models.
    pub fn models(&self, status: u16, body: &Value) {
        self.shared.lock().models = Some((status, body.to_string()));
    }

    /// What it answers when it is asked about its models. Without this it refuses, as
    /// most proxies do.
    pub fn about(&self, body: &Value) {
        self.shared.lock().about = Some(body.to_string());
    }

    /// The questions about its models. They are not among those that it has
    /// [seen](Self::seen).
    pub fn asked_about(&self) -> Vec<Seen> {
        self.shared.lock().asked_about.clone()
    }

    pub fn wait_for_requests(&self, count: usize) {
        wait_for("a request to the proxy", || {
            (self.shared.lock().seen.len() >= count).then_some(())
        });
    }

    pub fn let_go(&self) {
        self.shared.lock().go = true;
        self.shared.changed.notify_all();
    }
}

fn serve(mut connection: TcpStream, shared: &Shared) {
    let mut bytes = Vec::new();
    while let Some(seen) = read(&mut connection, &mut bytes, shared) {
        let asks = |what: &str| seen.head.starts_with(what);
        let is_list = asks("GET /v1/models ");
        let is_about = asks("GET /v1/model/info ");
        let is_chat = asks("POST /v1/chat/completions ");
        let reply = {
            let mut state = shared.lock();
            let state = &mut *state;
            let seen_there = match is_about {
                true => &mut state.asked_about,
                false => &mut state.seen,
            };
            seen_there.push(seen);
            if is_list {
                let (status, body) = state.models.clone().unwrap_or_default();
                Reply::Status(status, body)
            } else if is_about {
                let about = state.about.clone();
                about.map_or(Reply::Status(403, String::new()), |it| {
                    Reply::Status(200, it)
                })
            } else if is_chat {
                let next = state.replies.pop_front();
                next.unwrap_or_else(|| Reply::Whole(says("Hello.", usual())))
            } else {
                Reply::Status(404, String::new())
            }
        };
        let head =
            "HTTP/1.1 200 OK\r\ncontent-type: text/event-stream\r\nconnection: close\r\n\r\n";
        // Nobody may be listening any more.
        let _ = match reply {
            Reply::Whole(events) => connection.write_all((head.to_owned() + &events).as_bytes()),
            Reply::Held(first, rest) => {
                let _ = connection.write_all((head.to_owned() + &first).as_bytes());
                let state = shared.lock();
                let go = shared.changed.wait_while(state, |state| !state.go);
                drop(go.expect("no panic"));
                connection.write_all(rest.as_bytes())
            }
            Reply::Status(status, body) => {
                let length = body.len();
                let head = format!("HTTP/1.1 {status} X\r\ncontent-length: {length}\r\n\r\n");
                let _ = connection.write_all((head + &body).as_bytes());
                continue;
            }
        };
        return;
    }
}

fn read(connection: &mut TcpStream, bytes: &mut Vec<u8>, shared: &Shared) -> Option<Seen> {
    loop {
        if let Some(end) = bytes.windows(4).position(|it| it == b"\r\n\r\n") {
            let head = String::from_utf8_lossy(&bytes[..end]).into_owned();
            let length = head.lines().find_map(|line| {
                let (name, value) = line.split_once(": ")?;
                let is_it = name.eq_ignore_ascii_case("content-length");
                is_it.then(|| value.parse::<usize>().expect("a length"))
            });
            let length = length.unwrap_or(0);
            if bytes.len() >= end + 4 + length {
                let body = bytes[end + 4..end + 4 + length].to_vec();
                bytes.drain(..end + 4 + length);
                let body = serde_json::from_slice(&body).unwrap_or(Value::Null);
                return Some(Seen { head, body });
            }
        }
        let mut more = [0; 16 * 1024];
        let count = connection.read(&mut more).ok().filter(|count| *count > 0)?;
        shared.lock().bytes += count;
        bytes.extend_from_slice(&more[..count]);
    }
}

/// What the tests of the proxy do all the time.
pub trait Proxied: Talk {
    /// Use this proxy with this key, or with none, and its one model.
    fn use_proxy(&mut self, address: &str, key: Option<&str>) {
        let set = match key {
            Some(key) => json!({"address": address, "key": key}),
            None => json!({"address": address, "no_key": true}),
        };
        self.run("litellm.set", set);
        self.run("litellm.set_models", json!({"models": [MODEL]}));
    }

    /// A session with one agent whose model comes from the proxy.
    fn proxied_session(&mut self) -> (String, tempfile::TempDir) {
        let agent = json!({
            "handle": "finch", "name": "Finch", "provider": "litellm", "model": MODEL,
        });
        let agent = id(&self.value("agent.create", agent)["agent"]);
        let channel = self.channel(&[&agent]);
        let (dir, path) = folders();
        let project = id(&self.folder(&channel, "Pond", &path));
        (self.session(&project), dir)
    }

    /// The code of the question that a message has led to.
    fn question_after(&mut self, session: &str, text: &str) -> String {
        self.say(session, text);
        self.until("burst.waiting");
        let burst = self.page(session)["burst"].clone();
        burst["question"]["code"]
            .as_str()
            .expect("a question")
            .to_owned()
    }

    fn stop(&mut self, session: &str) {
        let burst = id(&self.page(session)["burst"]);
        self.run("burst.stop", json!({"id": burst}));
        self.until("burst.stopped");
    }
}

impl Proxied for Follower {}
