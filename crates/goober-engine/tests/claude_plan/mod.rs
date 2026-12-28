//! An engine with a stand-in for the program that answers for a Claude plan.
//!
//! No test starts the real one. An engine that is built for tests looks nowhere for
//! it until it is told where, and then only there.
#![allow(dead_code)] // Not every test binary uses all of it.

use std::fs::{self, Permissions};
use std::os::unix::fs::{PermissionsExt, symlink};
use std::path::{Path, PathBuf};
use std::process::Command;

use nix::sys::signal::kill;
use nix::unistd::Pid;
use serde_json::{Value, json};
use tempfile::TempDir;

use crate::chat::{self, PLAN, Room, Talk};
use crate::common::{Engine, temp_dir, wait_for};
use crate::delivery::Follower;

pub mod says;
pub mod tools;

pub const STAND_IN: &str = include_str!("../fixtures/claude_plan/stand-in.sh");

/// The oldest one that Goober takes.
pub const OLDEST: &str = "2.1.358";

pub struct Stand {
    pub app: Follower,
    pub engine: Engine,
    home: TempDir,
    /// How many it was given so far.
    replies: usize,
}

impl Stand {
    /// It is there and signed in with a plan, and the user has not turned it on.
    pub fn new() -> Self {
        Self::with(|_| {})
    }

    /// `change` gets the command that starts the engine.
    pub fn with(change: impl FnOnce(&mut Command)) -> Self {
        let home = temp_dir();
        let engine = chat::start_with(temp_dir(), change);
        let app = Follower::enter(&engine);
        let mut stand = Self {
            app,
            engine,
            home,
            replies: 0,
        };
        fs::create_dir_all(stand.says("replies")).expect("creates");
        stand.install("first");
        stand.say("version", &format!("{OLDEST} (Name)\n"));
        stand.say("status", &signed_in("max").to_string());
        stand.set_up(json!({}));
        stand
    }

    /// End the engine like a crash does, and start another on the same data.
    pub fn after_a_crash(self) -> Self {
        let engine = chat::crash_and_restart(self.engine);
        let app = Follower::enter(&engine);
        let mut stand = Self {
            app,
            engine,
            home: self.home,
            replies: self.replies,
        };
        stand.set_up(json!({}));
        stand
    }

    /// Look for it here and nowhere else, and take it although nobody has signed it.
    pub fn set_up(&mut self, more: Value) {
        let mut all = json!({"folders": [self.path("bin")]});
        for (name, value) in more.as_object().expect("an object") {
            all[name] = value.clone();
        }
        self.app.call("fake.claude_plan", all);
    }

    pub fn path(&self, name: &str) -> PathBuf {
        let home = self.home.path().canonicalize().expect("exists");
        home.join(name)
    }

    /// Something that the stand-in reads or writes.
    pub fn says(&self, name: &str) -> PathBuf {
        self.path("say").join(name)
    }

    /// Put it in this folder, and let the link lead there, as an update does.
    pub fn install(&self, folder: &str) -> PathBuf {
        let program = self.path(folder).join("claude");
        make_program(&program, STAND_IN);
        let (link, next) = (self.path("bin/claude"), self.path("bin/next"));
        make_folder(&self.path("bin"));
        symlink(&program, &next).expect("links");
        fs::rename(next, link).expect("renames");
        program
    }

    /// What it prints from now on, in one step.
    pub fn say(&self, name: &str, text: &str) {
        let next = self.says("next");
        fs::write(&next, text).expect("writes");
        fs::rename(next, self.says(name)).expect("renames");
    }

    pub fn forget(&self, name: &str) {
        fs::remove_file(self.says(name)).expect("is there");
    }

    /// The arguments of each start so far.
    pub fn starts(&self) -> Vec<String> {
        lines(&self.says("starts"))
    }

    /// How often it was started for this.
    pub fn count(&self, begin: &str) -> usize {
        let starts = self.starts();
        starts.iter().filter(|it| it.starts_with(begin)).count()
    }

    /// The number of each program that was started, in this order.
    pub fn pids(&self) -> Vec<i32> {
        let all = lines(&self.says("pids")).into_iter();
        all.map(|it| it.parse().expect("a number")).collect()
    }

    pub fn state(&mut self) -> Value {
        self.app.call("claude_plan.state", json!({}))
    }

    /// What a session is told about it. None for one that has yet to begin.
    pub fn used_up_in(&mut self, session: Option<&str>) -> Value {
        let session = session.map_or(json!({}), |id| json!({"session_id": id}));
        self.app.call("claude_plan.used_up", session)
    }

    pub fn turn(&mut self, on: bool) {
        let done = self
            .app
            .call("claude_plan.set_enabled", json!({"enabled": on}));
        assert_eq!(done, json!({"enabled": on}));
    }

    /// A session, once the user has allowed all that agents on the plan need. Each
    /// name without a provider is on the plan.
    pub fn room(&mut self, agents: &[&str]) -> Room {
        let on_plan = |name: &&str| match name.contains('@') {
            true => (*name).to_owned(),
            false => format!("{name}@{PLAN}"),
        };
        let agents: Vec<_> = agents.iter().map(on_plan).collect();
        let agents: Vec<_> = agents.iter().map(String::as_str).collect();
        self.turn(true);
        let room = self.app.room(&agents);
        self.app.plan_limits(json!("off"), json!("off"));
        self.app.subscribe(0);
        room
    }

    /// What it does the next time that it is started for a reply, after those that
    /// were given before. See `says`.
    pub fn reply(&mut self, says: impl IntoIterator<Item = Value>) {
        self.replies += 1;
        let mut text = String::new();
        for line in says {
            match line.as_str() {
                Some(line) => text.push_str(line),
                None => text.push_str(&line.to_string()),
            }
            text.push('\n');
        }
        self.say(&format!("replies/{:04}", self.replies), &text);
    }

    /// Say something, and wait until the round is over.
    pub fn talk(&mut self, session: &str, text: &str) -> Vec<String> {
        self.app.say(session, text);
        self.app.until("burst.finished");
        self.app.lines(session)
    }

    /// Say something that nobody can answer. The code of the question.
    pub fn held(&mut self, session: &str, text: &str) -> String {
        self.app.say(session, text);
        self.until_held()
    }

    pub fn until_held(&mut self) -> String {
        let waiting = self.app.until("burst.waiting");
        waiting["data"]["code"].as_str().expect("a code").to_owned()
    }

    pub fn burst(&mut self, session: &str) -> Value {
        self.app.page(session)["burst"].clone()
    }

    /// The user's yes to the question that is open in this session.
    pub fn go_on(&mut self, session: &str) {
        let burst = self.burst(session);
        let answer = json!({"id": burst["id"], "question": burst["question"]["id"]});
        self.app.call("burst.continue", answer);
    }

    /// End what goes on in this session.
    pub fn stop(&mut self, session: &str) {
        let id = self.burst(session)["id"].clone();
        self.app.call("burst.stop", json!({ "id": id }));
        self.app.until("burst.stopped");
    }

    /// How many requests the plan has had today.
    pub fn counted(&mut self) -> u64 {
        let today = self.app.call("usage.today", json!({}));
        today["plan_requests"].as_u64().expect("a number")
    }

    /// How often it was started for a reply.
    pub fn answered(&self) -> usize {
        self.count("-p ")
    }

    /// Wait until every program that was started is gone, and all that is known of
    /// what those have started.
    pub fn wait_for_the_end_of_all(&self) {
        for pid in self.pids() {
            wait_for("the end of a program", || (!is_there(pid)).then_some(()));
        }
    }

    /// What is in this folder of Goober's own.
    pub fn own(&self, folder: &str) -> Vec<PathBuf> {
        let folder = self.engine.data_dir().join("claude-plan").join(folder);
        let all = fs::read_dir(folder).into_iter().flatten().flatten();
        all.map(|it| it.path()).collect()
    }
}

/// What it says when somebody has signed in with this plan. The names are those of
/// the real one.
pub fn signed_in(plan: &str) -> Value {
    json!({
        "loggedIn": true, "authMethod": "claude.ai", "apiProvider": "firstParty",
        "email": "someone@example.com", "orgId": "an-id", "orgName": "Someone",
        "subscriptionType": plan,
    })
}

fn make_folder(folder: &Path) {
    fs::create_dir_all(folder).expect("creates");
    fs::set_permissions(folder, Permissions::from_mode(0o755)).expect("sets the mode");
}

pub fn make_program(path: &Path, text: &str) {
    make_folder(path.parent().expect("a parent"));
    fs::write(path, text).expect("writes");
    fs::set_permissions(path, Permissions::from_mode(0o755)).expect("sets the mode");
}

/// The lines that have been written to a file so far.
pub fn lines(path: &Path) -> Vec<String> {
    let text = fs::read_to_string(path).unwrap_or_default();
    // The last one may not be there as a whole.
    let whole = text.rfind('\n').map_or("", |end| &text[..end]);
    whole.lines().map(str::to_owned).collect()
}

/// One that has ended and was not reaped yet counts as well.
pub fn is_there(pid: i32) -> bool {
    kill(Pid::from_raw(pid), None).is_ok()
}
