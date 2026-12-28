//! A project whose agents can read its files, and stand-ins for their models
//! that ask for whatever a test wants to see.
//!
//! No model is asked here and nothing leaves this machine. Agents are given
//! tools only because each engine is told so (`fake.reading`): the one that
//! people have does not do it yet.
#![allow(dead_code)] // Not every test binary uses all of it.

use std::path::PathBuf;

use serde_json::{Value, json};

use crate::chat::{MODEL, PLAN, Talk};
use crate::delivery::Follower;
use crate::projws::{self, Scene};
use crate::workspace::{App, id};

pub struct Desk {
    pub scene: Scene,
    pub project: String,
    pub session: String,
    pub agents: Vec<String>,
    /// That of the first agent, which gets what a test scripts.
    pub provider: String,
    /// The folder of the project, as the drive spells it.
    pub top: PathBuf,
}

impl Desk {
    /// In a repository, as most projects are. `name@provider` chooses a
    /// provider, and without one it is `openai`.
    pub fn new(agents: &[&str]) -> Self {
        let scene = Scene::new();
        let top = projws::repository(&scene.real.join("pond"));
        Self::over(scene, top, agents)
    }

    /// In a folder that git knows nothing about.
    pub fn in_a_folder(agents: &[&str]) -> Self {
        let scene = Scene::new();
        let top = scene.real.join("plain");
        projws::write(&top.join("src/main.txt"), "hello\n");
        Self::over(scene, top, agents)
    }

    /// The user has said yes to reading there, and set no limits.
    pub fn over(mut scene: Scene, top: PathBuf, agents: &[&str]) -> Self {
        let app = &mut scene.app;
        let provider = agents.first().and_then(|name| name.split_once('@'));
        let provider = provider.map_or("openai", |it| it.1).to_owned();
        let agents: Vec<_> = agents.iter().map(|name| agent(app, name)).collect();
        let all: Vec<_> = agents.iter().map(String::as_str).collect();
        let channel = app.channel(&all);
        let project = id(&app.folder(&channel, "Pond", &top));
        let session = app.session(&project);
        app.no_limits();
        app.run("events.subscribe", json!({"since_seq": 0}));
        // A machine with much to do can need longer than an agent waits, and that
        // is not what a test is about.
        app.run("fake.reading", json!({"live": true, "call_ms": 120_000}));
        app.run("test.limits", json!({}));
        let mut desk = Self {
            scene,
            project,
            session,
            agents,
            provider,
            top,
        };
        desk.may_read(true);
        desk
    }

    pub fn app(&mut self) -> &mut Follower {
        &mut self.scene.app
    }

    /// What the user says about reading in this project.
    pub fn may_read(&mut self, on: bool) -> Value {
        let params = json!({"id": self.project, "on": on});
        self.scene.app.value("project.set_agent_reading", params)
    }

    pub fn write(&self, path: &str, text: &str) {
        projws::write(&self.top.join(path), text);
    }

    pub fn git(&self, args: &[&str]) -> String {
        projws::git(&self.top, args)
    }

    /// Say something and let it be answered like this. Returns what came of it,
    /// from the user's message on.
    pub fn talk(&mut self, text: &str, replies: Value) -> Vec<Value> {
        let app = &mut self.scene.app;
        app.script(&self.provider, replies);
        let said = app.say(&self.session, text);
        app.until("burst.finished");
        let page = app.page(&self.session);
        let all = page["messages"].as_array().expect("a list").iter();
        all.skip_while(|it| it["id"] != *said).cloned().collect()
    }

    /// What the provider was sent, in order.
    pub fn requests(&mut self) -> Vec<Value> {
        self.scene.app.requests(&self.provider)
    }

    /// What an agent is given for these calls, in one round.
    pub fn round(&mut self, calls: &[Value]) -> Vec<String> {
        self.talk("Have a look.", json!([asks(calls), says("Done.")]));
        let last = self.requests().pop();
        let mut rounds = answers(&last.expect("a request"));
        rounds.pop().expect("a round")
    }

    pub fn given(&mut self, call: Value) -> String {
        self.round(&[call]).pop().expect("an answer")
    }

    /// What it is given when it reads this file.
    pub fn file(&mut self, path: &str) -> String {
        self.given(read(path))
    }

    /// And when it lists this folder.
    pub fn folder(&mut self, path: &str) -> String {
        self.given(list(path))
    }

    /// The purposes and the costs of the requests for a message, in order.
    pub fn costs(&mut self, message: &str) -> Vec<(String, u64)> {
        let sql = format!(
            "SELECT purpose, cost_micro_usd FROM usage_event WHERE message_id = '{message}'
             ORDER BY seq"
        );
        let rows = self.scene.app.query(&sql).into_iter();
        rows.map(|row| (row[0].clone(), row[1].parse().expect("a cost")))
            .collect()
    }
}

/// An agent on the cheap model.
pub fn agent(app: &mut Follower, name: &str) -> String {
    let (handle, provider) = name.split_once('@').unwrap_or((name, "openai"));
    // A plan has no key and no price.
    if ![PLAN, "chatgpt"].contains(&provider) {
        let key = json!({"provider": provider, "key": "fake-key"});
        app.run("secrets.set", key);
        app.cheap(provider, MODEL);
    }
    let params = json!({
        "handle": handle, "name": handle, "provider": provider, "model": MODEL,
    });
    id(&app.value("agent.create", params)["agent"])
}

pub fn list(path: &str) -> Value {
    json!({"tool": "list_files", "arguments": {"path": path}})
}

pub fn read(path: &str) -> Value {
    json!({"tool": "read_file", "arguments": {"path": path}})
}

pub fn lines(path: &str, from: u64, lines: u64) -> Value {
    let arguments = json!({"path": path, "from_line": from, "lines": lines});
    json!({"tool": "read_file", "arguments": arguments})
}

pub fn search(query: &str) -> Value {
    json!({"tool": "search_files", "arguments": {"query": query}})
}

/// In a folder or in one file.
pub fn search_in(query: &str, path: &str) -> Value {
    json!({"tool": "search_files", "arguments": {"query": query, "path": path}})
}

/// What plan documents there are.
pub fn documents() -> Value {
    json!({"tool": "list_documents", "arguments": {}})
}

/// The text of one of them.
pub fn open(document: &Value) -> Value {
    json!({"tool": "read_document", "arguments": {"id": document["id"]}})
}

pub fn create(title: &str, text: &str) -> Value {
    json!({"tool": "create_document", "arguments": {"title": title, "text": text}})
}

/// Change this version of a document.
pub fn edit(document: &Value, base: u64, edits: &Value) -> Value {
    let arguments = json!({"id": document["id"], "base_version": base, "edits": edits});
    json!({"tool": "edit_document", "arguments": arguments})
}

/// A model that wants to look at something.
pub fn asks(calls: &[Value]) -> Value {
    json!({"asks": calls})
}

/// One that says something first.
pub fn asks_after(text: &str, calls: &[Value]) -> Value {
    json!({"text": [text], "asks": calls})
}

/// One that answers.
pub fn says(text: &str) -> Value {
    json!({"text": [text]})
}

/// What a request brings along of what the agent has looked at, round by round.
pub fn answers(request: &Value) -> Vec<Vec<String>> {
    let text = |call: &Value| call["answer"].as_str().expect("a text").to_owned();
    let rounds = request["rounds"].as_array().expect("a list").iter();
    let rounds = rounds.map(|round| round.as_array().expect("a list").iter().map(text).collect());
    rounds.collect()
}

/// The names of the tools in a request.
pub fn tools(request: &Value) -> Vec<String> {
    let tools = request["tools"].as_array().expect("a list").iter();
    let name = |it: &Value| it.as_str().expect("a name").to_owned();
    tools.map(name).collect()
}
