//! What waits for the user, on which tab, and what nobody can tell.

mod agents;
mod chat;
mod common;
mod delivery;
mod layout;
mod projws;
mod workspace;

use std::collections::BTreeMap;

use agents::Yard;
use chat::Talk;
use layout::{Arrange, Shop, session, split, stack, tab};
use nix::sys::signal::{Signal, kill};
use nix::unistd::Pid;
use serde_json::{Value, json};
use workspace::{App, Canary, id};

fn marks(yard: &mut Yard, project: &str) -> Value {
    let params = json!({"project_id": project});
    yard.scene.app.call("work_layout.marks", params)
}

/// Every tab with something to say, as `kind id`, with where it is and what.
fn said(marks: &Value) -> BTreeMap<String, (Value, Value)> {
    let mut said = BTreeMap::new();
    for place in marks.as_array().expect("a list") {
        for tab in place["tabs"].as_array().expect("a list") {
            let text = |field: &str| tab[field].as_str().expect("a text");
            let name = format!("{} {}", text("kind"), text("ref"));
            let mark = match (&tab["waiting"], &tab["unsure"]) {
                (Value::Null, unsure) => json!({"unsure": unsure["why"]}),
                (waiting, Value::Null) => {
                    assert!(waiting["since"].as_i64().expect("a time") > 0);
                    json!({"waiting": waiting["why"]})
                }
                both => panic!("either or: {both:?}"),
            };
            let there = said.insert(name, (place["place"].clone(), mark));
            assert_eq!(there, None, "a tab is told of once");
        }
    }
    said
}

#[test]
fn waiting_per_tab() {
    let mut yard = Yard::new();
    let shop = Shop::new(&mut yard);
    let project = shop.project.clone();
    let words = Canary::new();

    // Two chats in which the next agent needs a yes, one of them in a thread.
    let app = &mut yard.scene.app;
    let room = app.room(&["ana", "ben"]);
    let agents = json!({"project_id": project, "agents": room.agents});
    let [in_chat, in_thread] = [(); 2].map(|()| {
        let made = app.value("session.create", agents.clone());
        id(&made)
    });
    app.no_limits();
    app.subscribe(0);
    let first = app.talk(&in_thread, None, "@ana Hello.", &["Hello to you."]);
    let thread = app.fork(&in_thread, None, &first[0]);
    let quiet = app.fork(&in_thread, None, &first[0]);
    app.limits(json!(0), json!("off"));
    app.say(&in_chat, &format!("@ana @ben {}", words.0));
    app.until("burst.waiting");
    app.say_in(&in_thread, &thread, &format!("@ana {}", words.0));
    app.until("burst.waiting");

    // Coding tools: one asks, one works, and three do not say what they do.
    let (asks, mut asking) = shop.start(&mut yard, "asks");
    asking.prompted();
    asking.asks(&words.0);
    yard.until(&asks, "needs_you");
    let (works, mut tool) = shop.start(&mut yard, "works");
    tool.prompted();
    yard.until(&works, "working");
    let (stopped, mut tool) = shop.start(&mut yard, "stopped");
    tool.prompted();
    yard.until(&stopped, "working");
    tool.order(json!({"stop": true}));
    yard.until(&stopped, "unknown");
    let stopped_pid = tool.pid();
    // Of one that reports no more, and of one that never does.
    yard.waits(json!({"sign_ms": 400}));
    let (silent, mut tool) = shop.start(&mut yard, "silent");
    tool.prompted();
    yard.until(&silent, "unknown");
    std::fs::write(yard.home().join("quiet"), "").expect("writes");
    yard.waits(json!({"start_ms": 50}));
    let (not_reported, _) = shop.start(&mut yard, "quiet");
    yard.until(&not_reported, "needs_you");

    // A bell, and a program that says what a coding tool says when it asks.
    let app = &mut yard.scene.app;
    let ring = "printf '\\a\\a'; printf '\\033]9;Claude needs your permission\\007'; \
                printf '\\033]0;claude\\007'; echo rang; exec cat";
    let bell = app.program(Some(&project), &["/bin/sh", "-c", ring]);
    app.wait_until_shown(&bell, "rang");

    let (one, two) = (session(&in_chat), session(&in_thread));
    let tabs = [
        tab("session", &*in_chat),
        tab("terminal", &*bell),
        tab("coding_run", &*asks),
        tab("coding_run", &*silent),
    ];
    app.set(&one, stack(&tabs));
    let threads = [tab("thread", &*thread), tab("thread", &*quiet)];
    let runs = [tab("coding_run", &*stopped), tab("coding_run", &*works)];
    app.set(&two, split(stack(&threads), stack(&runs)));

    let marks_now = marks(&mut yard, &project);
    let waiting = |why: &str| json!({ "waiting": why });
    let unsure = |why: &str| json!({ "unsure": why });
    let expected = BTreeMap::from([
        (
            format!("coding_run {asks}"),
            (one.clone(), waiting("run_asks")),
        ),
        (
            format!("thread {thread}"),
            (two.clone(), waiting("burst_asks")),
        ),
        (
            format!("session {in_chat}"),
            (one.clone(), waiting("burst_asks")),
        ),
        (
            format!("coding_run {not_reported}"),
            (Value::Null, unsure("not_reported")),
        ),
        (
            format!("coding_run {silent}"),
            (one.clone(), unsure("silent")),
        ),
        (
            format!("coding_run {stopped}"),
            (two.clone(), unsure("stopped")),
        ),
    ]);
    assert_eq!(said(&marks_now), expected);
    let places = marks_now.as_array().expect("a list");
    let counts = |field: &str| -> BTreeMap<String, u64> {
        let of = |it: &Value| {
            (
                it["place"].to_string(),
                it[field].as_u64().expect("a number"),
            )
        };
        places.iter().map(of).collect()
    };
    let by_place = |all: [u64; 3]| -> BTreeMap<String, u64> {
        let names = [one.to_string(), two.to_string(), "null".to_owned()];
        names.into_iter().zip(all).collect()
    };
    assert_eq!(counts("waiting"), by_place([2, 1, 0]));
    assert_eq!(counts("runs_working"), by_place([0, 1, 0]));
    assert_eq!(counts("terminals_running"), by_place([1, 0, 0]));
    // Nothing of what is asked, or of what the terminal wanted to be called.
    let text = marks_now.to_string();
    assert!(!words.is_in(text.as_bytes()), "{text}");
    assert!(!text.contains("claude") && !text.contains("permission"));

    // An answer takes the mark away, and so does a tool that goes on.
    let since = |marks: &Value| {
        let tabs = places_tabs(marks);
        let tab = tabs.into_iter().find(|it| it["ref"] == *asks);
        tab.expect("waits")["waiting"]["since"].clone()
    };
    assert_eq!(since(&marks(&mut yard, &project)), since(&marks_now));
    let app = &mut yard.scene.app;
    let burst = app.page_in(&in_thread, &thread)["burst"]["id"].clone();
    app.value("burst.stop", json!({"id": burst}));
    asking.fire("PostToolUse", json!({"tool_name": "Bash"}));
    yard.until(&asks, "working");
    kill(Pid::from_raw(stopped_pid), Signal::SIGCONT).expect("signal");
    yard.until(&stopped, "working");
    let left = said(&marks(&mut yard, &project));
    let left: Vec<_> = left.values().map(|(_, mark)| mark.clone()).collect();
    assert_eq!(
        left.iter().filter(|it| !it["waiting"].is_null()).count(),
        1,
        "{left:?}"
    );
    assert!(!left.contains(&unsure("stopped")));

    // Of the other project nothing was said, and it says nothing.
    assert_eq!(marks(&mut yard, &room.project), json!([]));
}

fn places_tabs(marks: &Value) -> Vec<Value> {
    let places = marks.as_array().expect("a list").iter();
    places
        .flat_map(|it| it["tabs"].as_array().expect("a list").clone())
        .collect()
}

/// A run that the engine has no program for has not ended for the user. That it
/// waits is not what anybody can say.
#[test]
fn a_run_without_its_program() {
    let mut yard = Yard::new();
    let shop = Shop::new(&mut yard);
    let row = json!({"kind": "coding_run", "project": shop.project, "path": "/x"});
    let run = yard.scene.add_row(row);
    let said = said(&marks(&mut yard, &shop.project));
    let name = format!("coding_run {}", run.as_str().expect("an id"));
    let expected = (Value::Null, json!({"unsure": "not_live"}));
    assert_eq!(said, BTreeMap::from([(name, expected)]));
}

/// Several agents that wait in one chat are one tab that waits, and everything
/// that waits can be counted.
#[test]
fn as_many_tabs_as_there_are_things() {
    let mut yard = Yard::new();
    let app = &mut yard.scene.app;
    let room = app.room(&["ana", "ben"]);
    app.limits(json!(0), json!("off"));
    app.subscribe(0);
    let second = app.session(&room.project);
    app.say(&room.session, "@ana @ben go");
    app.until("burst.waiting");
    app.say(&second, "@ana @ben go");
    app.until("burst.waiting");
    let marks = marks(&mut yard, &room.project);
    let count: u64 = marks
        .as_array()
        .expect("a list")
        .iter()
        .map(|it| it["waiting"].as_u64().expect("a number"))
        .sum();
    assert_eq!(count, 2);
    let waiting = places_tabs(&marks);
    let waiting = waiting.iter().filter(|it| !it["waiting"].is_null());
    assert_eq!(waiting.count(), 2);
}
