//! An agent that answers with the user's Claude plan and can look at the files of a
//! project, with a stand-in for its program.
//!
//! What the stand-in says is in `claude_plan::tools`, in the order in which the real one
//! did it. So Goober has to give it everything at the right moment, or it waits for ever.
#![allow(dead_code)] // Not every test binary uses all of it.

use std::path::PathBuf;
use std::process::Command;

use serde_json::{Value, json};
use tempfile::TempDir;

use crate::chat::{Room, Talk};
use crate::claude_plan::tools::{
    Call, FOR_DOCUMENTS, FOR_FILES, answers, asks, reads, round, sets_up,
};
use crate::claude_plan::{Stand, lines};
use crate::common::temp_dir;
use crate::workspace::App;

/// What is in the file that is there from the start.
pub const BEANS: &str = "# Beans\nSow them in May.\n";

pub struct Garden {
    pub stand: Stand,
    pub room: Room,
    /// The folder of the project.
    pub top: PathBuf,
    /// Of the user, as far as git knows.
    pub home: TempDir,
    may_read: bool,
    may_write: bool,
}

impl Garden {
    pub fn new() -> Self {
        Self::with(|_| {})
    }

    /// `change` gets the command that starts the engine.
    pub fn with(change: impl FnOnce(&mut Command)) -> Self {
        let home = temp_dir();
        let mut stand = Stand::with(|command| {
            command.env("HOME", home.path());
            command.env_remove("XDG_CONFIG_HOME");
            change(command);
        });
        let room = stand.room(&["ana"]);
        // A machine with much to do can need longer than an agent waits.
        let live = json!({"live": true, "call_ms": 120_000});
        stand.app.run("fake.reading", live);
        let top = room.dir.path().canonicalize().expect("exists");
        let mut garden = Self {
            stand,
            room,
            top,
            home,
            may_read: false,
            may_write: false,
        };
        garden.write("beans.md", BEANS);
        garden.may_read(true);
        garden
    }

    pub fn write(&self, path: &str, text: &str) {
        std::fs::write(self.top.join(path), text).expect("writes");
    }

    /// What the user says about reading in this project.
    pub fn may_read(&mut self, on: bool) {
        let params = json!({"id": self.room.project, "on": on});
        self.stand.app.value("project.set_agent_reading", params);
        self.may_read = on;
    }

    /// And about plan documents.
    pub fn may_write(&mut self, on: bool) {
        let params = json!({"id": self.room.agents[0], "on": on});
        self.stand.app.value("agent.set_plan_documents", params);
        self.may_write = on;
    }

    /// What the program does the next time that it is started, once it is set up with the
    /// tools that Ana has now.
    pub fn reply(&mut self, says: impl IntoIterator<Item = Value>) {
        let files = FOR_FILES.iter().filter(|_| self.may_read);
        let documents = FOR_DOCUMENTS.iter().filter(|_| self.may_write);
        let tools: Vec<_> = files.chain(documents).copied().collect();
        let mut all = sets_up(&tools);
        all.extend(says);
        self.stand.reply(all);
    }

    pub fn say(&mut self, text: &str) -> String {
        self.stand.app.say(&self.room.session, text)
    }

    /// Say something, and wait until the round is over. The last message.
    pub fn talk(&mut self, text: &str) -> String {
        self.say(text);
        self.until_finished();
        self.last()
    }

    /// Wait until the round is over, and nobody is asked before that.
    pub fn until_finished(&mut self) {
        let asked = self.until_over();
        assert_eq!(asked, None, "the user is asked");
    }

    /// Wait until nothing goes on without the user. What they are asked, or None when
    /// the round is over.
    pub fn until_over(&mut self) -> Option<String> {
        loop {
            let pushed = self.stand.app.push();
            if pushed["kind"] == "burst.finished" {
                return None;
            }
            if pushed["kind"] == "burst.waiting" {
                let code = pushed["data"]["code"].as_str();
                return Some(code.expect("a code").to_owned());
            }
        }
    }

    /// The last message, as `agent: text (state: code)`.
    pub fn last(&mut self) -> String {
        let mut lines = self.stand.app.lines(&self.room.session);
        lines.pop().expect("a message")
    }

    pub fn go_on(&mut self) {
        self.stand.go_on(&self.room.session);
    }

    pub fn stop(&mut self) {
        self.stand.stop(&self.room.session);
    }

    pub fn question(&mut self) -> Value {
        self.stand.burst(&self.room.session)["question"].clone()
    }

    /// Ana looks at one file, and the user is asked before she gets anything of it.
    /// `then` is what the program does after its question.
    pub fn asks_in_the_middle(&mut self, then: impl IntoIterator<Item = Value>) {
        self.stand.app.plan_limits(json!(1), json!("off"));
        let mut says = asks("Let me look.", &[beans()]);
        says.extend(then);
        self.reply(says);
        self.say("What about the beans?");
        assert_eq!(self.stand.until_held(), "plan_ask_to_continue");
    }

    /// What the programs have read, one message for each line.
    pub fn read(&self) -> Vec<Value> {
        let all = lines(&self.stand.says("inputs")).into_iter();
        all.map(|it| serde_json::from_str(&it).expect("JSON"))
            .collect()
    }

    /// What they were given for their calls, in order.
    pub fn given(&self) -> Vec<String> {
        let read = self.read();
        let results = read.iter().filter_map(|it| {
            let id = it["response"]["request_id"].as_str()?;
            let result = &it["response"]["response"]["mcp_response"]["result"];
            id.starts_with("c-").then(|| {
                // The program writes one that failed into a log of its own.
                assert_eq!(result["isError"], false);
                let text = result["content"][0]["text"].as_str();
                text.expect("a text").to_owned()
            })
        });
        results.collect()
    }

    /// The plan documents that there are.
    pub fn documents(&mut self) -> Vec<Value> {
        let params = json!({"project_id": self.room.project, "scope": "all", "state": "active"});
        let mut listed = self.stand.app.call("docs.list", params);
        let listed = listed["items"].take();
        serde_json::from_value(listed).expect("a list")
    }

    /// The requests of today as `purpose basis`.
    pub fn books(&mut self) -> Vec<String> {
        let sql = "SELECT purpose || ' ' || cost_basis FROM usage_event ORDER BY seq";
        self.stand.app.query(sql).concat()
    }

    /// Nothing is left of any program, and there is a place for the next one.
    pub fn nothing_is_left(&mut self) {
        self.stand.wait_for_the_end_of_all();
        crate::common::wait_for("the end of its files", || {
            let left = self.stand.own("running").len() + self.stand.own("texts").len();
            (left == 0).then_some(())
        });
        self.stand.app.plan_limits(json!("off"), json!("off"));
    }
}

/// A look at the file that is there from the start.
pub fn beans() -> Call {
    reads("toolu_1", "beans.md")
}

/// A look at that, and an answer.
pub fn one_look(answer: &str) -> Vec<Value> {
    let mut all = round("Let me look.", &[beans()]);
    all.extend(answers(answer));
    all
}
