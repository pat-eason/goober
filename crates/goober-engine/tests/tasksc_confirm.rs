//! Saying yes to the tasks of a build, and what makes that worthless.

mod chat;
mod common;
mod delivery;
mod tasks;
mod workspace;

use chat::{Room, Talk};
use delivery::Follower;
use serde_json::{Value, json};
use tasks::kickoff::{OTHER_TOOL, TOOL, TOOL_LIKE_IT};
use tasks::{
    Build, Plan, crash_and_restart, first, ids, in_review, line, room, show, shown, start,
    with_list,
};
use workspace::{App, folders, id};

/// A project with three tasks and a suggestion that waits. The second comes after
/// the first, and these two are from the same message.
struct Planned {
    project: String,
    session: String,
    message: String,
    tasks: Vec<String>,
    /// The folder of the project, as long as this is there.
    _dir: tempfile::TempDir,
}

fn planned(app: &mut Follower, room: &Room, name: &str) -> Planned {
    let of_room = format!(
        "SELECT channel_id FROM project WHERE id = '{}'",
        room.project
    );
    let channel = app.query(&of_room)[0][0].clone();
    let (dir, path) = folders();
    let project = id(&app.folder(&channel, name, &path));
    let session = app.session(&project);
    let lines = ["One", "Two"].map(line);
    let lines: Vec<_> = lines.iter().map(String::as_str).collect();
    let message = app.says(&session, None, &with_list(&lines));
    let mut tasks = Vec::new();
    for _ in 0..2 {
        let found = first(app, &project);
        tasks.push(id(&app.accept(&found).expect("accepts")));
    }
    tasks.push(id(&app.add(&project, "Three")));
    let after = json!({"task_id": tasks[1], "after": [tasks[0]]});
    app.value("tasks.set_deps", after);
    app.says(&session, None, &with_list(&[&line("Four")]));
    Planned {
        project,
        session,
        message,
        tasks,
        _dir: dir,
    }
}

type Change = fn(&mut Follower, &Planned);

/// Numbers of tasks, and what is different about them.
type Told = &'static [(u32, &'static str)];

fn at(task: &str, revision: u32) -> Value {
    json!({"task_id": task, "revision": revision})
}

/// What anybody could do to the list in the meantime, and what the user is told
/// of it.
const CHANGES: [(&str, Change, Told); 13] = [
    (
        "an edit",
        |app, it| {
            let mut params = at(&it.tasks[2], 1);
            params["title"] = "Three!".into();
            params["details"] = "".into();
            params["done_when"] = "".into();
            app.value("tasks.edit", params);
        },
        &[(3, "text")],
    ),
    (
        "an accepted suggestion",
        |app, it| {
            let waits = first(app, &it.project);
            app.accept(&waits).expect("accepts");
        },
        &[(4, "added")],
    ),
    (
        "a new task",
        |app, it| drop(app.add(&it.project, "Five")),
        &[(5, "added")],
    ),
    (
        "a drop",
        |app, it| drop(app.value("tasks.drop", at(&it.tasks[2], 1))),
        &[(3, "removed")],
    ),
    (
        "another order",
        |app, it| {
            let params = json!({"task_id": it.tasks[2], "before_task_id": it.tasks[0]});
            app.value("tasks.reorder", params);
        },
        &[(3, "order"), (1, "order"), (2, "order")],
    ),
    (
        "a dependency",
        |app, it| {
            let params = json!({"task_id": it.tasks[2], "after": [it.tasks[1]]});
            app.value("tasks.set_deps", params);
        },
        &[(3, "dependencies")],
    ),
    (
        "one that is done",
        |app, it| drop(app.value("tasks.mark_done", at(&it.tasks[0], 1))),
        &[(1, "removed"), (2, "dependencies")],
    ),
    (
        "a text that is deleted",
        |app, it| {
            let sql = format!(
                "SELECT title_content_id FROM task_version WHERE task_id = '{}'",
                it.tasks[2]
            );
            let text = app.query(&sql)[0][0].clone();
            app.call("test.purge_text", json!({"ids": [text]}));
        },
        &[],
    ),
    (
        "a message that is deleted",
        |app, it| {
            let params = json!({"id": it.message, "copies": true});
            app.value("message.purge", params);
        },
        &[(1, "removed"), (2, "removed")],
    ),
    (
        "a project that is closed",
        |app, it| drop(app.value("project.close", json!({"id": it.project}))),
        &[],
    ),
    (
        "a move in",
        |app, it| {
            let session = app.session(&it.project);
            let task = id(&app.add_to(&it.project, Some(&session), "Elsewhere"));
            app.move_to(&task, Some(&it.session)).expect("moves");
        },
        &[(5, "added")],
    ),
    (
        "a move out",
        |app, it| {
            let session = app.session(&it.project);
            app.move_to(&it.tasks[2], Some(&session)).expect("moves");
        },
        &[(3, "moved_out")],
    ),
    (
        "a move out of all plans, of one that another comes after",
        |app, it| drop(app.move_to(&it.tasks[0], None).expect("moves")),
        &[(1, "moved_out"), (2, "dependencies")],
    ),
];

fn told(review: &Value) -> Vec<(u64, String)> {
    let changes = review["changes"].as_array().expect("a list").iter();
    let told = |it: &Value| {
        let what = it["what"].as_str().expect("what").to_owned();
        (it["number"].as_u64().expect("a number"), what)
    };
    changes.map(told).collect()
}

#[test]
fn confirm_binds_exactly() {
    let engine = start();
    let mut app = Follower::enter(&engine);
    let room = room(&mut app, &["ana"]);
    let mut other = Follower::enter(&engine);
    other.run("events.subscribe", json!({"since_seq": 0}));
    for (at, (what, change, tells)) in CHANGES.iter().enumerate() {
        let closes = *what == "a project that is closed";
        // Between looking and saying yes.
        let it = planned(&mut app, &room, &format!("A{at}"));
        let project = it.project.as_str();
        let review = app.review(project);
        assert_eq!(in_review(&review), it.tasks, "{what}");
        assert_eq!(told(&review), []);
        change(&mut other, &it);
        let answer = app.confirm(&review);
        if closes {
            assert_eq!(answer, Err("project_closed".to_owned()));
        } else {
            let again = answer.expect("an answer");
            assert_eq!(again["outcome"], "tasks_changed", "{what}");
            let tells = tells
                .iter()
                .map(|(n, it)| (u64::from(*n), (*it).to_owned()));
            assert_eq!(told(&again), tells.collect::<Vec<_>>(), "{what}");
            assert_ne!(again["review_id"], review["review_id"]);
            assert_eq!(app.confirm(&review), Err("preview_over".to_owned()));
        }
        let confirmations =
            format!("SELECT count(*) FROM task_confirmation WHERE project_id = '{project}'");
        assert_eq!(app.number(&confirmations), 0, "{what}");

        // Between saying yes and the start.
        let it = planned(&mut app, &room, &format!("B{at}"));
        let project = it.project.as_str();
        let confirmation = app.confirmed(project);
        change(&mut other, &it);
        let code = if closes {
            "project_closed"
        } else {
            "tasks_changed"
        };
        let refused = app.begin(project, Some(&confirmation));
        assert_eq!(refused, Err(code.to_owned()), "{what}");
        let runs = format!("SELECT count(*) FROM coding_run WHERE project_id = '{project}'");
        assert_eq!(app.number(&runs), 0, "{what}");
        let asked =
            format!("SELECT count(*) FROM task WHERE project_id = '{project}' AND state = 'asked'");
        assert_eq!(app.number(&asked), 0, "{what}");
        if !closes {
            // And it stays worthless.
            let refused = app.begin(project, Some(&confirmation));
            assert_eq!(refused, Err("preview_over".to_owned()), "{what}");
        }

        // Between the text that the user is shown and the start itself.
        let it = planned(&mut app, &room, &format!("C{at}"));
        let project = it.project.as_str();
        let mut params = json!({
            "project": project, "session": it.session,
            "confirmation": app.confirmed(project), "brief": "Do it.",
        });
        app.call("test.text", params.clone());
        change(&mut other, &it);
        params["was_shown"] = true.into();
        assert_eq!(app.code("test.start", params), code, "{what}");
        let runs = format!("SELECT count(*) FROM coding_run WHERE project_id = '{project}'");
        assert_eq!(app.number(&runs), 0, "{what}");
    }

    // A task whose text is gone cannot be confirmed at all.
    let it = planned(&mut app, &room, "C");
    CHANGES[7].1(&mut other, &it);
    let review = app.review(&it.project);
    assert_eq!(
        (&review["problem"], &review["text"]),
        (&json!("task_text_deleted"), &Value::Null)
    );
    assert_eq!(app.confirm(&review), Err("task_text_deleted".to_owned()));
    let without = app.leave_out(&review, &it.tasks[2], true);
    assert_eq!(app.confirm(&without).expect("confirms")["tasks"], 2);

    // What an agent only suggests changes nothing.
    let it = planned(&mut app, &room, "D");
    let review = app.review(&it.project);
    assert_eq!(review["waiting"], 1);
    app.says(&it.session, None, &with_list(&[&line("Six")]));
    let confirmed = app.confirm(&review).expect("confirms");
    assert_eq!(
        (&confirmed["outcome"], &confirmed["tasks"]),
        (&json!("confirmed"), &json!(3))
    );
    app.says(&it.session, None, &with_list(&[&line("Seven")]));
    let confirmation = confirmed["confirmation_id"].as_str();
    let begun = app.begin(&it.project, confirmation).expect("starts");
    assert!(!begun["got"].to_string().contains("Seven"));
    assert_eq!(app.call("test.rebuild", json!({})), true);
}

fn state(app: &mut Follower, confirmation: &str) -> String {
    let sql = format!(
        "SELECT state || coalesce(' ' || void_code, '') FROM task_confirmation
         WHERE id = '{confirmation}'"
    );
    app.query(&sql)[0][0].clone()
}

#[test]
fn confirm_single_use() {
    let engine = start();
    let mut app = Follower::enter(&engine);
    let room = room(&mut app, &["ana"]);
    let it = planned(&mut app, &room, "Barn");
    let over = || Err("preview_over".to_owned());

    // Not without having seen each of them, and of nothing else.
    let review = app.review(&it.project);
    let seen = |ids: &[String]| json!({"review_id": review["review_id"], "items_seen": ids});
    let mut more = it.tasks.clone();
    more.push(id(&first(&mut app, &it.project)));
    for ids in [&it.tasks[..2], &it.tasks[1..], &[], &more] {
        assert_eq!(app.code("tasks.confirm", seen(ids)), "tasks_not_seen");
    }
    // That did not use it up.
    let confirmed = app.confirm(&review).expect("confirms");
    let confirmation = confirmed["confirmation_id"].as_str().expect("an id");
    assert_eq!(app.confirm(&review), over());

    // Not for another project, and once for this one.
    let other = planned(&mut app, &room, "Field");
    let wrong = app.begin(&other.project, Some(confirmation));
    assert_eq!(wrong, Err("confirmation_not_found".to_owned()));
    app.begin(&it.project, Some(confirmation)).expect("starts");
    assert_eq!(state(&mut app, confirmation), "used");
    assert_eq!(app.begin(&it.project, Some(confirmation)), over());

    // Half an hour for each of the two.
    let review = app.review(&other.project);
    let confirmation = app.confirmed(&other.project);
    app.call("fake.let_pass", json!({"minutes": 29}));
    assert!(review["expires_in_ms"].as_u64() == Some(30 * 60 * 1000));
    app.review(&other.project);
    assert_eq!(state(&mut app, &confirmation), "confirmed");
    app.call("fake.let_pass", json!({"minutes": 1}));
    assert_eq!(app.confirm(&review), over());
    assert_eq!(app.begin(&other.project, Some(&confirmation)), over());
    app.review(&other.project);
    assert_eq!(state(&mut app, &confirmation), "void over");

    // Another yes makes the last one worthless.
    let before = app.confirmed(&other.project);
    let confirmation = app.confirmed(&other.project);
    assert_eq!(state(&mut app, &before), "void replaced");
    assert_eq!(app.begin(&other.project, Some(&before)), over());

    // None of them outlives the engine.
    let review = app.review(&it.project);
    let engine = crash_and_restart(engine);
    let mut app = Follower::enter(&engine);
    assert_eq!(state(&mut app, &confirmation), "void engine_restarted");
    assert_eq!(app.begin(&other.project, Some(&confirmation)), over());
    assert_eq!(app.confirm(&review), over());

    // Two windows at the same time, for the yes and for the start.
    let mut second = Follower::enter(&engine);
    for _ in 0..8 {
        let review = app.review(&other.project);
        let yes = json!({
            "review_id": review["review_id"], "items_seen": in_review(&review),
        });
        let sent = (
            app.send("tasks.confirm", yes.clone()),
            second.send("tasks.confirm", yes),
        );
        let answers = [app.answer(sent.0), second.answer(sent.1)];
        let ids = answers.iter().filter_map(|it| {
            let id = &it["result"]["value"]["confirmation_id"];
            id.as_str().map(str::to_owned)
        });
        let ids: Vec<_> = ids.collect();
        assert_eq!(ids.len(), 1, "{answers:?}");
        let start = json!({
            "project": other.project, "session": other.session, "confirmation": ids[0],
            "brief": null,
        });
        let sent = (
            app.send("test.start", start.clone()),
            second.send("test.start", start),
        );
        let answers = [app.answer(sent.0), second.answer(sent.1)];
        let runs = answers.iter().filter(|it| it["result"]["run"].is_string());
        assert_eq!(runs.count(), 1, "{answers:?}");
        app.add(&other.project, "More");
    }
    let runs = format!(
        "SELECT count(*) FROM coding_run WHERE project_id = '{}'",
        other.project
    );
    assert_eq!(app.number(&runs), 8);
}

#[test]
fn no_tasks_recorded() {
    let engine = start();
    let mut app = Follower::enter(&engine);
    let room = room(&mut app, &["ana"]);
    let project = room.project.as_str();
    let review = app.review(project);
    assert_eq!(review["problem"], "no_tasks");
    assert_eq!(app.confirm(&review), Err("no_tasks".to_owned()));
    let begun = app.begin(project, None).expect("starts");
    let text = begun["got"].as_str().expect("a text");
    assert!(
        text.ends_with("\n\nThe user started this without a task list.\n"),
        "{text}"
    );
    let kickoff = app.of_run(&begun["run"]);
    assert_eq!(
        (&kickoff["start"], &kickoff["skipped"], &kickoff["text"]),
        (&json!("started"), &json!(true), &begun["got"])
    );
    let event = app.query(
        "SELECT json_extract(payload, '$.data.skipped') FROM events WHERE kind = 'tasks.kickoff'",
    );
    assert_eq!(event.len(), 1);

    // With tasks on the list it takes a yes, and that they are left out is kept.
    let task = id(&app.add(project, "One"));
    assert_eq!(app.begin(project, None), Err("tasks_open".to_owned()));
    let review = app.review(project);
    let review = app.leave_out(&review, &task, true);
    assert_eq!(
        (in_review(&review).len(), &review["problem"]),
        (0, &Value::Null)
    );
    let confirmed = app.confirm(&review).expect("confirms");
    assert_eq!(
        (&confirmed["tasks"], &confirmed["left_out"]),
        (&json!(0), &json!(1))
    );
    let begun = app.begin(project, confirmed["confirmation_id"].as_str());
    let begun = begun.expect("starts");
    let kickoff = app.of_run(&begun["run"]);
    assert_eq!(
        (&kickoff["skipped"], &kickoff["tasks"]),
        (&json!(false), &json!([]))
    );
    assert_eq!(show(&app.task(&task)), "#1 One (open)");
    let left_out = app.query("SELECT task_id, revision FROM task_confirmation_left_out");
    assert_eq!(left_out, [[task, "1".to_owned()]]);
}

#[test]
fn confirm_subset() {
    let engine = start();
    let mut app = Follower::enter(&engine);
    let room = room(&mut app, &["ana"]);
    let project = room.project.as_str();
    let tasks = ["One", "Two", "Three", "Four"].map(|it| id(&app.add(project, it)));
    let after = json!({"task_id": tasks[2], "after": [tasks[0], tasks[1]]});
    app.value("tasks.set_deps", after);

    let whole = app.review(project);
    assert!(
        whole["tasks"][2]["label"]
            .as_str()
            .expect("a label")
            .ends_with(", after 1, 2)")
    );
    let review = app.leave_out(&whole, &tasks[1], true);
    assert_eq!(in_review(&review), [0, 2, 3].map(|at| tasks[at].clone()));
    assert_eq!(shown(&review["left_out"]), ["#2 Two (open)"]);
    let three = &review["tasks"][1];
    assert_eq!(
        three["after_not_in_build"],
        json!([{"task_id": tasks[1], "number": 2, "why": "left_out", "state": "open"}])
    );
    let label = three["label"].as_str().expect("a label").to_owned();
    assert!(label.starts_with("Task 2 of 3 (id "), "{label}");
    assert!(label.ends_with(", after 1)"), "{label}");
    // The window that shows all four is told, and can be used no more.
    let changed = app.confirm(&whole).expect("an answer");
    assert_eq!(changed["outcome"], "tasks_changed");
    assert_eq!(
        told(&changed),
        [(2, "removed".to_owned()), (3, "dependencies".to_owned())]
    );
    assert_eq!(in_review(&changed), in_review(&review));

    let confirmed = app.confirm(&review).expect("confirms");
    let begun = app.begin(project, confirmed["confirmation_id"].as_str());
    let begun = begun.expect("starts");
    let got = begun["got"].as_str().expect("a text");
    assert!(
        got.contains(&format!("\n{label}\n")) && !got.contains("Two"),
        "{got}"
    );
    assert_eq!(got.matches("\nTask ").count(), 3);
    assert_eq!(
        app.listed(project),
        [
            "#1 One (asked)",
            "#2 Two (open)",
            "#3 Three (asked)",
            "#4 Four (asked)"
        ]
    );
    let left_out = app.query("SELECT task_id FROM task_confirmation_left_out");
    assert_eq!(left_out, [[tasks[1].clone()]]);

    // For one build only. And it can be put back before.
    let review = app.review(project);
    assert_eq!(in_review(&review), [tasks[1].clone()]);
    assert_eq!(review["tasks"][0]["since_last"], "same");
    let without = app.leave_out(&review, &tasks[1], true);
    let with = app.leave_out(&without, &tasks[1], false);
    assert_eq!(in_review(&with), [tasks[1].clone()]);
    assert_eq!(with["text"], review["text"]);
    let elsewhere = json!({
        "review_id": with["review_id"], "task_id": tasks[0], "leave_out": true,
    });
    assert_eq!(app.code("tasks.leave_out", elsewhere), "task_not_found");
}

/// A yes is for one coding tool, whichever ones there are.
#[test]
fn confirm_binds_the_tool() {
    let engine = start();
    let mut app = Follower::enter(&engine);
    let room = room(&mut app, &["ana"]);
    let project = room.project.as_str();
    app.add(project, "Read @notes.md");
    let session = room.session.as_str();
    let review = |app: &mut Follower, tool: &str| {
        let params = json!({"project_id": project, "session_id": session, "tool": tool});
        app.value("tasks.review", params)
    };
    let begin = |app: &mut Follower, confirmation: &Value, tool: &str| {
        let params = json!({
            "project": project, "session": session, "confirmation": confirmation, "tool": tool,
            "brief": "As in @~/x.",
        });
        app.try_run("test.start", params)
    };
    let one = review(&mut app, TOOL);
    assert_eq!(one["tool"], TOOL);
    let left = app.leave_out(&one, &in_review(&one)[0], false);
    assert_eq!(left["tool"], TOOL);
    let confirmed = app.confirm(&left).expect("confirms");
    assert_eq!(confirmed["tool"], TOOL);
    let confirmation = &confirmed["confirmation_id"];
    // Somebody has chosen another one since, and then this one again.
    let begun = begin(&mut app, confirmation, OTHER_TOOL);
    assert_eq!(begun, Err("tasks_changed".to_owned()));
    let begun = begin(&mut app, confirmation, TOOL);
    assert_eq!(begun, Err("preview_over".to_owned()));
    assert_eq!(app.number("SELECT count(*) FROM coding_run"), 0);

    // The tasks need not be read again for it. The text is the same but for what
    // this tool could take for a file to read.
    let other = review(&mut app, OTHER_TOOL);
    assert_eq!(
        (marks(&other), told(&other)),
        (vec!["#1 same seen".to_owned()], vec![])
    );
    let (text, plain) = (other["text"].as_str(), one["text"].as_str());
    let (text, plain) = (text.expect("a text"), plain.expect("a text"));
    assert!(plain.contains("Read @notes.md"), "{plain}");
    assert_eq!(text, plain.replace('@', "<U+0040>"));
    let confirmed = app.confirm(&other).expect("confirms");
    // Looking at it for the first one again does not end it.
    assert_eq!(marks(&review(&mut app, TOOL)), ["#1 same seen"]);
    let begun = begin(&mut app, &confirmed["confirmation_id"], OTHER_TOOL);
    let begun = begun.expect("starts");
    let got = begun["got"].as_str().expect("a text");
    assert!(
        got.contains("As in <U+0040>~/x.") && got.ends_with(text),
        "{got}"
    );
    assert_eq!(app.of_run(&begun["run"])["text"], begun["got"]);

    // Also when the text would be the same for both.
    app.add(project, "Two");
    let confirmed = app.confirmed(project).into();
    let begun = begin(&mut app, &confirmed, TOOL_LIKE_IT);
    assert_eq!(begun, Err("tasks_changed".to_owned()));
    let like_it = review(&mut app, TOOL_LIKE_IT);
    assert_eq!(like_it["text"], review(&mut app, TOOL)["text"]);

    // Nothing is made for a tool that there is not.
    let params = json!({"project_id": project, "session_id": session, "tool": "x"});
    assert_eq!(app.code("tasks.review", params), "tool_unknown");
    let begun = begin(&mut app, &Value::Null, "x");
    assert_eq!(begun, Err("tool_unknown".to_owned()));
}

/// What came from a thread that was let go is not in a build.
#[test]
fn set_aside_is_not_in_it() {
    let engine = start();
    let mut app = Follower::enter(&engine);
    let room = room(&mut app, &["ana"]);
    let (project, session) = (room.project.as_str(), room.session.as_str());
    app.add(project, "One");
    let said = app.says(session, None, "Let us see.");
    let thread = app.fork(session, None, &said);
    app.says(session, Some(&thread), &with_list(&[&line("Two")]));
    let found = first(&mut app, project);
    let two = id(&app.accept(&found).expect("accepts"));
    let after = json!({"task_id": two, "after": [id(&app.list(project)["tasks"][0])]});
    app.value("tasks.set_deps", after);
    let (review, confirmation) = (app.review(project), app.confirmed(project));
    app.value("thread.discard", json!({"id": thread}));
    let begun = app.begin(project, Some(&confirmation));
    assert_eq!(begun, Err("tasks_changed".to_owned()));
    let again = app.confirm(&review).expect("an answer");
    assert_eq!(told(&again), [(2, "removed".to_owned())]);
    assert_eq!(shown(&again["set_aside"]), ["#2 Two (open)"]);
    assert_eq!(again["left_out"], json!([]));
    assert!(!again["text"].as_str().expect("a text").contains("Two"));
    app.value("thread.restore", json!({"id": thread}));
    assert_eq!(in_review(&app.review(project)).len(), 2);
}

/// The marks of a review, as `#number since_last seen`.
fn marks(review: &Value) -> Vec<String> {
    let tasks = review["tasks"].as_array().expect("a list").iter();
    let marks = tasks.map(|it| {
        let since = it["since_last"].as_str().expect("a mark");
        let seen = if it["seen"] == true { " seen" } else { "" };
        format!("#{} {since}{seen}", it["task"]["number"])
    });
    marks.collect()
}

#[test]
fn confirm_after_void_unchanged_seen() {
    let engine = start();
    let mut app = Follower::enter(&engine);
    let room = room(&mut app, &["ana"]);
    let project = room.project.as_str();
    let tasks = ["One", "Two", "Three"].map(|it| id(&app.add(project, it)));
    let edit = |app: &mut Follower, task: &str, revision: u32| {
        let mut params = at(task, revision);
        params["title"] = format!("Now {revision}").into();
        params["details"] = "".into();
        params["done_when"] = "".into();
        app.value("tasks.edit", params);
    };
    let review = app.review(project);
    assert_eq!(marks(&review), ["#1 new", "#2 new", "#3 new"]);

    // What changed while the user was looking.
    edit(&mut app, &tasks[0], 1);
    let again = app.confirm(&review).expect("an answer");
    assert_eq!(marks(&again), ["#1 new", "#2 new seen", "#3 new seen"]);

    // A start that failed, in each of the ways.
    for (round, fails) in ["spawn", "setup"].iter().enumerate() {
        let confirmation = app.confirmed(project);
        let begun = app.begin_with(project, Some(&confirmation), None, fails);
        begun.expect("comes back");
        assert_eq!(state(&mut app, &confirmation), "void not_started");
        let refused = app.begin(project, Some(&confirmation));
        assert_eq!(refused, Err("preview_over".to_owned()));
        edit(
            &mut app,
            &tasks[1],
            u32::try_from(round).expect("small") + 1,
        );
        let marks = marks(&app.review(project));
        assert_eq!(
            marks,
            ["#1 same seen", "#2 changed", "#3 same seen"],
            "{fails}"
        );
    }

    // One that nobody started anything with.
    let confirmation = app.confirmed(project);
    app.call("fake.let_pass", json!({"minutes": 31}));
    edit(&mut app, &tasks[2], 1);
    let review = app.review(project);
    assert_eq!(
        marks(&review),
        ["#1 same seen", "#2 same seen", "#3 changed"]
    );
    assert_eq!(state(&mut app, &confirmation), "void over");
    let of_the_list = ids(&app.list(project)["tasks"]);
    assert_eq!(in_review(&review), of_the_list);

    // After a build that began, all of them have to be read again.
    let confirmation = app.confirmed(project);
    app.begin(project, Some(&confirmation)).expect("starts");
    let next = id(&app.add(project, "Next"));
    let review = app.review(project);
    assert_eq!(marks(&review), ["#4 new"]);
    assert_eq!(in_review(&review), [next]);
}
