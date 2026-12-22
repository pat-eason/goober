//! With what was said in a session goes its plan, and no task gets lost.

mod chat;
mod common;
mod delivery;
mod tasks;
mod workspace;

use chat::Talk;
use delivery::Follower;
use serde_json::{Value, json};
use tasks::{Build, Plan, ids, in_review, line, room, start, with_list};
use workspace::{App, Canary, files_with, id};

fn counts(app: &mut Follower, session: &str) -> Value {
    app.value("tasks.counts", json!({"of": "session", "id": session}))
}

fn purge(app: &mut Follower, session: &str) -> Value {
    let purged = app.value("session.purge", json!({"id": session}));
    purged["tasks"].clone()
}

/// The tasks in a scope, those that wait to be accepted too.
fn all_in(app: &mut Follower, project: &str, scope: Value) -> Vec<String> {
    let list = app.list_in(project, &scope);
    [ids(&list["tasks"]), ids(&list["suggestions"])].concat()
}

/// The events that say that a task left a plan, as the task and what is in them.
fn left(app: &mut Follower, since: u64) -> Vec<(String, Value)> {
    let sql = format!(
        "SELECT entity_id, payload FROM events
         WHERE kind = 'task.moved' AND seq > {since} ORDER BY seq"
    );
    let parse = |text: &str| serde_json::from_str(text).expect("parses");
    let rows = app.query(&sql).into_iter();
    rows.map(|row| (row[0].clone(), parse(&row[1]))).collect()
}

#[test]
fn session_purge_plan() {
    let engine = start();
    let mut app = Follower::enter(&engine);
    let room = room(&mut app, &["ana"]);
    let (project, one) = (room.project.as_str(), room.session.as_str());
    let two = app.session(project);
    let lines = ["Stays", "Went away", "Asked for", "Skipped", "Waits"].map(line);
    let lines: Vec<_> = lines.iter().map(String::as_str).collect();
    let message = app.says(one, None, &with_list(&lines));
    app.says(&two, None, &with_list(&[&line("Came in")]));
    let found = app.list(project)["suggestions"].clone();
    let [stays, away, asked, skipped, waits, came] = [0, 1, 2, 3, 4, 5].map(|at| id(&found[at]));
    for at in [0, 1, 2, 5] {
        app.accept(&found[at]).expect("accepts");
    }
    app.value("tasks.drop", json!({"task_id": skipped, "revision": 1}));
    app.move_to(&away, Some(&two)).expect("moves");
    app.move_to(&came, Some(one)).expect("moves");
    let by_hand = id(&app.add_to(project, Some(one), "By hand"));
    let run = json!({"session": one, "brief": "Go", "tasks": [asked]});
    app.call("test.hand_off", run);

    // A message is not a plan.
    let purged = app.value("message.purge", json!({"id": message}));
    assert_eq!(purged["tasks"]["left_without_plan"], 0);
    assert_eq!(
        all_in(&mut app, project, json!({"session": one})),
        [&*stays, &asked, &came, &by_hand]
    );
    assert_eq!(app.task(&waits)["state"], "dropped");
    let [never, taken] = [Canary::new(), Canary::new()];
    app.says(one, None, &with_list(&[&line(&never.0), &line(&taken.0)]));
    let found = app.list(project)["suggestions"].clone();
    let (never_task, taken_task) = (id(&found[0]), id(&found[1]));
    app.accept(&found[1]).expect("accepts");
    app.move_to(&taken_task, Some(&two)).expect("moves");

    assert_eq!(counts(&mut app, one)["in_plan"], 4);
    assert_eq!(counts(&mut app, &two)["in_plan"], 2);
    let before = app.list(project)["tasks"].clone();
    let since = app.number("SELECT max(seq) FROM events");
    let purged = app.value("session.purge", json!({"id": one}));
    // What was never accepted is deleted. A task that was is named, in whatever plan
    // it is.
    assert_eq!(
        purged["tasks"],
        json!({"suggestions": 1, "kept": 4, "left_without_plan": 4})
    );
    let copies = purged["copies"].as_array().expect("a list").iter();
    let copies: Vec<_> = copies.filter(|it| it["kind"] == "task").map(id).collect();
    assert_eq!(copies, [&*stays, &away, &asked, &taken_task]);
    let files = |canary| files_with(&engine.data_dir(), &[canary]);
    assert_eq!(files(&never), [""; 0]);
    assert!(!files(&taken).is_empty());
    assert_eq!(all_in(&mut app, project, json!({"session": one})), [""; 0]);
    let nowhere = all_in(&mut app, project, json!("none"));
    assert_eq!(nowhere, [&*stays, &asked, &came, &by_hand]);
    assert_eq!(
        all_in(&mut app, project, json!({"session": two})),
        [&*away, &taken_task]
    );
    assert_eq!(counts(&mut app, one)["in_plan"], 0);

    // Nothing else about them is different. Where they came from is still known.
    let after = app.list(project)["tasks"].clone();
    for (before, after) in before
        .as_array()
        .into_iter()
        .flatten()
        .zip(after.as_array().expect("a list"))
    {
        for same in [
            "id",
            "number",
            "state",
            "revision",
            "title",
            "position",
            "session_id",
        ] {
            assert_eq!(before[same], after[same], "{same}");
        }
    }
    assert_eq!(app.task(&stays)["session_id"], *one);

    // One event for each, also of those that nobody sees any more. Only ids in them.
    let events = left(&mut app, since);
    let mut moved: Vec<_> = events.iter().map(|it| it.0.as_str()).collect();
    moved.sort_unstable();
    let all = [
        &stays,
        &asked,
        &skipped,
        &waits,
        &came,
        &by_hand,
        &never_task,
    ];
    let mut all = all.map(String::as_str);
    all.sort_unstable();
    assert_eq!(moved, all);
    for (_, payload) in &events {
        assert_eq!(
            payload["data"],
            json!({"project_id": project, "from_session": one, "to_session": null})
        );
    }

    // They can be used again, and another purge has nothing to do.
    let since = app.number("SELECT max(seq) FROM events");
    assert_eq!(purge(&mut app, one)["left_without_plan"], 0);
    assert_eq!(left(&mut app, since).len(), 0);
    assert_eq!(
        app.review_of(project, &two)["outside_scope"],
        json!({"other_sessions": 0, "no_session": 3})
    );
    app.move_to(&stays, Some(&two)).expect("moves");
    let review = app.review_of(project, &two);
    assert_eq!(in_review(&review), [stays, away, taken_task]);
    assert_eq!(app.call("test.rebuild", json!({})), true);
    assert_eq!(app.task(&came)["plan_session_id"], Value::Null);
}

/// A session in which nothing was said can have a plan too.
#[test]
fn purge_clears_plan() {
    let engine = start();
    let mut app = Follower::enter(&engine);
    let room = room(&mut app, &["ana"]);
    let (project, one) = (room.project.as_str(), room.session.as_str());
    let two = app.session(project);
    let canary = Canary::new();
    let task = id(&app.add_to(project, Some(&two), &canary.0));
    app.add_to(project, Some(one), "Of the other");
    let of_one = app.confirmed_of(project, one);
    let of_two = app.confirmed_of(project, &two);
    let nothing =
        json!({"waiting": 0, "accepted": 0, "open": 0, "open_elsewhere": 0, "in_plan": 1});
    assert_eq!(counts(&mut app, &two), nothing);

    assert_eq!(
        purge(&mut app, &two),
        json!({"suggestions": 0, "kept": 0, "left_without_plan": 1})
    );
    assert_eq!(all_in(&mut app, project, json!("none")), [&*task]);
    assert_eq!(app.task(&task)["title"]["text"], *canary.0);
    assert!(!files_with(&engine.data_dir(), &[&canary]).is_empty());
    assert_eq!(app.call("test.rebuild", json!({})), true);
    assert_eq!(all_in(&mut app, project, json!("none")), [&*task]);

    // What was confirmed there starts nothing any more, and the other one does.
    let begun = app.begin_of(project, &two, Some(&of_two));
    assert_eq!(begun, Err("tasks_changed".to_owned()));
    assert_eq!(app.number("SELECT count(*) FROM coding_run"), 0);
    app.begin_of(project, one, Some(&of_one)).expect("starts");
    // Without a plan there is nothing to confirm, so it can begin without tasks.
    let review = app.review_of(project, &two);
    assert_eq!(review["problem"], "no_tasks");
    app.begin_of(project, &two, None).expect("starts");
    assert_eq!(app.task(&task)["state"], "open");
}
