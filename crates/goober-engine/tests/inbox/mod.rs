//! An engine in which everything that there is can wait for the user.
#![allow(dead_code)] // Not every test binary uses all of it.

use std::fs;
use std::path::PathBuf;

use serde_json::{Value, json};

use crate::agents::{Tool, Yard};
use crate::chat::{MODEL, PLAN, Room, Talk};
use crate::delivery::Follower;
use crate::layout::Shop;
use crate::projws::inbox::{Decide, MINUTE, later_than_before, now};
use crate::projws::{self, Scene};
use crate::tasks::{Plan, line, with_list};
use crate::workspace::{App, id};

/// A command that shows what it was started with, and that fails.
pub const FAILS: &str = "echo no such package; exit 7";

pub struct Desk {
    pub yard: Yard,
    /// For the coding runs, each in a build worktree of its own.
    pub shop: Shop,
    pub room: Room,
    /// An agent for which there is no key.
    pub keyless: String,
}

impl Desk {
    pub fn new() -> Self {
        Self::of(Yard::new())
    }

    pub fn of(mut yard: Yard) -> Self {
        let shop = Shop::new(&mut yard);
        let app = &mut yard.scene.app;
        let room = app.room(&["ana", "ben", "cleo"]);
        app.cheap("anthropic", MODEL);
        let keyless = json!({
            "handle": "dora", "name": "dora", "provider": "anthropic", "model": MODEL,
        });
        let keyless = id(&app.value("agent.create", keyless)["agent"]);
        app.no_limits();
        app.subscribe(0);
        Self {
            yard,
            shop,
            room,
            keyless,
        }
    }

    pub fn app(&mut self) -> &mut Follower {
        &mut self.yard.scene.app
    }

    pub fn scene(&mut self) -> &mut Scene {
        &mut self.yard.scene
    }

    /// Another session of the room's project, with these agents.
    pub fn session(&mut self, agents: &[&str]) -> String {
        let params = json!({"project_id": self.room.project, "agents": agents});
        id(&self.app().value("session.create", params))
    }

    /// The code for which the agents in a new session wait. Returns that, and
    /// the session.
    fn held(&mut self, agent: &str) -> (String, String) {
        later_than_before();
        let session = self.session(&[agent]);
        self.app().say(&session, "Go on.");
        let waiting = self.app().until("burst.waiting");
        let code = waiting["data"]["code"].as_str().expect("a code").to_owned();
        (code, session)
    }

    /// Agents that need a yes. The limits are off again after that.
    pub fn asks_to_spend(&mut self) -> String {
        self.app().limits(json!(0), json!("off"));
        let agent = self.room.agents[0].clone();
        let (code, session) = self.held(&agent);
        assert_eq!(code, "ask_to_continue");
        self.app().no_limits();
        session
    }

    /// Agents that have come to the limit of the day. That is so small then that
    /// it is reached by what was said before.
    pub fn stopped_for_today(&mut self) -> String {
        self.app().limits(json!("off"), json!(1));
        let agent = self.room.agents[0].clone();
        let (code, session) = self.held(&agent);
        assert_eq!(code, "daily_stop");
        session
    }

    /// Agents on a plan that has nothing left.
    pub fn plan_is_used_up(&mut self) -> String {
        let agent = json!({"handle": "piet", "name": "piet", "provider": PLAN, "model": MODEL});
        let agent = id(&self.app().value("agent.create", agent)["agent"]);
        self.app().plan_limits(json!("off"), json!("off"));
        let used_up = json!([{"error": {"code": "plan_used_up"}}]);
        self.app().script(PLAN, used_up);
        let (code, session) = self.held(&agent);
        assert_eq!(code, "plan_used_up");
        session
    }

    /// Agents without a key.
    pub fn has_no_key(&mut self) -> String {
        let agent = self.keyless.clone();
        let (code, session) = self.held(&agent);
        assert_eq!(code, "no_key");
        session
    }

    /// A run in a folder of its own that works.
    pub fn works(&mut self, name: &str) -> (String, Tool) {
        later_than_before();
        let (run, mut tool) = self.shop.start(&mut self.yard, name);
        tool.prompted();
        self.yard.until(&run, "working");
        (run, tool)
    }

    pub fn run_asks(&mut self, name: &str, command: &str) -> (String, Tool) {
        let (run, mut tool) = self.works(name);
        tool.asks(command);
        self.yard.until(&run, "needs_you");
        (run, tool)
    }

    pub fn run_finished(&mut self, name: &str) -> (String, Tool) {
        let (run, mut tool) = self.works(name);
        tool.done();
        self.yard.until(&run, "done");
        (run, tool)
    }

    pub fn run_failed(&mut self, name: &str) -> (String, Tool) {
        let (run, mut tool) = self.works(name);
        tool.fire("StopFailure", json!({"error": "rate_limit"}));
        self.yard.until(&run, "errored");
        (run, tool)
    }

    /// A run whose program ends while it asks.
    pub fn run_cut_off(&mut self, name: &str) -> String {
        let (run, mut tool) = self.run_asks(name, "make all");
        tool.order(json!({"exit": 0}));
        self.yard.until(&run, "ended");
        run
    }

    /// Agents suggest these tasks in the room's session.
    pub fn suggest(&mut self, titles: &[&str]) {
        later_than_before();
        let lines: Vec<_> = titles.iter().map(|title| line(title)).collect();
        let list = with_list(&lines.iter().map(String::as_str).collect::<Vec<_>>());
        let session = self.room.session.clone();
        self.app().says(&session, None, &list);
    }

    /// A project whose setup has failed, and its repository.
    pub fn setup_failed(&mut self, name: &str, command: &str) -> (Value, String) {
        later_than_before();
        let scene = self.scene();
        let (_, repository) = scene.repository(name);
        scene.set_setup(&repository, Some(command), &[]);
        let project = scene.project(&repository, name, json!({}));
        assert_eq!(projws::state(&project), "setup_failed");
        (project, repository)
    }

    /// An agent asks this in the room's session.
    pub fn asks_to_decide(&mut self, question: &str) {
        later_than_before();
        let session = self.room.session.clone();
        let reply = format!("DECISION: {question}\n- The first\n- The second");
        self.app().says(&session, None, &reply);
    }

    /// A project whose folder was taken away, and where that is now.
    pub fn folder_missing(&mut self, name: &str) -> (Value, PathBuf) {
        later_than_before();
        let scene = self.scene();
        let (_, repository) = scene.repository(name);
        let project = scene.project(&repository, name, json!({}));
        let away = scene.real.join(format!("{name}-away"));
        fs::rename(projws::path(&project), &away).expect("renames");
        scene.app.call("workspace.check", json!({}));
        (project, away)
    }

    pub fn request(&mut self, from: Option<&str>) -> String {
        later_than_before();
        let params = json!({
            "session": null, "from": from, "paired": true, "text": "Change the limit",
            "expires_at": now() + 10 * MINUTE,
        });
        let made = self.app().call("test.request", params);
        made.as_str().expect("an id").to_owned()
    }

    /// How many of what `work_layout.marks` has are tabs that wait.
    pub fn tabs_that_wait(&mut self) -> usize {
        let projects = self.app().query("SELECT id FROM project");
        let mut waiting = 0;
        for project in projects.into_iter().flatten() {
            let params = json!({"project_id": project});
            let marks = self.app().call("work_layout.marks", params);
            for place in marks.as_array().expect("a list") {
                let tabs = place["tabs"].as_array().expect("a list");
                waiting += tabs.iter().filter(|it| !it["waiting"].is_null()).count();
            }
        }
        waiting
    }

    /// Runs that ask and agents that are held, as the inbox has them, without
    /// those that are put off.
    pub fn stopped(&mut self) -> usize {
        let inbox = self.app().inbox();
        let items = inbox["items"].as_array().expect("a list").iter();
        items.filter(|it| it["class"] == 1).count()
    }
}
