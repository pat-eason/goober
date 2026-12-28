//! What a coding tool calls its terminal: shown, and kept nowhere.

mod agents;
mod common;
mod delivery;
mod projws;
mod workspace;

use std::time::Instant;

use agents::Yard;
use common::wait_for;
use goober_protocol::terminal::TerminalLimits;
use serde_json::{Value, json};
use workspace::{App, Canary, files_with};

/// The sequence that sets the title.
fn set(title: &str) -> Value {
    json!({"print": format!("\u{1b}]0;{title}\u{7}")})
}

fn title(yard: &mut Yard, terminal: &str) -> Value {
    let found = yard
        .scene
        .app
        .value("terminal.get", json!({"id": terminal}));
    found["screen"]["title"].clone()
}

fn until(yard: &mut Yard, terminal: &str, expected: &Value) {
    wait_for("the title", || {
        (title(yard, terminal) == *expected).then_some(())
    });
}

/// How many were told of since the last time, and everything that was pushed.
fn told(yard: &mut Yard, terminal: &str) -> (usize, String) {
    let pushed = yard.scene.app.pushed_so_far();
    let of_it = pushed.iter().filter(|it| it["kind"] == "terminal.titled");
    let expected = json!({"push": "live", "kind": "terminal.titled",
        "payload": {"id": terminal}});
    let mut count = 0;
    for each in of_it {
        assert_eq!(*each, expected);
        count += 1;
    }
    (count, json!(pushed).to_string())
}

/// `title_becomes_tab_name`, `title_never_kept`: only of a coding tool, only in
/// the answer to whoever asks for the terminal, and gone with it.
#[test]
fn a_title_is_shown_and_kept_nowhere() {
    let mut yard = Yard::with(|command| {
        command.env("GOOBER_LOG", "trace");
    });
    yard.install(&yard.home().join("bin/claude"));
    yard.scene.app.subscribe(0);
    let project = yard.project.clone();
    let (run, mut tool) = yard.start(json!({}));
    let terminal = tool.terminal.clone();
    yard.until(&run, "idle");
    assert_eq!(title(&mut yard, &terminal), Value::Null);
    told(&mut yard, &terminal);

    let canary = Canary::new();
    tool.order(set(&format!("\u{2733} {}\u{202e}", canary.0)));
    until(
        &mut yard,
        &terminal,
        &json!(format!("{}<U+202E>", canary.0)),
    );
    let (count, pushed) = told(&mut yard, &terminal);
    assert_eq!(count, 1);
    assert!(!canary.is_in(pushed.as_bytes()), "{pushed}");
    let list = yard.scene.app.call("terminal.list", json!({}));
    assert!(canary.is_in(list.to_string().as_bytes()));
    // The sign turns, and nothing is told of it. Then it says no more than the
    // name of its folder.
    tool.order(set(&format!("\u{2810} {}\u{202e}", canary.0)));
    tool.order(set("\u{2810} garden"));
    until(&mut yard, &terminal, &Value::Null);
    assert_eq!(told(&mut yard, &terminal).0, 1);
    tool.order(set(&canary.0));
    until(&mut yard, &terminal, &json!(canary.0));

    // A shell and whatever runs in it have none.
    let print = format!("printf '\\033]0;{}\\007shown'; read line", canary.0);
    let shell = json!({"argv": ["/bin/sh", "-c", print], "project_id": project,
        "cols": 80, "rows": 24});
    let shell = yard.scene.app.value("terminal.spawn", shell);
    let shell = shell["id"].as_str().expect("an id").to_owned();
    assert_eq!(title(&mut yard, &shell), Value::Null);

    // It stays when the program has ended, for as long as there is a screen.
    tool.tell(json!({"exit": 0}));
    yard.until(&run, "ended");
    assert_eq!(title(&mut yard, &terminal), json!(canary.0));
    assert_eq!(title(&mut yard, &shell), Value::Null);
    let app = &mut yard.scene.app;
    app.call("terminal.close", json!({"id": terminal}));
    let closed = app.value("terminal.get", json!({"id": terminal}));
    assert_eq!(closed["screen"], Value::Null);

    let engines = yard.scene.engine.data_dir();
    let engines = engines.parent().expect("a parent");
    assert_eq!(files_with(engines, &[&canary]), Vec::<String>::new());
    assert!(!canary.is_in(yard.scene.engine.log().as_bytes()));
}

/// `title_flood_is_bounded`: at most five in a second, and the last one counts.
#[test]
fn of_many_titles_the_last_one_counts() {
    let mut yard = Yard::new();
    yard.scene.app.subscribe(0);
    let (run, mut tool) = yard.start(json!({}));
    let terminal = tool.terminal.clone();
    yard.until(&run, "idle");
    told(&mut yard, &terminal);
    let started = Instant::now();
    let many: String = (0..1_000)
        .map(|number| format!("\u{1b}]2;part {number}\u{7}"))
        .collect();
    tool.order(json!({"print": many}));
    until(&mut yard, &terminal, &json!("part 999"));
    let most = started.elapsed().as_millis() / 200 + 2;
    let (count, _) = told(&mut yard, &terminal);
    assert!(count >= 1 && count as u128 <= most, "{count}, not {most}");

    // Also a long one is one line.
    tool.order(set(&"x".repeat(10_000)));
    let cut = format!("{}\u{2026}", "x".repeat(TerminalLimits::TITLE - 1));
    until(&mut yard, &terminal, &json!(cut));
}
