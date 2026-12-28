//! A build that does not start, and an engine that dies while it starts one. What
//! is written down is only what is known.

mod agents;
mod codex;
mod common;
mod delivery;
mod handoff;
mod projws;
mod workspace;

use std::fs;
use std::os::unix::fs::PermissionsExt;

use common::wait_for;
use handoff::{Desk, TOOLS, confirmed, ids, sql, with};
use serde_json::{Value, json};
use workspace::{App, id};

/// A task that is confirmed and a decision that is made, and a preview with both.
struct Ready {
    task: Value,
    decision: Value,
    confirmation: String,
    shown: Value,
}

fn ready(desk: &mut Desk) -> Ready {
    let task = desk.add_task("One");
    let decision = desk.ask("Which color?", &["Red", "Blue"]);
    desk.choose(&decision, 1);
    again(desk, task, decision)
}

fn again(desk: &mut Desk, task: Value, decision: Value) -> Ready {
    let confirmation = desk.confirm_tasks();
    let shown = desk.preview_tasks("Do it.", &confirmation);
    assert_eq!(ids(&shown["tasks"]), [id(&task)]);
    assert_eq!(ids(&shown["decisions"]["decided"]), [id(&decision)]);
    Ready {
        task,
        decision,
        confirmation,
        shown,
    }
}

fn builds(desk: &mut Desk, it: &Ready) -> Value {
    let params = json!({"id": it.decision["id"]});
    desk.app().value("decisions.get", params)["builds"].clone()
}

/// As if nobody had ever clicked.
fn nothing_is_said(desk: &mut Desk, it: &Ready) {
    for table in ["coding_run", "task_kickoff", "task_asked", "decision_asked"] {
        assert_eq!(desk.count(table), 0, "{table}");
    }
    assert_eq!(desk.task(&it.task)["state"], "open");
    assert_eq!(builds(desk, it), json!([]));
}

/// The same, except that the user has to confirm the tasks again.
fn nothing_was_asked(desk: &mut Desk, it: &Ready) {
    nothing_is_said(desk, it);
    let used = "task_confirmation WHERE state IN ('confirmed', 'used')";
    assert_eq!(desk.count(used), 0);
    let tasks = json!({"tasks": confirmed(&it.confirmation)});
    let params = with(desk.params("Do it."), tasks);
    assert_eq!(desk.preview_refused(params), "preview_over");
}

/// With and without tasks: what was not started was not asked.
#[test]
fn handoff_no_tasks_and_failed_start() {
    for tool in TOOLS {
        let mut desk = Desk::new(tool);
        let nothing = json!({"hook": desk.yard.home().join("nothing")});
        desk.app().call("test.agents", nothing.clone());
        let shown = desk.preview("Do it.");
        assert_eq!(desk.confirm_refused(&shown), "internal");
        desk.nothing_was_started();
        assert_eq!(desk.confirm_refused(&shown), "preview_over");

        let it = ready(&mut desk);
        assert_eq!(desk.confirm_refused(&it.shown), "internal");
        nothing_was_asked(&mut desk, &it);
        desk.nothing_was_started();
        assert_eq!(desk.app().call("test.rebuild", json!({})), true);

        // The user confirms and starts again.
        desk.yard.waits(json!({}));
        let it = again(&mut desk, it.task, it.decision);
        let (begun, _at_work) = desk.begin(&it.shown);
        assert_eq!(desk.task(&it.task)["state"], "asked");
        let run = id(&begun["run"]);
        let kickoff = desk.of_run(&run);
        assert_eq!(
            (&kickoff["skipped"], &kickoff["start"]),
            (&json!(false), &json!("started"))
        );

        // Without tasks the record says so, and so does an event.
        let mut desk = Desk::new(tool);
        let shown = desk.preview("Do it.");
        let (begun, _at_work) = desk.begin(&shown);
        let run = id(&begun["run"]);
        assert_eq!(desk.of_run(&run)["skipped"], true);
        let events = format!(
            "events WHERE kind = 'tasks.kickoff' AND entity_id = '{run}'
             AND payload LIKE '%\"skipped\":true%'"
        );
        assert_eq!(desk.count(&events), 1);
    }
}

/// A tool that ends at once and one that never says anything have both started, so
/// both were asked. What became of them is what the run says.
#[test]
fn a_tool_that_ends_or_hangs() {
    for tool in TOOLS {
        for (then, state) in [("exit 3", "ended"), ("exec /bin/sleep 600", "starting")] {
            let mut desk = Desk::new(tool);
            let bin = desk.yard.home().join("bin").join(tool);
            let real = bin.with_extension("real");
            fs::rename(&bin, &real).expect("renames");
            let script = format!(
                "#!/bin/sh\ncase \"$1\" in\n--version|--help) exec '{}' \"$@\";;\nesac\n{then}\n",
                real.display()
            );
            fs::write(&bin, script).expect("writes");
            fs::set_permissions(&bin, fs::Permissions::from_mode(0o755)).expect("may run");
            let it = ready(&mut desk);
            let begun = desk.confirm(&it.shown);
            assert_eq!(begun["outcome"], "started", "{begun}");
            let run = id(&begun["run"]);
            desk.yard.until(&run, state);
            assert_eq!(desk.task(&it.task)["state"], "asked");
            assert_eq!(desk.of_run(&run)["start"], "started");
            assert_eq!(builds(&mut desk, &it)[0]["start"], "started");
        }
    }
}

/// The engine dies once the build is written down and before its program starts.
/// The next one knows that it never did, and takes it back.
#[test]
fn it_was_certainly_not_started() {
    for tool in TOOLS {
        let mut desk = Desk::new(tool);
        let it = ready(&mut desk);
        // A terminal is entered before its program starts. This one takes for ever.
        let data = desk.data();
        sql(
            &data,
            "CREATE VIEW no_end AS WITH RECURSIVE n (i) AS
               (SELECT 1 UNION ALL SELECT i + 1 FROM n) SELECT i FROM n;
             CREATE TRIGGER waits BEFORE INSERT ON terminal
               BEGIN SELECT count(*) FROM no_end; END;",
        );
        let start = handoff::start(&it.shown);
        desk.app().send("handoff.confirm", start);
        let entered = "SELECT count(*) FROM task_kickoff AS k, decision_asked AS d";
        wait_for("it is written down", || {
            (sql(&data, entered) == "1").then_some(())
        });
        assert_eq!(sql(&data, "SELECT state FROM coding_run"), "starting");
        assert_eq!(sql(&data, "SELECT count(*) FROM terminal"), "0");

        let mut desk = desk.killed(|data| {
            sql(data, "DROP TRIGGER waits; DROP VIEW no_end;");
        });
        nothing_was_asked(&mut desk, &it);
        desk.nothing_was_started();
        assert_eq!(desk.app().call("test.rebuild", json!({})), true);
        let it = again(&mut desk, it.task, it.decision);
        desk.begin(&it.shown);
    }
}

/// The text that a build gets and the record of the decisions in it are one thing.
/// If one of them cannot be written, or the engine dies between the two, there is
/// neither.
#[test]
fn handoff_decisions_given_once() {
    for tool in TOOLS {
        let mut desk = Desk::new(tool);
        let it = ready(&mut desk);
        let open = desk.ask("Which font?", &["Sans", "Serif"]);
        let it = again(&mut desk, it.task, it.decision);
        let data = desk.data();
        sql(
            &data,
            "CREATE TRIGGER refuses BEFORE INSERT ON decision_asked
               BEGIN SELECT RAISE(ABORT, 'not now'); END;",
        );
        assert_eq!(desk.confirm_refused(&it.shown), "internal");
        sql(&data, "DROP TRIGGER refuses;");
        nothing_is_said(&mut desk, &it);
        desk.nothing_was_started();
        // It was all undone, so the yes to the tasks was not used up either.
        desk.preview_tasks("Do it.", &it.confirmation);

        // The same, and it dies in the middle. All the while nobody else can write.
        let it = again(&mut desk, it.task, it.decision);
        sql(
            &data,
            "CREATE VIEW no_end AS WITH RECURSIVE n (i) AS
               (SELECT 1 UNION ALL SELECT i + 1 FROM n) SELECT i FROM n;
             CREATE TRIGGER waits AFTER INSERT ON decision_asked
               BEGIN SELECT count(*) FROM no_end; END;",
        );
        let start = handoff::start(&it.shown);
        desk.app().send("handoff.confirm", start);
        let mut in_a_row = 0;
        wait_for("it is being written down", || {
            in_a_row = match handoff::is_being_written(&data) {
                true => in_a_row + 1,
                false => 0,
            };
            (in_a_row == 10).then_some(())
        });
        let mut desk = desk.killed(|data| {
            sql(data, "DROP TRIGGER waits; DROP VIEW no_end;");
        });
        nothing_was_asked(&mut desk, &it);
        desk.nothing_was_started();

        // And when all goes well, the two say the same.
        let it = again(&mut desk, it.task, it.decision);
        let (begun, at_work) = desk.begin(&it.shown);
        let run = id(&begun["run"]);
        let whole = handoff::sent(&at_work);
        for question in ["Which color?", "Which font?"] {
            assert_eq!(whole.matches(question).count(), 1, "{whole}");
        }
        let of_run = desk.app().value("decisions.of_run", json!({"id": run}));
        assert_eq!(ids(&of_run["decisions"]), [id(&it.decision), id(&open)]);
        assert_eq!(desk.of_run(&run)["text"], whole, "to the letter");
        assert_eq!(desk.count("decision_asked"), 2);
        assert_eq!(desk.count("events WHERE kind = 'decisions.given'"), 1);
    }
}

/// The program runs, and the engine dies before it has said so. Then nobody knows,
/// and that is what it says.
#[test]
fn nobody_knows_whether_it_was_started() {
    for tool in TOOLS {
        let mut desk = Desk::new(tool);
        let it = ready(&mut desk);
        let data = desk.data();
        sql(
            &data,
            "CREATE TRIGGER refuses BEFORE UPDATE OF started_seq ON task_kickoff
               BEGIN SELECT RAISE(ABORT, 'not now'); END;",
        );
        let (begun, _at_work) = desk.begin(&it.shown);
        let run = id(&begun["run"]);
        assert_ne!(desk.of_run(&run)["start"], "started");
        assert_eq!(desk.task(&it.task)["state"], "open");
        sql(&data, "DROP TRIGGER refuses;");

        let mut desk = desk.next_engine(true);
        assert_eq!(desk.yard.get(&run)["state"], "lost");
        assert_eq!(desk.of_run(&run)["start"], "unknown");
        assert_eq!(desk.task(&it.task)["state"], "open");
        assert_eq!(desk.count("task_asked"), 0);
        let expected = json!([{"run_id": run, "session_id": desk.session, "start": "unknown"}]);
        assert_eq!(builds(&mut desk, &it), expected);
        let of_run = desk.app().value("decisions.of_run", json!({"id": run}));
        assert_eq!(of_run["start"], "unknown");
        // It holds nobody up.
        let it = again(&mut desk, it.task, it.decision);
        desk.begin(&it.shown);
        assert_eq!(desk.task(&it.task)["state"], "asked");
    }
}

/// Killed after each thing that a start tells. Whatever had happened by then, what
/// is written down agrees with itself, and the user can go on.
#[test]
fn killed_at_each_step() {
    let steps = [
        None,
        Some("coding_run.starting"),
        Some("tasks.kickoff"),
        Some("decisions.given"),
        Some("terminal.started"),
        Some("tasks.asked"),
        Some("task.asked"),
    ];
    for tool in TOOLS {
        let mut desk = Desk::new(tool);
        let mut it = ready(&mut desk);
        // Those of the steps before.
        let mut runs = Vec::new();
        for step in steps {
            let seq = desk.app().query("SELECT max(seq) FROM events");
            desk.app().subscribe(seq[0][0].parse().expect("a number"));
            desk.app()
                .send("handoff.confirm", handoff::start(&it.shown));
            if let Some(step) = step {
                desk.app().until_told(step);
            }
            desk = desk.next_engine(true);

            let now = desk.app().query("SELECT id, state FROM coding_run");
            let now: Vec<_> = now.into_iter().filter(|it| !runs.contains(it)).collect();
            assert!(now.len() < 2, "{step:?}: {now:?}");
            let of_run = |table: &str, run: &str| format!("{table} WHERE coding_run_id = '{run}'");
            match now.first() {
                None => {
                    assert!(step.is_none_or(|it| !it.contains("asked")), "{step:?}");
                    assert_eq!(desk.count("task_kickoff"), runs.len());
                    assert_eq!(desk.count("decision_asked"), runs.len());
                    assert_eq!(desk.task(&it.task)["state"], "open");
                }
                Some(run) => {
                    assert_eq!(run[1], "lost", "{step:?}");
                    let kickoff = desk.of_run(&run[0]);
                    let known = match kickoff["start"].as_str() {
                        Some("started") => "asked",
                        Some("unknown") => "open",
                        other => panic!("{other:?} after {step:?}"),
                    };
                    assert_eq!(desk.task(&it.task)["state"], known, "{step:?}");
                    let asked = desk.count(&of_run("task_asked", &run[0]));
                    assert_eq!(asked, usize::from(known == "asked"));
                    assert_eq!(desk.count(&of_run("decision_asked", &run[0])), 1);
                    let builds = builds(&mut desk, &it);
                    let builds = builds.as_array().expect("a list").iter();
                    let mut of_it = builds.filter(|it| it["run_id"] == json!(run[0]));
                    let start = of_it.next().map(|it| &it["start"]);
                    assert_eq!(start, Some(&kickoff["start"]));
                    if step.is_some_and(|it| it.contains("asked")) {
                        assert_eq!(known, "asked", "it was told, so it is so");
                    }
                }
            }
            assert_eq!(desk.app().call("test.rebuild", json!({})), true);
            runs.extend(now);
            let task = match desk.task(&it.task)["state"] == "open" {
                true => it.task,
                false => desk.add_task("Another"),
            };
            it = again(&mut desk, task, it.decision);
        }
        desk.begin(&it.shown);
    }
}
