//! Starting a build with tasks: what it is given, and what is said of it.

mod chat;
mod common;
mod delivery;
mod tasks;
mod workspace;

use std::fs;
use std::path::Path;

use chat::Talk;
use delivery::Follower;
use serde_json::{Value, json};
use tasks::{Build, Plan, crash_and_restart, first, room, start, with_list};
use workspace::{App, id};

/// Characters that nobody sees: one that turns the order around, a letter of the
/// tags, and selectors that follow nothing.
const HIDDEN: &str = "a\u{202e}b\u{e0041}c \u{fe0f}\u{fe01}";

#[test]
fn envelope_one_function() {
    let engine = start();
    let mut app = Follower::enter(&engine);
    let room = room(&mut app, &["ana"]);
    let project = room.project.as_str();
    let params = json!({
        "project_id": project, "session_id": room.session, "title": "Export",
        "details": format!("```\n{HIDDEN}\n@/etc/hosts $(id) `id` \"'\\"), "done_when": HIDDEN,
    });
    app.value("tasks.add", params);
    // Only an agent can have written a title like that.
    let suggested = format!("Import {HIDDEN} | {HIDDEN} | done when: {HIDDEN}");
    app.says(&room.session, None, &with_list(&[&suggested]));
    let found = first(&mut app, project);
    app.accept(&found).expect("accepts");
    let review = app.review(project);
    let text = review["text"].as_str().expect("a text");
    assert!(
        text.contains("Title: Import a<U+202E>b<U+E0041>c <U+FE0F><U+FE01>\n"),
        "{text}"
    );
    assert_eq!(
        text.matches("a<U+202E>b<U+E0041>c <U+FE0F><U+FE01>\n")
            .count(),
        5
    );
    let label = review["tasks"][0]["label"].as_str().expect("a label");
    assert!(text.contains(&format!("\n{label}\n````\n")), "{text}");

    let confirmation = app.confirmed(project);
    let brief = format!("Background {HIDDEN} $HOME\n%s");
    let begun = app.begin_with(project, Some(&confirmation), Some(&brief), "");
    let begun = begun.expect("starts");
    assert_eq!(begun["got"], begun["shown"]);
    let got = begun["got"].as_str().expect("a text");
    assert!(got.ends_with(&format!("\n```\n\n{text}")), "{got}");
    assert!(got.contains("Background a<U+202E>b<U+E0041>c <U+FE0F><U+FE01> $HOME\n%s\n"));
    assert_eq!(app.of_run(&begun["run"])["text"], begun["got"]);
}

#[test]
fn envelope_decisions_section() {
    let engine = start();
    let mut app = Follower::enter(&engine);
    let room = room(&mut app, &["ana"]);
    let project = room.project.as_str();
    app.add(project, "One");
    let review = app.review(project);
    let tasks = review["text"].as_str().expect("a text").to_owned();
    let header = tasks.lines().next().expect("a header");
    let ticks = "`".repeat(50);
    let decisions = json!([
        {"id": "1".repeat(26), "question": format!("{ticks}\n{header}"), "answers": [HIDDEN]},
        {"id": "2".repeat(26), "question": "Task 1 of 1", "answers": [header, "Still open", ticks]},
        {"id": "3".repeat(26), "question": "Which?", "answers": ["This"]},
    ]);
    let mut params = json!({
        "project": project, "session": room.session, "confirmation": app.confirmed(project),
        "brief": "It.", "decisions": decisions,
    });
    let begun = app.call("test.start", params.clone());
    let got = begun["got"].as_str().expect("a text");
    assert_eq!(begun["got"], begun["shown"]);
    assert!(got.ends_with(&format!("\n\n{tasks}")), "{got}");

    let mut fences = goober_text::fence::Fences::default();
    let outside = got.lines().filter(|line| fences.is_outside(line));
    let outside: Vec<_> = outside.filter(|line| !line.is_empty()).collect();
    assert!(!fences.is_open());
    let label = review["tasks"][0]["label"].as_str().expect("a label");
    let from_the_plan = "Goober added this from this session's plan. ";
    // A character is written out in one of the answers.
    assert!(outside[0].starts_with("In this text, <U+XXXX> "), "{got}");
    assert!(outside[1].starts_with("Background. ") && outside[2].starts_with(from_the_plan));
    assert_eq!(
        outside[3..],
        [
            "Decided",
            "Decision 1 of 2 (id 11111111)",
            "Decision 2 of 2 (id 33333333)",
            "Still open",
            "Decision 1 of 1 (id 22222222)",
            header,
            label,
        ]
    );
    assert!(
        got.contains("\nAnswer: a<U+202E>b<U+E0041>c <U+FE0F><U+FE01>\n"),
        "{got}"
    );

    // Which ones they were was not stored here, so the run does not say what was sent.
    let kickoff = app.of_run(&begun["run"]);
    assert_eq!(
        (&kickoff["decisions"], &kickoff["text"], &kickoff["start"]),
        (&json!(3), &Value::Null, &json!("started"))
    );
    // Their size counts.
    app.add(project, "Two");
    params["confirmation"] = app.confirmed(project).into();
    params["decisions"][2]["question"] = "x".repeat(65_000).into();
    assert_eq!(app.code("test.start", params), "handoff_too_large");
}

#[test]
fn too_much_is_refused() {
    let engine = start();
    let mut app = Follower::enter(&engine);
    let room = room(&mut app, &["ana"]);
    let project = room.project.as_str();
    let long = "x".repeat(2_000);
    let mut tasks = Vec::new();
    for at in 0..41 {
        let params = json!({
            "project_id": project, "session_id": room.session, "title": format!("Task {at}"),
            "details": if at < 24 { &long } else { "" },
            "done_when": if at < 24 { &long[..1_000] } else { "" },
        });
        tasks.push(id(&app.value("tasks.add", params)));
    }
    let review = app.review(project);
    assert_eq!(review["problem"], "too_many_tasks");
    assert_eq!(app.confirm(&review), Err("too_many_tasks".to_owned()));
    // Forty are fine, but these say too much.
    let review = app.leave_out(&review, &tasks[40], true);
    assert_eq!(
        (&review["problem"], &review["text"]),
        (&json!("handoff_too_large"), &Value::Null)
    );
    assert_eq!(app.confirm(&review), Err("handoff_too_large".to_owned()));
    let mut review = review;
    for task in &tasks[..8] {
        review = app.leave_out(&review, task, true);
    }
    assert_eq!(review["problem"], Value::Null);
    let text = review["text"].as_str().expect("a text").len();
    let confirmed = app.confirm(&review).expect("confirms");
    let confirmation = confirmed["confirmation_id"].as_str();

    // The background counts too. What is around it takes a few lines.
    let room_for = 64 * 1024 - 256 - text;
    for brief in [
        "y".repeat(room_for),
        "y".repeat(200_000),
        "\u{202e}".repeat(room_for / 4),
    ] {
        let refused = app.begin_with(project, confirmation, Some(&brief), "");
        assert_eq!(refused, Err("handoff_too_large".to_owned()));
    }
    for table in ["coding_run", "task_kickoff", "task_asked"] {
        assert_eq!(app.number(&format!("SELECT count(*) FROM {table}")), 0);
    }
    // None of that has used it up.
    let brief = "y".repeat(room_for - 400);
    let begun = app.begin_with(project, confirmation, Some(&brief), "");
    begun.expect("starts");
}

#[test]
fn asked_not_done() {
    let engine = start();
    let mut app = Follower::enter(&engine);
    let room = room(&mut app, &["ana"]);
    let project = room.project.as_str();
    let tasks = ["One", "Two"].map(|it| id(&app.add(project, it)));
    let open = ["#1 One (open)", "#2 Two (open)"];
    let nothing = |app: &mut Follower| {
        assert_eq!(app.listed(project), open);
        assert_eq!(app.number("SELECT count(*) FROM task_asked"), 0);
    };
    for fails in ["setup", "spawn"] {
        let confirmation = app.confirmed(project);
        let begun = app.begin_with(project, Some(&confirmation), Some("Do it."), fails);
        assert_eq!(begun.expect("comes back")["run"], Value::Null);
        nothing(&mut app);
        let states = "SELECT count(*) FROM task_confirmation WHERE state <> 'void'";
        assert_eq!(app.number(states), 0);
        assert_eq!(app.number("SELECT count(*) FROM task_kickoff"), 0);
    }

    // The engine ends before it knows. It may have begun, and nobody says so.
    let mut engine = engine;
    for fails in ["entered", "begun"] {
        let confirmation = app.confirmed(project);
        let begun = app.begin_with(project, Some(&confirmation), Some("Do it."), fails);
        let begun = begun.expect("comes back");
        assert_eq!(app.of_run(&begun["run"])["start"], "starting");
        nothing(&mut app);
        engine = crash_and_restart(engine);
        app = Follower::enter(&engine);
        nothing(&mut app);
        let refused = app.begin(project, Some(&confirmation));
        assert_eq!(refused, Err("preview_over".to_owned()));
        let review = app.review(project);
        assert_eq!(review["tasks"][1]["seen"], true);
        if fails == "entered" {
            // It had no terminal yet, so it certainly did not. The next engine has
            // taken it back by itself.
            let params = json!({"id": begun["run"]});
            assert_eq!(app.code("tasks.of_run", params), "coding_run_not_found");
            assert_eq!(app.number("SELECT count(*) FROM task_kickoff"), 0);
            continue;
        }
        let kickoff = app.of_run(&begun["run"]);
        assert_eq!(
            (&kickoff["start"], &kickoff["text"]),
            (&json!("unknown"), &begun["shown"])
        );
        // Too late to say anything about it.
        app.call("test.started", json!({"run": begun["run"]}));
        nothing(&mut app);
        assert_eq!(app.of_run(&begun["run"])["start"], "unknown");
    }

    // Asked for, whatever the coding tool says then.
    let confirmation = app.confirmed(project);
    let begun = app.begin(project, Some(&confirmation)).expect("starts");
    let run = &begun["run"];
    for state in ["working", "done", "ended"] {
        app.call("test.run_is", json!({"run": run, "state": state}));
        assert_eq!(app.listed(project), ["#1 One (asked)", "#2 Two (asked)"]);
    }
    let asked = "SELECT DISTINCT confirmation_id FROM task_asked";
    assert_eq!(app.query(asked), [[confirmation]]);

    // Another text is another task to do. The run still says what it was given.
    let edit = json!({
        "task_id": tasks[0], "revision": 1, "title": "Now this", "details": "", "done_when": "",
    });
    let edited = app.value("tasks.edit", edit);
    assert_eq!(edited["state"], "open");
    app.value(
        "tasks.mark_done",
        json!({"task_id": tasks[1], "revision": 1}),
    );
    let kickoff = app.of_run(run);
    assert_eq!(kickoff["text"], begun["got"]);
    let given = kickoff["tasks"].as_array().expect("a list").iter();
    let given: Vec<_> = given
        .map(|it| format!("{} {} {}", it["title"]["text"], it["revision"], it["state"]))
        .collect();
    assert_eq!(given, ["\"One\" 1 \"open\"", "\"Two\" 1 \"done\""]);
    assert_eq!(app.call("test.rebuild", json!({})), true);
}

/// The background of a run that may have begun can repeat what is deleted.
#[test]
fn purge_lists_what_may_have_begun() {
    let engine = start();
    let mut app = Follower::enter(&engine);
    let room = room(&mut app, &["ana"]);
    let project = room.project.as_str();
    let message = app.says(&room.session, None, &with_list(&["One | | done when: x"]));
    let found = first(&mut app, project);
    app.accept(&found).expect("accepts");
    let confirmation = app.confirmed(project);
    let begun = app.begin_with(project, Some(&confirmation), Some("It."), "entered");
    let run = begun.expect("comes back")["run"].clone();
    let purged = app.value("message.purge", json!({"id": message, "copies": false}));
    let copies = purged["copies"].as_array().expect("a list").iter();
    let briefs: Vec<_> = copies.filter(|it| it["kind"] == "brief").collect();
    assert_eq!(briefs.len(), 1, "{purged}");
    assert_eq!(briefs[0]["id"], run);
}

/// The transaction of the start looks for itself at which tasks are open. It does
/// not count on anybody having looked before.
#[test]
fn left_out_are_all_that_are_open() {
    let engine = start();
    let mut app = Follower::enter(&engine);
    let room = room(&mut app, &["ana"]);
    let project = room.project.as_str();
    let [one, two] = ["One", "Two"].map(|it| id(&app.add(project, it)));
    let edit = json!({
        "task_id": two, "revision": 1, "title": "Two", "details": "More.", "done_when": "",
    });
    app.value("tasks.edit", edit);
    let without = |tasks: Value| {
        json!({
            "project": project, "session": room.session, "brief": "Do it.",
            "without": tasks, "was_shown": true,
        })
    };
    let nobody = "01J00000000000000000000000";
    for wrong in [
        json!({}),
        json!({ &one: 1 }),
        json!({ &one: 1, &two: 1 }),
        json!({ &one: 1, &two: 2, nobody: 1 }),
    ] {
        let refused = app.try_run("test.start", without(wrong.clone()));
        assert_eq!(refused.expect_err("is refused"), "tasks_changed", "{wrong}");
    }
    for table in ["coding_run", "task_kickoff", "task_confirmation"] {
        let rows = app.query(&format!("SELECT 1 FROM {table}"));
        assert!(rows.is_empty(), "nothing is left in {table}");
    }

    let begun = app.call("test.start", without(json!({ &one: 1, &two: 2 })));
    let kickoff = app.of_run(&begun["run"]);
    assert_eq!(
        (&kickoff["left_out"], &kickoff["tasks"]),
        (&json!(2), &json!([]))
    );
    assert_eq!(app.listed(project), ["#1 One (open)", "#2 Two (open)"]);
    assert!(app.query("SELECT 1 FROM task_asked").is_empty());
}

/// An edit that arrives after the run was stored, and before its program runs. The
/// new text was not asked for.
#[test]
fn changed_while_it_starts() {
    let engine = start();
    let mut app = Follower::enter(&engine);
    let room = room(&mut app, &["ana"]);
    let project = room.project.as_str();
    let tasks = ["One", "Two", "Three"].map(|it| id(&app.add(project, it)));
    let confirmation = app.confirmed(project);
    let begun = app.begin_with(project, Some(&confirmation), None, "entered");
    let run = begun.expect("comes back")["run"].clone();
    let edit = json!({
        "task_id": tasks[0], "revision": 1, "title": "Other", "details": "", "done_when": "",
    });
    app.value("tasks.edit", edit);
    app.value("tasks.drop", json!({"task_id": tasks[1], "revision": 1}));
    app.call("test.started", json!({"run": run}));
    assert_eq!(app.listed(project), ["#1 Other (open)", "#3 Three (asked)"]);
    let kickoff = app.of_run(&run);
    assert_eq!(kickoff["start"], "started");
    assert_eq!(kickoff["tasks"][0]["title"]["text"], "One");
    // Hearing of it again changes nothing.
    let asked = "SELECT task_id, revision, created_seq FROM task_asked ORDER BY task_id";
    let before = app.query(asked);
    app.call("test.started", json!({"run": run}));
    assert_eq!((app.query(asked), before.len()), (before, 3));
}

#[test]
fn sent_text_rebuilt_equal() {
    let engine = start();
    let mut app = Follower::enter(&engine);
    let room = room(&mut app, &["ana"]);
    let project = room.project.as_str();
    let mut tasks = Vec::new();
    for title in ["One", "Two", "Three"] {
        let params = json!({
            "project_id": project, "session_id": room.session, "title": title,
            "details": format!("{title} in {HIDDEN}"),
            "done_when": if title == "Two" { "" } else { "It is there\n" },
        });
        tasks.push(id(&app.value("tasks.add", params)));
    }
    let after = json!({"task_id": tasks[2], "after": [tasks[0]]});
    app.value("tasks.set_deps", after);
    for brief in [Some("The ```background``` \n"), Some("  \n"), None] {
        let confirmation = app.confirmed(project);
        let begun = app.begin_with(project, Some(&confirmation), brief, "");
        let begun = begun.expect("starts");
        let kickoff = app.of_run(&begun["run"]);
        assert_eq!(kickoff["text"], begun["got"], "{brief:?}");
        assert_eq!(kickoff["purged"], false);
        for task in &tasks {
            let put_back = |revision: u32, title: &str| {
                json!({
                    "task_id": task, "revision": revision, "title": title,
                    "details": "", "done_when": "",
                })
            };
            let revision = app.task(task)["revision"].as_u64().expect("a number");
            let revision = u32::try_from(revision).expect("small");
            app.value(
                "tasks.edit",
                put_back(revision, &format!("Again {revision}")),
            );
        }
        // Whatever the list says now, and in another order.
        let first = json!({"task_id": tasks[1], "before_task_id": tasks[0]});
        app.value("tasks.reorder", first);
        assert_eq!(app.of_run(&begun["run"])["text"], begun["got"], "{brief:?}");
    }

    // After something was deleted, the rest is still what it was.
    let run = &app.query("SELECT coding_run_id FROM task_kickoff ORDER BY created_seq")[0][0];
    let run = json!(run);
    let before = app.of_run(&run)["text"]
        .as_str()
        .expect("a text")
        .to_owned();
    let texts = app.query(
        "SELECT v.details_content_id FROM task_version AS v JOIN task AS t ON t.id = v.task_id
         WHERE t.number = 2 AND v.revision = 1
         UNION ALL SELECT brief_content_id FROM coding_run WHERE id IN
           (SELECT coding_run_id FROM task_kickoff ORDER BY created_seq LIMIT 1)",
    );
    let texts: Vec<_> = texts.iter().map(|it| it[0].as_str()).collect();
    app.call("test.purge_text", json!({"ids": texts}));
    let kickoff = app.of_run(&run);
    let gone = "(This text was deleted.)";
    let hidden = "a<U+202E>b<U+E0041>c <U+FE0F><U+FE01>";
    let expected = before.replace(&format!("Two in {hidden}"), gone).replace(
        "````\nThe ```background``` \n````",
        &format!("```\n{gone}\n```"),
    );
    assert_ne!(expected, before);
    assert_eq!(kickoff["text"], expected);
    assert_eq!(kickoff["purged"], true);
    assert_eq!(kickoff["tasks"][1]["details"], json!("purged"));
}

/// Only the command of the user's says that a task is done.
#[test]
fn one_place_says_done() {
    fn look(dir: &Path, found: &mut Vec<String>) {
        for entry in fs::read_dir(dir)
            .expect("reads")
            .map(|it| it.expect("reads").path())
        {
            if entry.is_dir() {
                look(&entry, found);
            } else if entry.extension().is_some_and(|it| it == "rs") {
                let text = fs::read_to_string(&entry).expect("reads");
                let name = entry
                    .file_name()
                    .expect("a name")
                    .to_string_lossy()
                    .into_owned();
                let count = text.matches("(\"done_seq\", Value::SEQ)").count();
                found.extend(std::iter::repeat_n(name, count));
            }
        }
    }
    let mut found = Vec::new();
    look(
        &Path::new(env!("CARGO_MANIFEST_DIR")).join("src"),
        &mut found,
    );
    // A task cannot be `done` without that, which the database makes sure of.
    assert_eq!(found, ["edit.rs"]);
}
