//! Random days with the decision inbox, with a second calculation beside it.
//!
//! In each step something happens that a user, an agent, a coding tool or the
//! computer can do. Then the list of the engine has to be the one that is worked
//! out here: from all events, read from the first one on, and from what this test
//! did itself. That is slow and simple. From the engine come only the order of the
//! kinds and what other calls say about a setup, a plan and the costs of the day.
//! Every item that was ever on the screen is kept, and clicked on again much later.
//!
//! The steps come from a number, so a run can be repeated. To do more:
//!
//! ```text
//! GOOBER_ATTACK_SEED=7 GOOBER_ATTACK_STEPS=500 cargo test --test inbox_attack
//! ```

mod agents;
mod chat;
mod common;
mod delivery;
mod inbox;
mod layout;
mod projws;
mod tasks;
mod workspace;

use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::fs;
use std::path::PathBuf;
use std::thread;
use std::time::{Duration, Instant};

use agents::Tool;
use chat::Talk;
use common::{PATIENCE, wait_for};
use goober_protocol::inbox::InboxKind;
use inbox::Desk;
use layout::another_window;
use projws::inbox::{DAY, Decide, MINUTE, now};
use projws::path;
use serde_json::{Value, json};
use tasks::{line, with_list};
use workspace::{App, id};

/// Numbers that look random and are the same each time (xorshift).
struct Dice(u64);

impl Dice {
    /// From 0 up to `sides`, without it.
    fn roll(&mut self, sides: usize) -> usize {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        usize::try_from(self.0 >> 33).expect("fits") % sides
    }

    fn one_of<'a, T>(&mut self, all: &'a [T]) -> Option<&'a T> {
        match all.len() {
            0 => None,
            len => all.get(self.roll(len)),
        }
    }
}

struct Event {
    seq: i64,
    ts: i64,
    kind: String,
    about: String,
    data: Value,
}

/// A coding run, as this test knows it.
struct Run {
    id: String,
    /// None once its program has ended.
    tool: Option<Tool>,
    asked: u32,
    /// What it asked last.
    words: String,
}

/// A project with a worktree and a setup.
struct Place {
    project: Value,
    repository: String,
    /// The folder is there while it is taken away.
    away: PathBuf,
}

impl Place {
    fn ran(&self) -> Vec<String> {
        let ran = fs::read_to_string(path(&self.project).join("ran"));
        let ran = ran.unwrap_or_default();
        ran.lines().map(str::to_owned).collect()
    }
}

struct Request {
    id: String,
    made: i64,
    expires: i64,
    used: bool,
}

/// An item that has to be in the list.
#[derive(Debug, Clone)]
struct Expected {
    kind: &'static str,
    about: String,
    /// None when only the engine can know it.
    since: Option<i64>,
    /// What the user decides on, in words of this test. With another one the
    /// item has another version, and with the same one it has the same.
    decided: String,
    text: Option<String>,
    /// Nobody knows any more what a run has asked.
    lost: bool,
    until: Option<Option<i64>>,
}

impl Expected {
    fn new(kind: &'static str, about: &str, since: i64, decided: String) -> Self {
        Self {
            kind,
            about: about.to_owned(),
            since: Some(since),
            decided,
            text: None,
            lost: false,
            until: None,
        }
    }

    fn id(&self) -> String {
        format!("{}:{}", self.kind, self.about)
    }

    fn class(&self) -> i64 {
        match self.kind {
            "run_asks" | "burst_asks" | "burst_day_limit" | "burst_held" => 1,
            "setup_failed" | "folder_missing" | "day_limit" => 2,
            _ => 3,
        }
    }
}

/// How a run was left that nobody has looked at.
struct Left {
    kind: &'static str,
    /// It was asking something.
    asked: bool,
    seq: i64,
    ts: i64,
}

/// A run after all of its events.
#[derive(Default)]
struct Replayed {
    state: String,
    reason: Option<String>,
    began: i64,
    left: Option<Left>,
}

impl Replayed {
    fn next(&mut self, event: &Event, state: &str) {
        let reason = event.data["reason"].as_str().map(str::to_owned);
        if state == self.state {
            // It still is, and only something beside it is another one.
            self.reason = reason;
            return;
        }
        let asked = self.reason.as_deref() == Some("question");
        let left = |kind| {
            Some(Left {
                kind,
                asked,
                seq: event.seq,
                ts: event.ts,
            })
        };
        match state {
            "done" => self.left = left("run_finished"),
            "errored" => self.left = left("run_failed"),
            "ended" | "lost" => {
                let was = self.state.as_str();
                if event.data["by_user"] == true {
                    self.left = None;
                } else if !["done", "errored", "idle", "parked", "ended", "lost"].contains(&was) {
                    self.left = left("run_cut_off");
                }
            }
            _ => self.left = None,
        }
        state.clone_into(&mut self.state);
        self.reason = reason;
        self.began = event.ts;
    }
}

/// Everything that a click can do.
#[derive(Debug, PartialEq)]
struct Before {
    /// The last events, each with its number. The newest is the last one.
    events: Vec<(i64, String)>,
    /// How many requests went to a provider.
    sent: usize,
    /// Which commands ran in each place.
    ran: Vec<Vec<String>>,
    /// What is stored of what was put off.
    later: Vec<Vec<String>>,
}

struct World {
    dice: Dice,
    desk: Desk,
    /// Sessions in the room's project. In the last one there is no key.
    sessions: Vec<String>,
    runs: Vec<Run>,
    places: Vec<Place>,
    requests: Vec<Request>,
    events: Vec<Event>,
    /// What the clock of the inbox says.
    time: i64,
    /// What was put off: what was decided on then, since when and until when.
    later: BTreeMap<String, (String, i64, Option<i64>)>,
    /// The version of each item for each thing that was decided on.
    versions: BTreeMap<(String, String), String>,
    /// Everything that was ever on the screen.
    shown: Vec<Value>,
    /// The two limits, and how often that of the day was another one.
    limits: (Value, Value, u32),
    /// Makes names.
    made: u32,
    did: BTreeMap<&'static str, u32>,
}

const STATES: [&str; 11] = [
    "starting",
    "idle",
    "working",
    "needs_you",
    "done",
    "working_background",
    "errored",
    "unknown",
    "parked",
    "ended",
    "lost",
];

impl World {
    fn new(seed: u64) -> Self {
        let mut desk = Desk::new();
        let (ana, ben) = (desk.room.agents[0].clone(), desk.room.agents[1].clone());
        let keyless = desk.keyless.clone();
        let sessions = vec![
            desk.session(&[&ana, &ben]),
            desk.session(&[&ben]),
            desk.session(&[&keyless]),
        ];
        let time = now();
        desk.app().at(Some(time));
        let mut world = Self {
            // Not one of the numbers with which it stands still.
            dice: Dice(seed.wrapping_mul(0x9E37_79B9_7F4A_7C15) | 1),
            desk,
            sessions,
            runs: Vec::new(),
            places: Vec::new(),
            requests: Vec::new(),
            events: Vec::new(),
            time,
            later: BTreeMap::new(),
            versions: BTreeMap::new(),
            shown: Vec::new(),
            limits: (json!("off"), json!("off"), 0),
            made: 0,
            did: BTreeMap::new(),
        };
        world.new_place();
        world.new_place();
        world.compare();
        world
    }

    fn app(&mut self) -> &mut delivery::Follower {
        self.desk.app()
    }

    fn name(&mut self, what: &str) -> String {
        self.made += 1;
        format!("{what}{}", self.made)
    }

    // The second calculation --------------------------------------------------

    /// Read what has happened since. Returns the number of the last event.
    fn read_on(&mut self) -> i64 {
        let last = self.events.last().map_or(0, |it| it.seq);
        let sql = format!(
            "SELECT seq, ts, kind, entity_id, coalesce(json_extract(payload, '$.data'), '{{}}')
             FROM events WHERE seq > {last} ORDER BY seq"
        );
        for row in self.app().query(&sql) {
            let [seq, ts, kind, about, data] = row.try_into().expect("five");
            self.events.push(Event {
                seq: seq.parse().expect("a number"),
                ts: ts.parse().expect("a number"),
                kind,
                about,
                data: serde_json::from_str(&data).expect("JSON"),
            });
        }
        self.events.last().map_or(0, |it| it.seq)
    }

    fn runs_now(&self) -> HashMap<String, Replayed> {
        let mut runs: HashMap<String, Replayed> = HashMap::new();
        for event in &self.events {
            let Some(what) = event.kind.strip_prefix("coding_run.") else {
                continue;
            };
            let run = runs.entry(event.about.clone()).or_default();
            if what == "seen" {
                run.left = None;
            } else if STATES.contains(&what) {
                run.next(event, what);
            }
        }
        runs
    }

    /// The burst that waits in each session, with the event that says so.
    fn held(&self) -> BTreeMap<String, &Event> {
        let mut held = BTreeMap::new();
        for event in &self.events {
            match event.kind.as_str() {
                "burst.waiting" => {
                    held.insert(event.about.clone(), event);
                }
                "burst.continued" | "burst.stopping" | "burst.finished" | "burst.stopped"
                | "burst.interrupted" => {
                    held.remove(&event.about);
                }
                _ => {}
            }
        }
        held
    }

    /// For each workspace the event with which its setup failed or its folder
    /// was gone, and which of the two.
    fn broken(&self) -> HashMap<String, (&'static str, &Event)> {
        let mut failed: HashMap<&str, &Event> = HashMap::new();
        let mut gone: HashMap<&str, &Event> = HashMap::new();
        for event in &self.events {
            let about = event.about.as_str();
            match event.kind.as_str() {
                "workspace.setup_failed" => _ = failed.insert(about, event),
                "workspace.setup_started" | "workspace.ready" => _ = failed.remove(about),
                "workspace.missing" => _ = gone.insert(about, event),
                "workspace.returned" => _ = gone.remove(about),
                _ => {}
            }
        }
        let failed = failed
            .into_iter()
            .map(|(id, it)| (id, ("setup_failed", it)));
        let gone = gone
            .into_iter()
            .map(|(id, it)| (id, ("folder_missing", it)));
        // The second one covers the first.
        let all = failed.chain(gone);
        all.map(|(id, it)| (id.to_owned(), it)).collect()
    }

    fn is_closed(&self, project: &str) -> bool {
        let kinds = ["project.closed", "project.reopened"];
        let mut events = self.events.iter();
        let last = events.rfind(|it| it.about == project && kinds.contains(&&*it.kind));
        last.is_some_and(|it| it.kind == "project.closed")
    }

    fn expected(&mut self) -> Vec<Expected> {
        self.read_on();
        let mut all = Vec::new();
        for (id, run) in self.runs_now() {
            let known = self.runs.iter().find(|it| it.id == id);
            if run.state == "needs_you" && run.reason.as_deref() == Some("question") {
                let known = known.expect("this test has started it");
                let tool = known.tool.as_ref().expect("it goes on");
                let decided = format!("{} asks {}", tool.terminal, known.asked);
                let mut asks = Expected::new("run_asks", &id, run.began, decided);
                asks.text = Some(known.words.clone());
                all.push(asks);
            }
            if let Some(left) = run.left {
                let decided = format!("left {}", left.seq);
                let mut item = Expected::new(left.kind, &id, left.ts, decided);
                item.lost = left.kind == "run_cut_off" && left.asked;
                all.push(item);
            }
        }
        let mut for_today = false;
        for (id, event) in self.held() {
            let kind = match event.data["code"].as_str() {
                Some("ask_to_continue") => "burst_asks",
                Some("daily_stop") => "burst_day_limit",
                _ => "burst_held",
            };
            for_today |= kind == "burst_day_limit";
            all.push(Expected::new(
                kind,
                &id,
                event.ts,
                format!("question {}", event.seq),
            ));
        }
        let broken = self.broken().into_iter();
        let broken = broken.map(|(id, (kind, event))| (id, kind, event.ts, event.seq));
        for (id, kind, ts, seq) in broken.collect::<Vec<_>>() {
            let places = self.places.iter();
            let mut its = places.filter(|it| it.project["workspace"]["id"] == *id);
            let place = its.next().expect("this test has made it");
            if self.is_closed(&workspace::id(&place.project)) {
                continue;
            }
            let repository = json!({"id": place.repository});
            let mut decided = format!("event {seq}");
            if kind == "setup_failed" {
                let now = self.app().value("repository.get", repository);
                decided += &format!(" {} {}", now["setup_command_id"], now["copy_files"]);
            }
            all.push(Expected::new(kind, &id, ts, decided));
        }
        all.extend(self.day_limit(for_today));
        all.extend(self.suggestions());
        for request in self.requests.iter().filter(|it| !it.used) {
            if request.expires > self.time {
                let decided = request.id.clone();
                all.push(Expected::new("request", &request.id, request.made, decided));
            }
        }
        for item in &mut all {
            let later = self.later.get(&item.id());
            let hides = later.filter(|(decided, since, until)| {
                let over = until.is_some_and(|until| until <= self.time);
                *decided == item.decided && *since <= self.time && !over
            });
            item.until = hides.map(|(_, _, until)| *until);
        }
        all
    }

    fn day_limit(&mut self, for_today: bool) -> Option<Expected> {
        let limit = self.limits.1.as_u64()?;
        let spent = self.app().call("usage.today", json!({}))["spent_micro_usd"].as_u64()?;
        if for_today || spent == 0 || spent < limit {
            return None;
        }
        let mut events = self.events.iter();
        let day = events.rfind(|it| it.kind == "spend.day_started");
        let day = day.map(|it| it.seq);
        let decided = format!("day {day:?}, limit {}", self.limits.2);
        let mut item = Expected::new("day_limit", "", 0, decided);
        item.since = None;
        Some(item)
    }

    fn suggestions(&mut self) -> Vec<Expected> {
        let project = self.desk.room.project.clone();
        let plans = format!("SELECT id, plan_session_id FROM task WHERE project_id = '{project}'");
        let plans: HashMap<String, String> = self
            .app()
            .query(&plans)
            .into_iter()
            .map(|row| (row[0].clone(), row[1].clone()))
            .collect();
        let list = tasks::Plan::list(self.app(), &project)["suggestions"].clone();
        let waits: BTreeSet<String> = list.as_array().expect("a list").iter().map(id).collect();
        let mut found: BTreeMap<&str, (Option<i64>, i64)> = BTreeMap::new();
        for event in self.events.iter().filter(|it| it.kind == "task.suggested") {
            let plan = found.entry(&plans[&event.about]).or_default();
            plan.1 = event.seq;
            if waits.contains(&event.about) {
                plan.0.get_or_insert(event.ts);
            }
        }
        let found = found.into_iter();
        let found = found.filter_map(|(plan, (since, last))| Some((plan, since?, last)));
        let item = |(plan, since, last): (&str, i64, i64)| {
            Expected::new("tasks_suggested", plan, since, format!("last {last}"))
        };
        found.map(item).collect()
    }

    // Comparing ---------------------------------------------------------------

    /// Wait until both lists say the same, and return that of the engine.
    fn compare(&mut self) -> Value {
        let mut why;
        let started = Instant::now();
        loop {
            let expected = self.expected();
            let inbox = self.app().inbox();
            match self.differs(expected, &inbox) {
                None => {
                    self.read_by_a_tool(&inbox);
                    return inbox;
                }
                Some(because) => why = because,
            }
            assert!(started.elapsed() < PATIENCE, "{why}\n{:?}", self.did);
            thread::sleep(Duration::from_millis(10));
        }
    }

    /// Why the two are not the same.
    fn differs(&mut self, mut expected: Vec<Expected>, inbox: &Value) -> Option<String> {
        let shown = all_of(inbox);
        for item in &mut expected {
            let same = shown.iter().find(|it| it["id"] == item.id());
            let Some(same) = same else {
                return Some(format!("not there: {item:?}"));
            };
            let since = *item.since.get_or_insert(same["since"].as_i64()?);
            if same["since"] != since {
                return Some(format!("another time: {item:?} {same}"));
            }
            if item.lost != same["note"].is_string() && same["kind"] != "setup_failed" {
                return Some(format!("whether it was asking: {item:?} {same}"));
            }
            let text = same["detail"]["question"]["question"]["text"].as_str();
            if item.text.as_deref() != text {
                return Some(format!("another question: {item:?} {same}"));
            }
        }
        let order = |kind: &str| InboxKind::ALL.iter().position(|it| it.as_str() == kind);
        expected.sort_by_key(|it| {
            let place = (it.class(), it.since, order(it.kind), it.about.clone());
            (it.until.is_some(), place)
        });
        let ids = |of: Vec<Value>| -> Vec<String> { of.iter().map(id).collect() };
        let expected_ids: Vec<_> = expected.iter().map(Expected::id).collect();
        if expected_ids != ids(shown.clone()) {
            return Some(format!("{expected_ids:?}\n{:?}", ids(shown)));
        }
        for (item, shown) in expected.iter().zip(&shown) {
            let until = item.until.map(|it| json!(it));
            let its = &shown["later"];
            let same = match &until {
                None => its.is_null(),
                Some(until) => !its.is_null() && its["until"] == *until,
            };
            if !same || shown["class"] != item.class() {
                return Some(format!("{item:?} {shown}"));
            }
            let version = shown["version"].as_str().expect("a text").to_owned();
            let key = (item.id(), item.decided.clone());
            let known = self.versions.get(&key);
            let is_new = known.is_none();
            if known.is_some_and(|it| *it != version) {
                return Some(format!(
                    "a new version of the same: {item:?} {known:?} {shown}"
                ));
            }
            let mut others = self.versions.iter().filter(|(of, _)| of.0 == key.0);
            if is_new && others.any(|(_, it)| *it == version) {
                return Some(format!("the version of another one: {item:?} {shown}"));
            }
            if is_new {
                self.versions.insert(key, version);
            }
        }
        // Later on somebody still has them on a screen.
        for item in shown {
            let same = |it: &&Value| (&it["id"], &it["version"]) == (&item["id"], &item["version"]);
            if !self.shown.iter().any(|it| same(&it)) {
                self.shown.push(item);
            }
        }
        None
    }

    /// What tools get is the same list, and the tabs know the same.
    fn read_by_a_tool(&mut self, inbox: &Value) {
        let list = self.app().got("inbox.list", json!({}));
        let items = all_of(inbox);
        let rows = list["rows"].as_array().expect("a list");
        assert_eq!(rows.len(), items.len());
        for (row, item) in rows.iter().zip(&items) {
            for (name, value) in row.as_object().expect("an object") {
                assert_eq!(*value, item[name], "{name}");
            }
        }
        assert_eq!(list["count"], inbox["count"]);
        assert_eq!(self.desk.tabs_that_wait(), self.desk.stopped());
        for item in items {
            let answers = item["answers"].as_array().expect("a list").iter();
            let answers: Vec<_> = answers.map(|it| it["answer"].as_str()).collect();
            let expected = match item["kind"].as_str().expect("a kind") {
                "burst_asks" | "burst_day_limit" => vec![Some("go_on"), Some("stop")],
                "setup_failed" => vec![Some("run_setup_again")],
                _ => vec![],
            };
            assert_eq!(answers, expected);
        }
    }

    // What happens ------------------------------------------------------------

    /// Until the agents of a burst have come to something, after this event.
    fn until_burst(&mut self, session: &str, after: i64) -> String {
        let ends = [
            "burst.waiting",
            "burst.finished",
            "burst.stopped",
            "burst.interrupted",
        ];
        wait_for("the agents", || {
            self.read_on();
            let new = self.events.iter().filter(|it| it.seq > after);
            let mut its = new.filter(|it| it.data["session_id"] == *session);
            let end = its.find(|it| ends.contains(&it.kind.as_str()))?;
            Some(match end.data["code"].as_str() {
                Some(code) => code.to_owned(),
                None => end.kind.clone(),
            })
        })
    }

    fn set_limits(&mut self, ask: Value, day: Value) {
        self.app().limits(ask.clone(), day.clone());
        let another = u32::from(day != self.limits.1);
        self.limits = (ask, day, self.limits.2 + another);
    }

    fn script(&mut self) {
        let mut replies = Vec::new();
        for _ in 0..2 {
            let title = self.name("Plant beans ");
            replies.push(match self.dice.roll(3) {
                0 => with_list(&[&line(&title)]),
                _ => title,
            });
        }
        let replies: Vec<_> = replies.iter().map(String::as_str).collect();
        self.app().replies(&replies);
    }

    fn say(&mut self) {
        let held: Vec<_> = self
            .held()
            .values()
            .map(|it| it.data["session_id"].clone())
            .collect();
        let free = self.sessions.iter().filter(|it| !held.contains(&json!(it)));
        let free: Vec<String> = free.cloned().collect();
        let Some(session) = self.dice.one_of(&free).cloned() else {
            return;
        };
        self.script();
        let after = self.read_on();
        let text = match session == self.sessions[0] {
            true => "@ana @ben Go on.",
            false => "Go on.",
        };
        self.app().say(&session, text);
        self.until_burst(&session, after);
    }

    fn change_limits(&mut self) {
        let asks = [json!("off"), json!(0), json!(0)];
        let days = [
            json!("off"),
            json!("off"),
            json!(1),
            json!(9_000_000),
            json!(12),
        ];
        let ask = self.dice.one_of(&asks).expect("one").clone();
        let day = self.dice.one_of(&days).expect("one").clone();
        self.set_limits(ask, day);
    }

    /// The buttons of the chat.
    fn answer_in_the_chat(&mut self) {
        let held = self.held().into_iter();
        let held = held.map(|(id, it)| (id, it.seq, it.data["session_id"].clone()));
        let held: Vec<_> = held.collect();
        let Some((burst, question, session)) = self.dice.one_of(&held).cloned() else {
            return;
        };
        self.script();
        let after = self.read_on();
        match self.dice.roll(2) {
            0 => self.app().value("burst.stop", json!({"id": burst})),
            _ => {
                let params = json!({"id": burst, "question": question});
                self.app().value("burst.continue", params)
            }
        };
        self.until_burst(session.as_str().expect("an id"), after);
    }

    fn use_a_run(&mut self) {
        let alive: Vec<_> = self.runs.iter().filter(|it| it.tool.is_some()).collect();
        if alive.len() < 2 || (alive.len() < 4 && self.dice.roll(6) == 0) {
            let name = self.name("run");
            let (id, tool) = self.desk.shop.start(&mut self.desk.yard, &name);
            self.desk.yard.until(&id, "idle");
            self.runs.push(Run {
                id,
                tool: Some(tool),
                asked: 0,
                words: String::new(),
            });
            return;
        }
        let alive: Vec<_> = (0..self.runs.len())
            .filter(|at| self.runs[*at].tool.is_some())
            .collect();
        let at = *self.dice.one_of(&alive).expect("one");
        let words = match self.dice.roll(2) {
            0 => "make all".to_owned(),
            _ => self.name("make "),
        };
        let what = self.dice.roll(9);
        let run = &mut self.runs[at];
        let tool = run.tool.as_mut().expect("it goes on");
        let state = match what {
            0 | 1 => {
                tool.prompted();
                "working"
            }
            2..=4 => {
                tool.prompted();
                // Two questions can say the same.
                tool.asks(&words);
                (run.asked, run.words) = (run.asked + 1, words);
                "needs_you"
            }
            5 | 6 => {
                tool.prompted();
                tool.done();
                "done"
            }
            7 => {
                tool.prompted();
                tool.fire("StopFailure", json!({"error": "rate_limit"}));
                "errored"
            }
            _ => {
                tool.order(json!({"exit": 0}));
                "ended"
            }
        };
        let id = run.id.clone();
        self.desk.yard.until(&id, state);
        if state == "ended" {
            self.runs[at].tool = None;
        }
    }

    fn look_at_a_run(&mut self) {
        let runs: Vec<_> = self.runs.iter().map(|it| it.id.clone()).collect();
        if let Some(run) = self.dice.one_of(&runs) {
            self.app().call("coding_run.seen", json!({"id": run}));
            // What is done has nothing to do from then on.
            wait_for("a run that was looked at", || {
                let now = self.desk.yard.get(run);
                (now["state"] != "done").then_some(())
            });
        }
    }

    /// Text that says which one it is when it runs, and that fails or not.
    fn command(&mut self) -> String {
        let name = self.name("");
        let end = self.dice.one_of(&["exit 3", "exit 4", "exit 5", "true"]);
        format!("echo {name} >>ran; {}", end.expect("one"))
    }

    fn new_place(&mut self) {
        let name = self.name("place");
        let command = format!("echo {name} >>ran; exit 9");
        let (project, repository) = self.desk.setup_failed(&name, &command);
        let away = self.desk.scene().real.join(format!("{name}-away"));
        self.places.push(Place {
            project,
            repository,
            away,
        });
    }

    fn change_a_setup(&mut self) {
        let at = self.dice.roll(self.places.len());
        let command = (self.dice.roll(6) > 0).then(|| self.command());
        let repository = self.places[at].repository.clone();
        let scene = self.desk.scene();
        scene.set_setup(&repository, command.as_deref(), &[]);
    }

    /// The button on the page of a project, which has another command in front of
    /// it now and then.
    fn retry_in_the_project(&mut self) {
        let failed: Vec<_> = (0..self.places.len())
            .filter(|at| {
                let workspace = id(&self.places[*at].project["workspace"]);
                let broken = self.broken();
                broken
                    .get(&workspace)
                    .is_some_and(|it| it.0 == "setup_failed")
            })
            .filter(|at| !self.is_closed(&id(&self.places[*at].project)))
            .collect();
        let Some(at) = self.dice.one_of(&failed).copied() else {
            if self.places.len() < 5 {
                self.new_place();
            }
            return;
        };
        let project = self.places[at].project.clone();
        let mut params = self.desk.scene().retry(&project);
        let before = self.places[at].ran();
        if self.dice.roll(3) == 0 {
            params["setup_command_id"] = json!("01J00000000000000000000000");
            let code = self.app().code("workspace.setup_retry", params);
            assert_eq!(code, "item_stale");
            assert_eq!(self.places[at].ran(), before);
            return;
        }
        let ran = usize::from(!params["setup_command_id"].is_null());
        self.app().call("workspace.setup_retry", params);
        self.desk.scene().settled(&id(&project));
        assert_eq!(self.places[at].ran().len(), before.len() + ran);
    }

    /// Take a folder away, or put it back.
    fn move_a_folder(&mut self) {
        let at = self.dice.roll(self.places.len());
        let place = &self.places[at];
        let (folder, away) = (path(&place.project), &place.away);
        let (from, to) = match away.exists() {
            true => (away, &folder),
            false => (&folder, away),
        };
        fs::rename(from, to).expect("renames");
        self.app().call("workspace.check", json!({}));
    }

    fn close_or_open(&mut self) {
        let at = self.dice.roll(self.places.len());
        let project = id(&self.places[at].project);
        let method = match self.is_closed(&project) {
            true => "project.reopen",
            false => "project.close",
        };
        // One that is not there cannot always be. The events say whether it was.
        self.app().ask(method, json!({"id": project}));
        self.app().call("workspace.check", json!({}));
    }

    fn sort_a_task(&mut self) {
        let project = self.desk.room.project.clone();
        let list = tasks::Plan::list(self.app(), &project)["suggestions"].clone();
        let list = list.as_array().expect("a list");
        let Some(task) = self.dice.one_of(list) else {
            return;
        };
        match self.dice.roll(2) {
            0 => _ = tasks::Plan::accept(self.app(), task).expect("accepts"),
            _ => {
                let params = json!({"task_id": task["id"], "revision": task["revision"]});
                self.app().value("tasks.drop", params);
            }
        }
    }

    fn ask_or_answer_a_request(&mut self) {
        let open: Vec<_> = (0..self.requests.len())
            .filter(|at| !self.requests[*at].used && self.requests[*at].expires > self.time)
            .collect();
        if let Some(at) = self.dice.one_of(&open).copied()
            && self.dice.roll(2) == 0
        {
            let request = &mut self.requests[at];
            request.used = true;
            let request = json!(request.id);
            self.app().call("test.request_used", request);
            return;
        }
        let from = [Some("Some editor"), None][self.dice.roll(2)];
        let expires = self.time + 10 * MINUTE;
        let made = json!({
            "session": null, "from": from, "paired": true, "text": "Change the limit",
            "expires_at": expires,
        });
        let made = self.app().call("test.request", made);
        self.read_on();
        let last = self.events.iter().rfind(|it| it.kind == "test.asked");
        let last = last.expect("one").ts;
        self.requests.push(Request {
            id: made.as_str().expect("an id").to_owned(),
            made: last,
            expires,
            used: false,
        });
    }

    fn let_time_pass(&mut self) {
        let most = [2 * MINUTE, 60 * MINUTE, 2 * DAY][self.dice.roll(3)];
        let most = usize::try_from(most).expect("fits");
        self.time += i64::try_from(self.dice.roll(most)).expect("fits") + 1;
        let time = Some(self.time);
        self.app().at(time);
    }

    fn restart(mut self) -> Self {
        let killed = self.dice.roll(2) == 0;
        for run in &mut self.runs {
            run.tool = None;
        }
        self.desk.yard = self.desk.yard.next_engine(killed);
        // The keys of these engines are in memory only.
        let key = json!({"provider": "openai", "key": "fake-key"});
        self.app().call("secrets.set", key);
        let time = Some(self.time);
        self.app().at(time);
        self
    }

    // Clicking ----------------------------------------------------------------

    /// Something that must not change when a click does nothing.
    fn all_of_it(&mut self) -> Before {
        let ran = self.places.iter().map(Place::ran).collect();
        let later =
            "SELECT kind, about, version, put_off_ts, until_ts FROM inbox_later ORDER BY 1, 2";
        let later = self.app().query(later);
        self.read_on();
        // Runs go on by themselves meanwhile, and a terminal says a moment later
        // than its run that the program has ended.
        let by_itself = ["coding_run.", "terminal."];
        let events = self.events.iter().rev();
        let events = events.filter(|it| !by_itself.iter().any(|of| it.kind.starts_with(of)));
        let events = events.take(5).map(|it| (it.seq, it.kind.clone()));
        let mut events: Vec<_> = events.collect();
        events.reverse();
        Before {
            events,
            sent: self.app().requests("openai").len(),
            ran,
            later,
        }
    }

    /// Click on something that was on a screen some time.
    fn click(&mut self, inbox: &Value, item: &Value) {
        let all = all_of(inbox);
        let is_there = all
            .iter()
            .any(|it| (&it["id"], &it["version"]) == (&item["id"], &item["version"]));
        let answers = ["go_on", "stop", "run_setup_again"];
        let what = self.dice.roll(6);
        match what {
            0..=2 => {
                let offered = item["answers"].as_array().expect("a list");
                // More often one that there is.
                let answer = match self.dice.roll(3) {
                    0 => None,
                    _ => self
                        .dice
                        .one_of(offered)
                        .and_then(|it| it["answer"].as_str()),
                };
                let answer = answer.unwrap_or(answers[self.dice.roll(3)]);
                let offered = offered.iter().any(|it| it["answer"] == answer);
                self.answer(item, answer, (is_there, offered));
            }
            3 | 4 => self.put_off(item, is_there),
            _ => self.take_back(item, is_there),
        }
    }

    fn answer(&mut self, item: &Value, answer: &str, (is_there, offered): (bool, bool)) {
        self.script();
        let before = self.all_of_it();
        let done = self.app().click(item, answer);
        if !is_there || !offered {
            let code = if is_there {
                "not_answered_here"
            } else {
                "item_stale"
            };
            assert_eq!(done, Err(code.to_owned()), "{answer} {item}");
            assert_eq!(self.all_of_it(), before, "{answer} {item}");
            *self.did.entry("refused answers").or_default() += 1;
            return;
        }
        done.unwrap_or_else(|code| panic!("{code}: {answer} {item}"));
        *self.did.entry("answers that counted").or_default() += 1;
        self.follow(item, answer, &before);
    }

    /// What an answer that counted has to do, and nothing else.
    fn follow(&mut self, item: &Value, answer: &str, before: &Before) {
        if answer == "run_setup_again" {
            let workspace = &item["about"]["workspace_id"];
            let mut places = self.places.iter();
            let at = places.position(|it| it.project["workspace"]["id"] == *workspace);
            let at = at.expect("this test has made it");
            let project = id(&self.places[at].project);
            self.desk.scene().settled(&project);
            let mut expected = before.ran[at].clone();
            if let Some(command) = item["detail"]["setup"]["command"].as_str() {
                let its = command.split(' ').nth(1).expect("its name");
                expected.push(its.to_owned());
            }
            assert_eq!(self.places[at].ran(), expected, "exactly this one");
            assert_eq!(self.app().requests("openai").len(), before.sent);
            return;
        }
        let session = item["about"]["session_id"].as_str().expect("an id");
        let last = before.events.last().expect("there are some").0;
        let came_to = self.until_burst(session, last);
        let sent = self.app().requests("openai").len() - before.sent;
        if answer == "stop" {
            assert_eq!((came_to.as_str(), sent), ("burst.stopped", 0));
        } else if item["kind"] == "burst_asks" && self.limits.0 == 0 {
            // The day can be over its limit by now, or a key is not there. A yes
            // lifts neither.
            let held = ["daily_stop", "no_key"].contains(&came_to.as_str());
            let is_one = sent == 1 || (sent == 0 && held);
            assert!(is_one, "a yes is for one reply: {sent}, {came_to}");
        }
    }

    fn put_off(&mut self, item: &Value, is_there: bool) {
        let days = i64::try_from(self.dice.roll(7)).expect("fits");
        let until = match self.dice.roll(8) {
            0 | 1 => None,
            2 => Some(self.time),
            3 => Some(self.time + 7 * DAY + 1),
            4 => Some(self.time + 7 * DAY),
            _ => Some(self.time + days * DAY + MINUTE),
        };
        let changes = item["can_wait"] == "time_or_change";
        let refused = match until {
            _ if !is_there => Some("item_stale"),
            _ if item["can_wait"].is_null() => Some("cannot_wait"),
            None if !changes => Some("later_needs_a_time"),
            Some(until) if until <= self.time => Some("later_is_over"),
            Some(until) if until > self.time + 7 * DAY => Some("later_is_too_far"),
            _ => None,
        };
        let before = self.all_of_it();
        let done = self.app().later(item, until);
        let Some(refused) = refused else {
            done.unwrap_or_else(|code| panic!("{code}: {until:?} {item}"));
            let decided = self.decided(item);
            self.later.insert(id(item), (decided, self.time, until));
            self.only_later_changed(before);
            *self.did.entry("put off").or_default() += 1;
            return;
        };
        assert_eq!(done, Err(refused.to_owned()), "{until:?} {item}");
        assert_eq!(self.all_of_it(), before);
    }

    fn take_back(&mut self, item: &Value, is_there: bool) {
        let before = self.all_of_it();
        let done = self.app().unlater(item);
        if is_there {
            done.unwrap_or_else(|code| panic!("{code}: {item}"));
            self.later.remove(&id(item));
            self.only_later_changed(before);
        } else {
            assert_eq!(done, Err("item_stale".to_owned()), "{item}");
            assert_eq!(self.all_of_it(), before);
        }
    }

    /// No event says it either.
    fn only_later_changed(&mut self, before: Before) {
        let after = self.all_of_it();
        let later = after.later.clone();
        assert_eq!(after, Before { later, ..before });
    }

    /// What was decided on in this version, in the words of this test.
    fn decided(&self, item: &Value) -> String {
        let mut all = self.versions.iter();
        let found =
            all.find(|((of, _), version)| item["id"] == **of && item["version"] == **version);
        found.expect("was compared").0.1.clone()
    }

    /// Two windows answer the same item at the same moment.
    fn click_twice(&mut self, inbox: &Value) {
        let items = inbox["items"].as_array().expect("a list").iter();
        let items = items.filter(|it| it["answers"] != json!([]));
        let items: Vec<_> = items.cloned().collect();
        let Some(item) = self.dice.one_of(&items).cloned() else {
            return;
        };
        self.script();
        let offered = item["answers"].as_array().expect("a list");
        let offered: Vec<_> = offered.iter().map(|it| it["answer"].clone()).collect();
        let both = [0, 1].map(|_| self.dice.one_of(&offered).expect("one").clone());
        let before = self.all_of_it();
        let mut other = another_window(&self.desk.yard.scene.engine);
        let params = |answer: &Value| json!({"id": item["id"], "version": item["version"], "answer": answer});
        let first = self.app().send("inbox.answer", params(&both[0]));
        let second = other.send("inbox.answer", params(&both[1]));
        let answers = [self.app().answer(first), other.answer(second)];
        let done: Vec<_> = (0..2)
            .filter(|at| answers[*at]["error"].is_null())
            .collect();
        assert_eq!(done.len(), 1, "{answers:?}");
        let refused = &answers[1 - done[0]]["error"]["code"];
        assert_eq!(refused, "item_stale");
        let answer = both[done[0]].as_str().expect("a text").to_owned();
        self.follow(&item, &answer, &before);
    }

    fn step(mut self) -> Self {
        let inbox = self.compare();
        let steps: [(&'static str, usize); 16] = [
            ("say something", 5),
            ("change limits", 4),
            ("answer in the chat", 1),
            ("use a run", 8),
            ("look at a run", 2),
            ("change a setup", 2),
            ("retry in the project", 1),
            ("move a folder", 2),
            ("close or open a project", 2),
            ("sort a task", 2),
            ("a request", 2),
            ("let time pass", 3),
            ("start the engine again", 1),
            ("click on what is there", 9),
            ("click on what was there", 5),
            ("click in two windows", 2),
        ];
        let mut at = self.dice.roll(steps.iter().map(|it| it.1).sum());
        let step = steps.iter().find(|(_, weight)| {
            let is_it = at < *weight;
            at = at.saturating_sub(*weight);
            is_it
        });
        let step = step.expect("one of them").0;
        // Only seen when something went wrong.
        println!("after event {}: {step}", self.read_on());
        *self.did.entry(step).or_default() += 1;
        match step {
            "say something" => self.say(),
            "change limits" => self.change_limits(),
            "answer in the chat" => self.answer_in_the_chat(),
            "use a run" => self.use_a_run(),
            "look at a run" => self.look_at_a_run(),
            "change a setup" => self.change_a_setup(),
            "retry in the project" => self.retry_in_the_project(),
            "move a folder" => self.move_a_folder(),
            "close or open a project" => self.close_or_open(),
            "sort a task" => self.sort_a_task(),
            "a request" => self.ask_or_answer_a_request(),
            "let time pass" => self.let_time_pass(),
            "start the engine again" => return self.restart(),
            "click in two windows" => self.click_twice(&inbox),
            _ => {
                let there = all_of(&inbox);
                // As it was before something of it has changed. Most of the others
                // are gone.
                let old = self.shown.iter().filter(|old| {
                    let mut there = there.iter();
                    there.any(|it| it["id"] == old["id"] && it["version"] != old["version"])
                });
                let old: Vec<_> = old.cloned().collect();
                let from = match step {
                    "click on what is there" => &there,
                    _ if self.dice.roll(3) > 0 && !old.is_empty() => &old,
                    _ => &self.shown,
                };
                if let Some(item) = self.dice.one_of(from).cloned() {
                    self.click(&inbox, &item);
                }
            }
        }
        self
    }
}

/// What waits and then what is put off.
fn all_of(inbox: &Value) -> Vec<Value> {
    let part = |name: &str| inbox[name].as_array().expect("a list").clone();
    [part("items"), part("later")].concat()
}

fn number(name: &str, or: u64) -> u64 {
    let text = std::env::var(name).ok();
    text.map_or(or, |text| text.parse().expect("a number"))
}

/// After every step both lists are the same, and no click did more or something
/// else than was on the screen.
#[test]
fn inbox_random_days() {
    // With this one there is something of each kind.
    let seed = number("GOOBER_ATTACK_SEED", 24);
    let steps = number("GOOBER_ATTACK_STEPS", 120);
    println!("seed {seed}, {steps} steps");
    let mut world = World::new(seed);
    for _ in 0..steps {
        world = world.step();
    }
    world.compare();
    assert_eq!(world.app().call("test.rebuild", json!({})), true);
    world.compare();
    let kinds: BTreeSet<_> = world.shown.iter().map(|it| it["kind"].as_str()).collect();
    println!(
        "{} items of {} kinds: {:?}",
        world.shown.len(),
        kinds.len(),
        world.did
    );
}
