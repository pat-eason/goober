//! The number that a terminal goes by until the user gives it a name: the
//! smallest that is free in its project, chosen once.

mod common;
mod terminal;

use std::collections::BTreeSet;
use std::path::Path;

use common::{Engine, temp_dir};
use serde_json::{Value, json};
use terminal::{App, start, start_with};

const ENDS_NEVER: [&str; 1] = ["/bin/cat"];

/// A project whose folder is `dir`.
fn project(app: &mut App, dir: &Path) -> Value {
    let path = dir.canonicalize().expect("a path");
    app.call(
        "test.seed",
        json!({"path": path, "state": "ready", "build": null}),
    )
}

fn params(project: &Value) -> Value {
    json!({"argv": ENDS_NEVER, "project_id": project, "cols": 80, "rows": 24})
}

fn number(terminal: &Value) -> u64 {
    terminal["number"].as_u64().expect("a number")
}

/// Start one in a project or in none, and return its id and number.
fn open(app: &mut App, project: &Value) -> (String, u64) {
    let started = app.call("terminal.spawn", params(project));
    let terminal = &started["value"];
    let id = terminal["id"].as_str().expect("an id").to_owned();
    // Everybody is told the same.
    assert_eq!(found(app, &id)["number"], terminal["number"]);
    (id, number(terminal))
}

fn found(app: &mut App, id: &str) -> Value {
    app.call("terminal.get", json!({ "id": id }))["value"].take()
}

fn close(app: &mut App, id: &str) {
    app.call("terminal.close", json!({ "id": id }));
}

/// Give these their tabs in this place, and no others.
fn arrange(app: &mut App, place: &Value, terminals: &[&str]) {
    let id = || goober_store::Id::new().to_string();
    let tabs: Vec<_> = terminals
        .iter()
        .map(|of| json!({"id": id(), "kind": "terminal", "ref": of, "flags": null}))
        .collect();
    let active = tabs.first().map(|tab| tab["id"].clone());
    let layout = json!({"stack": {"id": id(), "tabs": tabs, "active": active}});
    let now = app.call("work_layout.get", json!({ "place": place }));
    let params = json!({"place": place, "layout": layout, "base_version": now["version"]});
    app.call("work_layout.set", params);
}

/// The ids and numbers of all terminals.
fn numbers(app: &mut App) -> BTreeSet<(String, Option<u64>)> {
    let list = app.call("terminal.list", json!({}));
    let items = list["items"].as_array().expect("a list").iter();
    let one = |it: &Value| {
        let id = it["id"].as_str().expect("an id");
        (id.to_owned(), it["number"].as_u64())
    };
    items.map(one).collect()
}

#[test]
fn terminal_number_smallest_free() {
    let engine = start();
    let mut app = App::enter(&engine);
    let folders = [temp_dir(), temp_dir()];
    let [garden, shed] = folders.each_ref().map(|dir| project(&mut app, dir.path()));
    let nowhere = Value::Null;

    let [one, two, three] = [(); 3].map(|()| open(&mut app, &garden));
    assert_eq!([one.1, two.1, three.1], [1, 2, 3]);
    // Another project has its own, and so have the terminals of none.
    assert_eq!(open(&mut app, &shed).1, 1);
    let of_none = open(&mut app, &nowhere);
    assert_eq!(of_none.1, 1);
    assert_eq!(open(&mut app, &nowhere).1, 2);

    close(&mut app, &two.0);
    assert_eq!(open(&mut app, &garden).1, 2);
    assert_eq!(open(&mut app, &garden).1, 4);
    assert_eq!(open(&mut app, &shed).1, 2);
    // The one that had it before keeps it: nothing is called anew.
    assert_eq!(number(&found(&mut app, &two.0)), 2);

    // A name from the user does not give the number away.
    let named = json!({"id": three.0, "name": "server"});
    app.call("terminal.rename", named);
    assert_eq!(open(&mut app, &garden).1, 5);
    close(&mut app, &of_none.0);
    assert_eq!(open(&mut app, &nowhere).1, 1);
}

/// What the user still sees keeps its number, also when it has ended.
#[test]
fn terminal_number_held_by_a_tab() {
    let engine = start();
    let mut app = App::enter(&engine);
    let folder = temp_dir();
    let garden = project(&mut app, folder.path());
    for (place, project) in [
        (json!({ "new": garden }), &garden),
        (json!("home"), &Value::Null),
    ] {
        let [one, two] = [(); 2].map(|()| open(&mut app, project));
        arrange(&mut app, &place, &[&one.0, &two.0]);
        close(&mut app, &one.0);
        let three = open(&mut app, project);
        assert_eq!(three.1, 3, "the first one has its tab still");
        // The tab is closed.
        arrange(&mut app, &place, &[&two.0]);
        assert_eq!(open(&mut app, project).1, 1);
    }
}

/// The app starts a terminal again after it has ended: for the user it is the
/// same one, in the same tab.
#[test]
fn terminal_number_goes_on_in_the_place_of_another() {
    let engine = start();
    let mut app = App::enter(&engine);
    let folder = temp_dir();
    let garden = project(&mut app, folder.path());
    let [one, two, three] = [(); 3].map(|()| open(&mut app, &garden));
    let name = json!({"text": "server"});
    app.call("terminal.rename", json!({"id": two.0, "name": "server"}));
    arrange(
        &mut app,
        &json!({ "new": garden }),
        &[&one.0, &two.0, &three.0],
    );

    let again = |of: &str, project: &Value| {
        let mut params = params(project);
        params["in_place_of"] = json!(of);
        params
    };
    // One that runs keeps what it has.
    let beside = app.call("terminal.spawn", again(&two.0, &garden));
    assert_eq!(number(&beside["value"]), 4);
    assert_eq!(beside["value"]["name"], Value::Null);

    close(&mut app, &two.0);
    let next = app.call("terminal.spawn", again(&two.0, &garden));
    assert_eq!(number(&next["value"]), 2);
    assert_eq!(next["value"]["name"], name);
    // Once more at the same time: that one is another terminal.
    let twice = app.call("terminal.spawn", again(&two.0, &garden));
    assert_eq!(number(&twice["value"]), 5);

    // Not from another project, and not from a terminal that nobody knows.
    close(&mut app, &three.0);
    let elsewhere = app.call("terminal.spawn", again(&three.0, &Value::Null));
    assert_eq!(number(&elsewhere["value"]), 1);
    let unknown = app.call("terminal.spawn", again("nothing", &Value::Null));
    assert_eq!(number(&unknown["value"]), 2);
}

#[test]
fn terminal_number_of_twenty_at_once() {
    let engine = start();
    let mut windows = [App::enter(&engine), App::enter(&engine)];
    let folder = temp_dir();
    let garden = project(&mut windows[0], folder.path());
    for _ in 0..10 {
        for app in &mut windows {
            app.send("terminal.spawn", params(&garden));
        }
    }
    let mut seen = BTreeSet::new();
    for _ in 0..10 {
        for app in &mut windows {
            let answer = app.control.receive().expect("an answer");
            assert!(answer["error"].is_null(), "{answer}");
            seen.insert(number(&answer["result"]["value"]));
        }
    }
    assert_eq!(seen, BTreeSet::from_iter(1..=20));
}

#[test]
fn terminal_number_stays_after_a_restart() {
    let engine = start();
    let mut app = App::enter(&engine);
    let folder = temp_dir();
    let garden = project(&mut app, folder.path());
    let [one, two, three] = [(); 3].map(|()| open(&mut app, &garden));
    app.call("terminal.rename", json!({"id": three.0, "name": "server"}));
    close(&mut app, &one.0);
    arrange(&mut app, &json!({ "new": garden }), &[&two.0, &three.0]);
    let before = numbers(&mut app);
    // Another window sees the same.
    assert_eq!(numbers(&mut App::enter(&engine)), before);

    let next = |engine: Engine| {
        engine.signal(nix::sys::signal::Signal::SIGTERM);
        start_with(engine.wait().1, |_| {})
    };
    let engine = next(engine);
    let mut app = App::enter(&engine);
    assert_eq!(numbers(&mut app), before);
    assert_eq!(found(&mut app, &three.0)["name"], json!({"text": "server"}));
    // Those with a tab still have theirs, and the first one is free.
    assert_eq!(open(&mut app, &garden).1, 1);
    assert_eq!(open(&mut app, &garden).1, 4);

    // The log knows them, and it has nothing but the number.
    let started = app.query(
        "SELECT json_extract(payload, '$.data.number') FROM events
         WHERE kind = 'terminal.started' ORDER BY seq",
    );
    assert_eq!(started, [["1"], ["2"], ["3"], ["1"], ["4"]]);
}
