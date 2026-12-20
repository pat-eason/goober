//! What a service is told that starts a coding run for something.

mod agents;
mod common;
mod delivery;
mod projws;
mod workspace;

use std::fs;

use agents::{Tool, Yard};
use serde_json::{Value, json};
use workspace::{App, id};

fn params(yard: &Yard, errand: Value) -> Value {
    json!({"project": yard.project, "brief": "the background", "cols": 80, "errand": errand})
}

/// Everything that was told, in order.
fn told(yard: &mut Yard) -> Vec<String> {
    let sql = "SELECT substr(kind, 8) FROM events WHERE kind LIKE 'errand.%' ORDER BY seq";
    yard.scene.app.query(sql).into_iter().flatten().collect()
}

/// There is no run and nothing of one.
fn nothing_is_left(yard: &mut Yard) {
    for table in ["coding_run", "terminal"] {
        let rows = yard.scene.app.query(&format!("SELECT id FROM {table}"));
        assert!(rows.is_empty(), "{table}");
    }
    let briefs = "SELECT id FROM content WHERE kind = 'brief' AND body IS NOT NULL";
    assert!(yard.scene.app.query(briefs).is_empty());
    assert!(yard.settings_files().is_empty());
}

#[test]
fn entered_and_then_started() {
    let mut yard = Yard::new();
    let start = params(&yard, json!({"text": "all the tasks\u{200b}"}));
    let run = yard.scene.app.value("test.start_for", start);
    assert_eq!(told(&mut yard), ["entered", "started"], "before the answer");
    let tool = Tool::of(&yard.home(), &run);
    // What is stored is one thing and what is sent another.
    let sent = tool.argv()[4].clone();
    assert!(sent.ends_with("\n\nall the tasks<U+200B>"));
    assert!(!sent.contains("background"));
    let stored = yard
        .scene
        .app
        .query("SELECT c.body FROM coding_run AS r JOIN content AS c ON c.id = r.brief_content_id");
    assert_eq!(stored, [["the background"]]);
    let run = id(&run);
    yard.until(&run, "working");
    yard.park_refused(&run);
    yard.scene
        .app
        .call("terminal.kill", json!({"id": tool.terminal}));
    yard.until(&run, "ended");

    // Resuming it is none of its business.
    yard.resume(&run, json!({"prompt": "go on"}));
    yard.until(&run, "working");
    let mut yard = yard.next_engine(true);
    assert_eq!(yard.get(&run)["state"], "lost");
    assert_eq!(told(&mut yard), ["entered", "started"]);
}

/// Without a text for the tool, the user types.
#[test]
fn an_errand_without_a_text() {
    let mut yard = Yard::new();
    let start = params(&yard, json!({}));
    let run = yard.scene.app.value("test.start_for", start);
    let tool = Tool::of(&yard.home(), &run);
    assert_eq!(tool.argv().len(), 4);
}

#[test]
fn nothing_starts_after_an_error() {
    let mut yard = Yard::new();
    for (errand, code) in [
        (json!({"fails": "entered"}), "errand_refused"),
        (json!({"text": "x".repeat(70_000)}), "prompt_too_long"),
        (json!({"text": " "}), "prompt_empty"),
    ] {
        let start = params(&yard, errand);
        assert_eq!(yard.scene.app.code("test.start_for", start), code);
        assert!(told(&mut yard).is_empty(), "what it wrote is gone as well");
        nothing_is_left(&mut yard);
    }
    assert!(!yard.home().join("tools").exists(), "no tool was started");
}

/// Each way in which a start can fail once the run is entered.
#[test]
fn not_started_is_told_once() {
    let mut yard = Yard::new();
    let nothing = json!({"hook": yard.home().join("nothing")});
    yard.scene.app.call("test.agents", nothing);
    let start = params(&yard, json!({"text": "x"}));
    let code = yard.scene.app.code("test.start_for", start.clone());
    assert_eq!(code, "internal");
    assert_eq!(told(&mut yard), ["entered", "not_started"]);
    nothing_is_left(&mut yard);
    yard.waits(json!({}));

    let mut no_size = start.clone();
    no_size["cols"] = json!(0);
    let code = yard.scene.app.code("test.start_for", no_size);
    assert_eq!(code, "size_out_of_range");
    assert_eq!(told(&mut yard)[2..], ["entered", "not_started"]);
    nothing_is_left(&mut yard);

    let away = yard.scene.real.join("away");
    fs::rename(&yard.folder, &away).expect("renames");
    let code = yard.scene.app.code("test.start_for", start.clone());
    assert_eq!(code, "folder_not_found");
    assert_eq!(told(&mut yard)[4..], ["entered", "not_started"]);
    nothing_is_left(&mut yard);
    fs::rename(&away, &yard.folder).expect("renames");
}

/// The run goes on when its start cannot be written down, and one that cannot be
/// taken back does not keep the next one out.
#[test]
fn errors_afterwards() {
    let mut yard = Yard::new();
    let start = params(&yard, json!({"text": "x", "fails": ".started"}));
    let run = yard.scene.app.value("test.start_for", start);
    let run = id(&run);
    yard.until(&run, "working");
    assert_eq!(told(&mut yard), ["entered"]);
    let terminal = yard.get(&run)["terminal_id"].clone();
    yard.scene
        .app
        .call("terminal.kill", json!({"id": terminal}));
    yard.until(&run, "ended");

    let mut start = params(&yard, json!({"text": "x", "fails": "not_started"}));
    start["cols"] = json!(0);
    let code = yard.scene.app.code("test.start_for", start);
    assert_eq!(code, "size_out_of_range");
    let states = "SELECT state FROM coding_run ORDER BY created_seq";
    assert_eq!(yard.scene.app.query(states), [["ended"], ["ended"]]);
    let (next, _tool) = yard.start(json!({}));
    yard.until(&next, "idle");
}

/// The engine dies when the program runs, and before that was written down.
/// Nobody knows then whether it ran, and nobody says so.
#[test]
fn killed_after_the_start() {
    let mut yard = Yard::new();
    let start = json!({"text": "x", "fails": ".started", "dies": true});
    let start = params(&yard, start);
    yard.scene.app.send("test.start_for", start);
    yard.scene.app.wait_for_the_end();
    let mut yard = yard.next_engine(true);
    assert_eq!(told(&mut yard), ["entered"]);
    let runs = yard.scene.app.query("SELECT state FROM coding_run");
    assert_eq!(runs, [["lost"]]);
    let log = yard.scene.engine.log();
    assert!(!log.contains("a run that never started"), "it did not try");
    let (next, _tool) = yard.start(json!({}));
    yard.until(&next, "idle");
}

/// The engine dies before it has come to the program.
#[test]
fn killed_before_the_start() {
    let mut yard = Yard::new();
    let enter = json!({"project": yard.project});
    yard.scene.app.call("test.entered_run", enter);
    let yard = yard.next_engine(true);
    // Once, also when that engine ends in the same way.
    let mut yard = yard.next_engine(true);
    assert_eq!(told(&mut yard), ["not_started"]);
    nothing_is_left(&mut yard);
}
