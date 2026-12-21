//! `terminal.screen_ready`: once for each terminal, after `terminal.started`,
//! with its id and nothing else. A client that attaches without waiting for it
//! loses nothing.

mod common;
mod delivery;
mod terminal;

use std::collections::hash_map::RandomState;
use std::hash::BuildHasher;

use delivery::Follower;
use serde_json::{Value, json};
use terminal::{App, MUCH, start};

/// What a follower is pushed until the end of this terminal is written down.
fn until_ended(follower: &mut Follower, id: &str) -> Vec<Value> {
    let mut pushed = Vec::new();
    loop {
        let next = follower.next();
        let ended = next["kind"] == "terminal.exited" && next["entity_id"] == id;
        pushed.push(next);
        if ended {
            return pushed;
        }
    }
}

/// Where in `pushed` the ones of this kind about this terminal are.
fn places(pushed: &[Value], kind: &str, id: &str) -> Vec<usize> {
    let about = |it: &Value| it["entity_id"] == id || it["payload"]["id"] == id;
    let found = pushed.iter().enumerate();
    let found = found.filter(|(_, it)| it["kind"] == kind && about(it));
    found.map(|(at, _)| at).collect()
}

#[test]
fn screen_ready_event() {
    let engine = start();
    let mut follower = Follower::enter(&engine);
    follower.subscribe(0);
    let mut app = App::enter(&engine);
    let word = format!("canary{:016x}", RandomState::new().hash_one("screen"));

    // Attached at once, before anybody has heard that it is ready.
    let script = format!("read line; printf '%s\\n' {word}; exit 3");
    let id = app.spawn(&["sh", "-c", &script]);
    let view = app.attach(&id, MUCH);
    app.input(&id, "\r");
    app.read_to(view, &format!("{word}\r\n"));
    app.read_until(view, |seen| seen.ended);
    let pushed = until_ended(&mut follower, &id);
    let first = pushed.clone();

    let ready = places(&pushed, "terminal.screen_ready", &id);
    assert_eq!(ready.len(), 1, "{pushed:?}");
    let started = places(&pushed, "terminal.started", &id);
    let exited = places(&pushed, "terminal.exited", &id);
    assert!(started[0] < ready[0] && ready[0] < exited[0], "{pushed:?}");
    let message = &pushed[ready[0]];
    assert_eq!(
        *message,
        json!({"push": "live", "kind": "terminal.screen_ready",
        "payload": {"id": id}})
    );

    // Another terminal has one of its own, and closing the first one brings no
    // second one.
    let other = app.spawn(&["sh", "-c", "read line; exit 0"]);
    app.call("terminal.close", json!({"id": id}));
    app.input(&other, "\r");
    let pushed = until_ended(&mut follower, &other);
    assert_eq!(places(&pushed, "terminal.screen_ready", &other).len(), 1);
    assert_eq!(places(&pushed, "terminal.screen_ready", &id).len(), 0);

    // Nothing that anybody was pushed holds what a terminal showed.
    let all = follower.pushed_so_far();
    for message in first.iter().chain(&pushed).chain(&all) {
        assert!(!message.to_string().contains(&word), "{message}");
    }
}
