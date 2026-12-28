//! What a coding tool calls its terminal: shown, and the last one kept with the run
//! until the user deletes that.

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

/// What is kept of the run's titles.
fn kept(yard: &mut Yard, run: &str) -> Value {
    yard.get(run)["last_title"].clone()
}

/// Which files of Goober have one of these in them.
fn found(yard: &Yard, canaries: &[&Canary]) -> Vec<String> {
    let engines = yard.scene.engine.data_dir();
    files_with(engines.parent().expect("a parent"), canaries)
}

/// `title_becomes_tab_name`: only of a coding tool, only in the answer to whoever
/// asks for the terminal or for the run.
#[test]
fn a_title_is_shown_and_told_to_nobody() {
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

    // It goes on with the run. No event has it, no push had it, and no search.
    assert_eq!(kept(&mut yard, &run), json!(canary.0));
    let events = yard.scene.app.query("SELECT payload FROM events");
    assert!(!canary.is_in(json!(events).to_string().as_bytes()));
    assert!(!canary.is_in(told(&mut yard, &terminal).1.as_bytes()));
    let hits = json!({"text": canary.0});
    let hits = yard.scene.app.call("search.query", hits);
    assert_eq!(hits["groups"], json!([]), "{hits}");
    assert!(!canary.is_in(yard.scene.engine.log().as_bytes()));
}

/// `last_title_kept_with_run`: after the terminal and after another start of the
/// engine, and the run goes on without it.
#[test]
fn the_last_title_stays_with_its_run() {
    let mut yard = Yard::new();
    let (run, mut tool) = yard.start(json!({}));
    let terminal = tool.terminal.clone();
    tool.prompted();
    assert_eq!(kept(&mut yard, &run), Value::Null);
    tool.order(set("\u{2733} Fix the refund fees"));
    until(&mut yard, &terminal, &json!("Fix the refund fees"));
    tool.done();
    yard.until(&run, "done");
    // At the end many say only who they are.
    tool.order(set("Claude Code"));
    until(&mut yard, &terminal, &json!("Claude Code"));
    yard.park(&run);
    assert_eq!(kept(&mut yard, &run), json!("Fix the refund fees"));

    let mut yard = yard.next_engine(false);
    assert_eq!(kept(&mut yard, &run), json!("Fix the refund fees"));
    let list = yard.scene.app.call("coding_run.list", json!({}));
    assert_eq!(list["items"][0]["last_title"], "Fix the refund fees");

    // The next program says nothing of it yet, and its terminal has no name from it.
    let next = yard.resume(&run, json!({}));
    assert_eq!(kept(&mut yard, &run), json!("Fix the refund fees"));
    let shown = json!({"id": next.terminal});
    let shown = yard.scene.app.value("terminal.get", shown);
    assert_eq!(shown["name"], Value::Null);
    assert_eq!(shown["screen"]["title"], Value::Null);
    let said = "Fix the refund fees";
    assert!(!next.argv().iter().any(|it| it.contains(said)));
}

/// `last_title_replaces_the_one_before`: one for each run, and of the others
/// nothing is in any file.
#[test]
fn each_title_takes_the_place_of_the_one_before() {
    let mut yard = Yard::new();
    yard.waits(json!({"title_ms": 0}));
    let (run, mut tool) = yard.start(json!({}));
    let titles: [Canary; 10] = std::array::from_fn(|_| Canary::new());
    for title in &titles {
        tool.order(set(&title.0));
        wait_for("it is kept", || {
            (kept(&mut yard, &run) == *title.0).then_some(())
        });
    }
    let (last, before) = titles.split_last().expect("ten");
    let before: Vec<_> = before.iter().collect();
    let rows = yard
        .scene
        .app
        .query("SELECT id FROM content WHERE kind = 'title'");
    assert_eq!(rows.len(), 1);
    // The store does the second half of a purge after its answer.
    wait_for("the ones before are gone", || {
        found(&yard, &before).is_empty().then_some(())
    });
    assert!(!found(&yard, &[last]).is_empty());
    let titled = yard.history(&run);
    let titled = titled.iter().filter(|it| *it == "titled").count();
    assert_eq!(titled, titles.len());
}

/// `last_title_is_written_seldom`: a tool that says something else all the time
/// makes no work for the database.
#[test]
fn a_thousand_titles_are_stored_once() {
    let mut yard = Yard::new();
    let (run, mut tool) = yard.start(json!({}));
    let terminal = tool.terminal.clone();
    for part in 0..10 {
        let many: String = (0..100)
            .map(|number| format!("\u{1b}]2;part {part} {number}\u{7}"))
            .collect();
        tool.order(json!({"print": many}));
        until(&mut yard, &terminal, &json!(format!("part {part} 99")));
    }
    tool.tell(json!({"exit": 0}));
    yard.until(&run, "ended");
    assert_eq!(kept(&mut yard, &run), json!("part 9 99"));
    let titled = yard.history(&run);
    let titled = titled.iter().filter(|it| *it == "titled").count();
    // The first one, and the last one at the end.
    assert!(titled <= 2, "{titled}");
}

/// `last_title_without_keys`: one that looks like a key is shown and not kept.
#[test]
fn a_title_with_a_key_is_not_kept() {
    let mut yard = Yard::new();
    let (run, mut tool) = yard.start(json!({}));
    let terminal = tool.terminal.clone();
    let key = format!("ghp_{}", "k3Y9".repeat(9));
    let said = format!("Sign in with {key}");
    tool.order(set(&said));
    until(&mut yard, &terminal, &json!(said));
    tool.tell(json!({"exit": 0}));
    yard.until(&run, "ended");
    assert_eq!(kept(&mut yard, &run), Value::Null);
    let rows = "SELECT count(*) FROM content WHERE instr(body, 'ghp_') > 0";
    assert_eq!(yard.scene.app.query(rows), [["0"]]);
}

/// `last_title_goes_with_a_purge`: of the session or of the project, also while the
/// tool still says it.
#[test]
fn a_purge_takes_the_title_and_it_does_not_come_back() {
    for of_project in [false, true] {
        let mut yard = Yard::new();
        let params = json!({"project_id": yard.project, "title": "Refunds", "agents": []});
        let session = yard.scene.app.value("session.create", params);
        let session = session["id"].as_str().expect("an id").to_owned();
        let (run, mut tool) = yard.start(json!({"session_id": session}));
        let terminal = tool.terminal.clone();
        let canary = Canary::new();
        tool.order(set(&canary.0));
        wait_for("it is kept", || {
            (kept(&mut yard, &run) == *canary.0).then_some(())
        });
        // It is too early to store this one.
        let waits = Canary::new();
        tool.order(set(&waits.0));
        until(&mut yard, &terminal, &json!(waits.0));

        let app = &mut yard.scene.app;
        if of_project {
            let project = json!({"id": yard.project});
            app.value("project.close", project.clone());
            app.value("project.purge", project);
        } else {
            app.value("session.purge", json!({"id": session}));
        }
        assert_eq!(kept(&mut yard, &run), Value::Null);
        assert!(yard.history(&run).contains(&"purged".to_owned()));
        // Its program still says it when it ends.
        assert_eq!(title(&mut yard, &terminal), json!(waits.0));
        tool.tell(json!({"exit": 0}));
        yard.until(&run, "ended");
        assert_eq!(kept(&mut yard, &run), Value::Null, "{of_project}");
        wait_for("nothing is left of it", || {
            found(&yard, &[&canary, &waits]).is_empty().then_some(())
        });
    }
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
