//! A build gets the plan of one session, and a yes to one plan is nothing for
//! another.

mod chat;
mod common;
mod delivery;
mod tasks;
mod workspace;

use std::fs;
use std::path::Path;

use chat::Talk;
use common::Engine;
use delivery::Follower;
use serde_json::{Value, json};
use tasks::{Build, Plan, first, in_review, line, room, start, with_list};
use workspace::{App, id};

fn of(session: &str) -> Value {
    json!({"session": session})
}

fn at(task: &Value) -> Value {
    json!({"task_id": task["id"], "revision": task["revision"]})
}

fn refused<T>(code: &str) -> Result<T, String> {
    Err(code.to_owned())
}

/// Two sessions of a project with two tasks each, in turns: 1 and 3 are of the
/// first one, 2 and 4 of the second.
struct Two {
    project: String,
    one: String,
    two: String,
    tasks: [String; 4],
    _dir: tempfile::TempDir,
}

fn two(app: &mut Follower) -> Two {
    let room = room(app, &["ana"]);
    let second = app.session(&room.project);
    let mut add = |session: &str, title: &str| id(&app.add_to(&room.project, Some(session), title));
    let tasks = [
        add(&room.session, "First of one"),
        add(&second, "First of two"),
        add(&room.session, "Second of one"),
        add(&second, "Second of two"),
    ];
    Two {
        project: room.project,
        one: room.session,
        two: second,
        tasks,
        _dir: room.dir,
    }
}

fn started() -> (Engine, Follower, Two) {
    let engine = start();
    let mut app = Follower::enter(&engine);
    let it = two(&mut app);
    (engine, app, it)
}

fn runs(app: &mut Follower) -> u64 {
    app.number("SELECT count(*) FROM coding_run")
        + app.number("SELECT count(*) FROM task_kickoff")
        + app.number("SELECT count(*) FROM events WHERE kind = 'tasks.kickoff'")
}

fn state(app: &mut Follower, confirmation: &str) -> String {
    let sql = format!(
        "SELECT state || coalesce(' ' || void_code, '') FROM task_confirmation
         WHERE id = '{confirmation}'"
    );
    app.query(&sql)[0][0].clone()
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

fn edit(app: &mut Follower, task: &str, title: &str) {
    let mut params = at(&app.task(task));
    params["title"] = title.into();
    params["details"] = "".into();
    params["done_when"] = "".into();
    app.value("tasks.edit", params);
}

/// Change the order: the task goes before the other one.
fn put_before(app: &mut Follower, task: &str, before: &str) {
    let params = json!({"task_id": task, "before_task_id": before});
    app.value("tasks.reorder", params);
}

#[test]
fn review_is_of_one_session() {
    let (_engine, mut app, it) = started();
    app.add_to(&it.project, None, "Nowhere");
    put_before(&mut app, &it.tasks[2], &it.tasks[0]);
    let review = app.review_of(&it.project, &it.one);
    assert_eq!(review["session_id"], *it.one);
    assert_eq!(
        in_review(&review),
        [it.tasks[2].clone(), it.tasks[0].clone()]
    );
    assert_eq!(
        review["outside_scope"],
        json!({"other_sessions": 2, "no_session": 1})
    );
    let text = review["text"].as_str().expect("a text");
    assert!(!text.contains("of two") && !text.contains("Nowhere"));
    let confirmed = app.confirm(&review).expect("confirms");
    assert_eq!(
        (&confirmed["session_id"], &confirmed["tasks"]),
        (&json!(it.one), &json!(2))
    );
    // The text of the user's is what both of the steps give.
    let begun = app
        .begin_of(&it.project, &it.one, confirmed["confirmation_id"].as_str())
        .expect("starts");
    assert_eq!(begun["shown"], begun["got"]);
    let got = begun["got"].as_str().expect("a text");
    assert!(got.ends_with(&format!("\n{text}")), "{got}");
    let run = format!(
        "SELECT session_id FROM coding_run WHERE id = '{}'",
        begun["run"].as_str().expect("an id")
    );
    assert_eq!(app.query(&run), [[it.one.clone()]]);
    // Those of the other plan are as open as before.
    let of_two = app.list_in(&it.project, &of(&it.two));
    let states = of_two["tasks"].as_array().expect("a list").iter();
    assert!(states.clone().count() == 2 && states.clone().all(|it| it["state"] == "open"));
    // What was left out stays in its own review as well.
    let review = app.review_of(&it.project, &it.two);
    let without = app.leave_out(&review, &it.tasks[1], true);
    assert_eq!(in_review(&without), [it.tasks[3].clone()]);
    assert_eq!(without["session_id"], *it.two);
    let params = json!({
        "review_id": without["review_id"], "task_id": it.tasks[0], "leave_out": true,
    });
    assert_eq!(app.code("tasks.leave_out", params), "task_not_found");
    let confirmed = app.confirm(&without).expect("confirms");
    assert_eq!(confirmed["session_id"], *it.two);
}

/// Whatever goes on in the plan of another session is nothing for this one. What
/// changes in this plan is in the table of `tasksc_confirm.rs`.
#[test]
fn confirm_bound_to_session() {
    let (_engine, mut app, it) = started();
    let project = it.project.as_str();
    let review = app.review_of(project, &it.one);
    let early = app.review_of(project, &it.one);
    let confirmation = app.confirm(&early).expect("confirms")["confirmation_id"].clone();
    let confirmation = confirmation.as_str().expect("an id").to_owned();
    let three = app.session(project);

    app.move_to(&it.tasks[1], Some(&three)).expect("moves");
    app.move_to(&it.tasks[1], None).expect("moves");
    app.move_to(&it.tasks[1], Some(&it.two)).expect("moves");
    edit(&mut app, &it.tasks[1], "Something else");
    app.add_to(project, Some(&it.two), "One more");
    app.says(&it.two, None, &with_list(&[&line("Suggested")]));
    let waits = first(&mut app, project);
    app.accept(&waits).expect("accepts");
    let last = app.task(&it.tasks[3]);
    app.value("tasks.mark_done", at(&last));
    let of_two = app.confirmed_of(project, &it.two);
    // The order is that of the project. Here it is the same for this plan.
    put_before(&mut app, &it.tasks[1], &it.tasks[0]);
    app.value("session.close", json!({"id": three}));

    // Two reviews were on screen. The yes to the second one is still good, and so is
    // the first one, for a yes that replaces it.
    assert_eq!(state(&mut app, &confirmation), "confirmed");
    let text = app.call(
        "test.text",
        json!({"project": project, "session": it.one, "confirmation": confirmation}),
    );
    assert_eq!(text, review["text"]);
    let begun = app.begin_of(project, &it.one, Some(&confirmation));
    begun.expect("starts");
    assert_eq!(state(&mut app, &of_two), "confirmed");

    let (_engine, mut app, it) = started();
    let review = app.review_of(&it.project, &it.one);
    app.move_to(&it.tasks[1], None).expect("moves");
    app.confirmed_of(&it.project, &it.two);
    put_before(&mut app, &it.tasks[3], &it.tasks[0]);
    let confirmed = app.confirm(&review).expect("confirms");
    assert_eq!(confirmed["outcome"], "confirmed", "{confirmed}");
}

/// It is compared with what the user has seen, and not with whether something has
/// happened. Unless somebody has found it different: then it is over.
#[test]
fn confirm_bound_to_what_was_seen() {
    let (_engine, mut app, it) = started();
    let project = it.project.as_str();
    let start =
        |app: &mut Follower, confirmation: &str| app.begin_of(project, &it.one, Some(confirmation));
    let (task, away) = (&it.tasks[2], Some(&*it.two));

    // Out and back with nothing in between, for the yes and for the start.
    let review = app.review_of(project, &it.one);
    app.move_to(task, away).expect("moves");
    app.move_to(task, Some(&it.one)).expect("moves");
    let confirmed = app.confirm(&review).expect("confirms");
    assert_eq!(confirmed["outcome"], "confirmed");
    let confirmation = confirmed["confirmation_id"].as_str().expect("an id");

    // With a start in between that was refused.
    app.move_to(task, away).expect("moves");
    assert_eq!(start(&mut app, confirmation), refused("tasks_changed"));
    app.move_to(task, Some(&it.one)).expect("moves");
    assert_eq!(start(&mut app, confirmation), refused("preview_over"));
    assert_eq!(runs(&mut app), 0);
    // The same when somebody has looked at a review in between.
    let confirmation = app.confirmed_of(project, &it.one);
    app.move_to(task, away).expect("moves");
    app.review_of(project, &it.one);
    app.move_to(task, Some(&it.one)).expect("moves");
    assert_eq!(start(&mut app, &confirmation), refused("preview_over"));

    // Another order in the plan is another thing to ask for.
    let confirmation = app.confirmed_of(project, &it.one);
    put_before(&mut app, task, &it.tasks[0]);
    assert_eq!(start(&mut app, &confirmation), refused("tasks_changed"));
    assert_eq!(runs(&mut app), 0);

    let review = app.review_of(project, &it.one);
    let confirmation = app.confirm(&review).expect("confirms")["confirmation_id"].clone();
    let confirmation = confirmation.as_str().expect("an id");
    app.move_to(task, away).expect("moves");
    app.move_to(task, Some(&it.one)).expect("moves");
    put_before(&mut app, &it.tasks[1], task);
    let begun = start(&mut app, confirmation).expect("starts");
    let (got, text) = (begun["got"].as_str(), review["text"].as_str());
    assert!(
        got.expect("a text").ends_with(text.expect("a text")),
        "{begun}"
    );
}

/// What was confirmed in one session starts nothing in another, and is not lost
/// when somebody tries. Nor does it start a run that is stored as another's.
#[test]
fn start_knows_session() {
    let (_engine, mut app, it) = started();
    let project = it.project.as_str();
    let confirmation = app.confirmed_of(project, &it.one);
    let other = refused("confirmation_other_session");
    assert_eq!(app.begin_of(project, &it.two, Some(&confirmation)), other);
    // Also when nobody has asked for the text before.
    let mut params = json!({
        "project": project, "session": it.two, "confirmation": confirmation, "was_shown": true,
    });
    assert_eq!(
        app.code("test.start", params.clone()),
        "confirmation_other_session"
    );
    // Whoever gives up in another session does not take it away either.
    params["was_shown"] = false.into();
    params["fails"] = "setup".into();
    assert_eq!(
        app.code("test.start", params.clone()),
        "confirmation_other_session"
    );
    params["was_shown"] = true.into();
    app.call("test.start", params);
    // Nobody looks at the tasks for that. They are not what was confirmed at this
    // moment, and a look would have ended it.
    app.move_to(&it.tasks[0], None).expect("moves");
    assert_eq!(app.begin_of(project, &it.two, Some(&confirmation)), other);
    app.move_to(&it.tasks[0], Some(&it.one)).expect("moves");
    assert_eq!(state(&mut app, &confirmation), "confirmed");
    assert_eq!(runs(&mut app), 0);

    // A run that is stored with the wrong session, or with none.
    let foreign = json!({"session": it.two});
    for stored in [foreign.clone(), json!("none")] {
        for asks in [Some(&*confirmation), None] {
            let empty = app.session(project);
            let session = if asks.is_some() { &it.one } else { &empty };
            let stored = match (asks, &stored) {
                (None, Value::Object(_)) => json!({"session": it.one}),
                _ => stored.clone(),
            };
            let params = json!({
                "project": project, "session": session, "confirmation": asks,
                "stored_with": stored,
            });
            assert_eq!(app.code("test.start", params), "internal", "{stored}");
            assert_eq!(runs(&mut app), 0, "{stored}");
        }
    }
    let begun = app.begin_of(project, &it.one, Some(&confirmation));
    let run = begun.expect("starts")["run"].clone();
    let kickoff =
        app.query("SELECT payload FROM events WHERE kind IN ('tasks.confirmed', 'tasks.kickoff')");
    assert_eq!(kickoff.len(), 2);
    for event in kickoff {
        let payload: Value = serde_json::from_str(&event[0]).expect("parses");
        assert_eq!(payload["data"]["session_id"], *it.one);
    }
    assert_eq!(app.of_run(&run)["tasks"].as_array().map(Vec::len), Some(2));
}

/// A start without tasks asks about its own plan only, and asks again.
#[test]
fn start_without_tasks() {
    let (_engine, mut app, it) = started();
    let project = it.project.as_str();
    let empty = app.session(project);
    assert_eq!(app.begin_of(project, &it.two, None), refused("tasks_open"));
    let begun = app.begin_of(project, &empty, None).expect("starts");
    let got = begun["got"].as_str().expect("a text");
    assert!(got.ends_with("There is no separate task list.\n"));
    assert_eq!(app.of_run(&begun["run"])["skipped"], true);
    let before = runs(&mut app);

    // A task arrives after the user has seen that there is none.
    let mut params = json!({"project": project, "session": empty, "confirmation": null});
    app.call("test.text", params.clone());
    app.move_to(&it.tasks[0], Some(&empty)).expect("moves");
    params["was_shown"] = true.into();
    assert_eq!(app.code("test.start", params.clone()), "tasks_open");
    assert_eq!(runs(&mut app), before);
    // One that is asked for or done is no open one, and neither is one that is set
    // aside.
    let task = app.task(&it.tasks[0]);
    app.value("tasks.mark_done", at(&task));
    let said = app.says(&empty, None, "Hello.");
    let thread = app.fork(&empty, None, &said);
    app.says(&empty, Some(&thread), &with_list(&[&line("Aside")]));
    let waits = first(&mut app, project);
    app.accept(&waits).expect("accepts");
    assert_eq!(app.code("test.start", params.clone()), "tasks_open");
    app.value("thread.discard", json!({"id": thread}));
    app.call("test.start", params);
}

/// Every session has its own yes.
#[test]
fn confirmations_per_session() {
    let (_engine, mut app, it) = started();
    let project = it.project.as_str();
    let one = app.confirmed_of(project, &it.one);
    let two = app.confirmed_of(project, &it.two);
    assert_eq!(state(&mut app, &one), "confirmed");
    assert_eq!(state(&mut app, &two), "confirmed");
    // A second one for the same plan replaces the first, and not that of another.
    let again = app.confirmed_of(project, &it.one);
    assert_eq!(state(&mut app, &one), "void replaced");
    assert_eq!(state(&mut app, &two), "confirmed");
    // A look at one plan does not end what is over in another.
    app.call("fake.let_pass", json!({"minutes": 20}));
    let of_three = app.confirmed_of(project, &it.two);
    app.call("fake.let_pass", json!({"minutes": 11}));
    app.review_of(project, &it.two);
    assert_eq!(state(&mut app, &again), "confirmed");
    assert_eq!(state(&mut app, &of_three), "confirmed");
    app.review_of(project, &it.one);
    assert_eq!(state(&mut app, &again), "void over");

    let one = app.confirmed_of(project, &it.one);
    app.begin_of(project, &it.two, Some(&of_three))
        .expect("starts");
    app.begin_of(project, &it.one, Some(&one)).expect("starts");
    assert_eq!(state(&mut app, &of_three), "used");
    assert_eq!(state(&mut app, &one), "used");

    // What the user read in one plan was not read in another.
    let (_engine, mut app, it) = started();
    let project = it.project.as_str();
    app.confirmed_of(project, &it.one);
    app.move_to(&it.tasks[0], Some(&it.two)).expect("moves");
    // That yes is the last one of the project, and has this task.
    let review = app.review_of(project, &it.two);
    assert_eq!(marks(&review), ["#1 new", "#2 new", "#4 new"]);
    app.confirmed_of(project, &it.two);
    let mine = app.review_of(project, &it.two);
    assert_eq!(
        marks(&mine),
        ["#1 same seen", "#2 same seen", "#4 same seen"]
    );
    app.move_to(&it.tasks[2], Some(&it.two)).expect("moves");
    let review = app.review_of(project, &it.two);
    assert_eq!(
        marks(&review),
        ["#1 same seen", "#2 same seen", "#3 new", "#4 same seen"]
    );
    let sessions = "SELECT DISTINCT session_id IS NOT NULL FROM task_confirmation";
    assert_eq!(app.query(sessions), [["1"]]);
    assert_eq!(app.call("test.rebuild", json!({})), true);
}

/// A task can come after one of another plan. The tool is told of that only when it
/// gets both.
#[test]
fn cross_plan_dependency() {
    let (_engine, mut app, it) = started();
    let project = it.project.as_str();
    let [_, before, after, _] = &it.tasks;
    let params = json!({"task_id": after, "after": [before]});
    let task = app.value("tasks.set_deps", params);
    let elsewhere = json!([{
        "task_id": before, "number": 2, "state": "open", "plan_session_id": it.two,
    }]);
    assert_eq!(task["after"], json!([before]));
    assert_eq!(task["after_elsewhere"], elsewhere);
    // With a move it can become one of the same plan, and the other way round.
    let label = |task: &str, place: usize, after: &str| {
        format!("\nTask {place} of 2 (id {}{after})\n", &task[18..])
    };
    let review = app.review_of(project, &it.one);
    let text = review["text"].as_str().expect("a text");
    assert!(text.contains(&label(after, 2, "")), "{text}");
    let missing = json!([{
        "task_id": before, "number": 2, "why": "other_plan", "state": "open",
    }]);
    assert_eq!(review["tasks"][1]["after_not_in_build"], missing);
    app.move_to(&it.tasks[3], Some(&it.one)).expect("moves");
    app.move_to(after, Some(&it.two)).expect("moves");
    assert_eq!(app.task(after)["after_elsewhere"], json!([]));
    let review = app.review_of(project, &it.two);
    let text = review["text"].as_str().expect("a text");
    assert!(text.contains(&label(after, 2, ", after 1")), "{text}");
    assert_eq!(review["tasks"][1]["after_not_in_build"], json!([]));
}

/// The coding tool is told nothing of a task that it does not get. So the user is,
/// always.
#[test]
fn no_warning_lost() {
    let engine = start();
    let mut app = Follower::enter(&engine);
    let room = room(&mut app, &["ana"]);
    let (project, one) = (room.project.as_str(), room.session.as_str());
    let two = app.session(project);
    let said = app.says(one, None, "Hello.");
    let thread = app.fork(one, None, &said);
    app.says(one, Some(&thread), &with_list(&[&line("Set aside")]));
    let waits = first(&mut app, project);
    let mut before = vec![id(&app.accept(&waits).expect("accepts"))];
    for (session, title) in [
        (Some(one), "Left out"),
        (Some(&*two), "In another plan"),
        (None, "In no plan"),
        (Some(one), "Asked for"),
        (Some(&*two), "Asked for elsewhere"),
        (Some(one), "Done"),
        (Some(&*two), "Done elsewhere"),
        (Some(one), "In the build"),
    ] {
        before.push(id(&app.add_to(project, session, title)));
    }
    let last = json!({
        "project_id": project, "session_id": one, "title": "After all of them",
        "details": "As in #3", "done_when": "It is there",
    });
    let last = id(&app.value("tasks.add", last));
    app.value("tasks.set_deps", json!({"task_id": last, "after": before}));
    for (session, task) in [(one, &before[4]), (&two, &before[5])] {
        let run = json!({"session": session, "brief": "Go", "tasks": [task]});
        app.call("test.hand_off", run);
    }
    for done in [&before[6], &before[7]] {
        app.value("tasks.mark_done", json!({"task_id": done, "revision": 1}));
    }
    app.value("thread.discard", json!({"id": thread}));

    let review = app.review_of(project, one);
    let review = app.leave_out(&review, &before[1], true);
    assert_eq!(in_review(&review), [before[8].clone(), last.clone()]);
    assert_eq!(review["tasks"][0]["after_not_in_build"], json!([]));
    let missing = |at: usize, why: &str, state: &str| json!({"task_id": before[at], "number": at + 1, "why": why, "state": state});
    assert_eq!(
        review["tasks"][1]["after_not_in_build"],
        json!([
            missing(0, "set_aside", "open"),
            missing(1, "left_out", "open"),
            missing(2, "other_plan", "open"),
            missing(3, "no_plan", "open"),
            missing(4, "asked", "asked"),
            missing(5, "other_plan", "asked"),
        ])
    );
    // On the list of its plan it says which ones are elsewhere, also those that are
    // done.
    let elsewhere = |at: usize, state: &str, plan: Option<&str>| {
        json!({
            "task_id": before[at], "number": at + 1, "state": state, "plan_session_id": plan,
        })
    };
    let task = app.task(&last);
    assert_eq!(task["after"], json!(before));
    assert_eq!(
        task["after_elsewhere"],
        json!([
            elsewhere(2, "open", Some(&two)),
            elsewhere(3, "open", None),
            elsewhere(5, "asked", Some(&two)),
            elsewhere(7, "done", Some(&two)),
        ])
    );

    // The text has nothing of them, neither for the user nor for the tool.
    let text = review["text"].as_str().expect("a text").to_owned();
    let mut shown = text.clone();
    for (number, task) in before.iter().chain([&last]).enumerate() {
        shown = shown.replace(&task[18..], &format!("TASK{:04}", number + 1));
    }
    assert_eq!(shown, include_str!("golden/tasks_one_plan.txt"));
    let confirmed = app.confirm(&review).expect("confirms");
    let begun = app
        .begin_of(project, one, confirmed["confirmation_id"].as_str())
        .expect("starts");
    assert!(begun["got"].as_str().expect("a text").ends_with(&text));
}

/// What a task comes after is part of the yes, also when that is not in the build.
/// Where that is by now is not.
#[test]
fn dependency_ids_in_the_bytes() {
    let (_engine, mut app, it) = started();
    let project = it.project.as_str();
    let three = app.session(project);
    let deps = |app: &mut Follower, after: &[&String]| {
        let params = json!({"task_id": it.tasks[2], "after": after});
        app.value("tasks.set_deps", params);
    };
    // Another window adds one after the user has looked.
    let review = app.review_of(project, &it.one);
    let confirmation = app.confirmed_of(project, &it.one);
    deps(&mut app, &[&it.tasks[1]]);
    let begun = app.begin_of(project, &it.one, Some(&confirmation));
    assert_eq!(begun, refused("tasks_changed"));
    let again = app.confirm(&review).expect("an answer");
    assert_eq!(again["outcome"], "tasks_changed");
    assert_eq!(
        again["changes"],
        json!([{"task_id": it.tasks[2], "number": 3, "what": "dependencies"}])
    );
    let warning = |review: &Value| review["tasks"][1]["after_not_in_build"][0]["why"].clone();
    assert_eq!(warning(&again), "other_plan");

    // The other one goes somewhere else, and is done there.
    let confirmation = app.confirm(&again).expect("confirms")["confirmation_id"].clone();
    app.move_to(&it.tasks[1], Some(&three)).expect("moves");
    app.move_to(&it.tasks[1], None).expect("moves");
    let task = app.task(&it.tasks[1]);
    app.value("tasks.mark_done", at(&task));
    app.call(
        "test.text",
        json!({"project": project, "session": it.one, "confirmation": confirmation}),
    );
    // But not if there is one less.
    deps(&mut app, &[]);
    let begun = app.begin_of(project, &it.one, confirmation.as_str());
    assert_eq!(begun, refused("tasks_changed"));

    // Compared with the last yes, one outside of the build is no change that anybody
    // is told: what was confirmed does not say which ones there were.
    app.move_to(&it.tasks[1], Some(&it.two)).expect("moves");
    edit(&mut app, &it.tasks[1], "Open again");
    deps(&mut app, &[&it.tasks[1]]);
    app.confirmed_of(project, &it.one);
    let review = app.review_of(project, &it.one);
    assert_eq!(marks(&review), ["#1 same seen", "#3 same seen"]);
    assert_eq!(
        (&review["changes"], &warning(&review)),
        (&json!([]), &json!("other_plan"))
    );
}

/// The plan of a session that is closed can be read and emptied, and nothing else.
#[test]
fn closed_session_plan() {
    for (close, name) in [("session.close", "closed"), ("session.archive", "archived")] {
        let (_engine, mut app, it) = started();
        let project = it.project.as_str();
        let review = app.review_of(project, &it.one);
        let left_out = json!({
            "review_id": review["review_id"], "task_id": it.tasks[0], "leave_out": true,
        });
        let confirmation = app.confirmed_of(project, &it.one);
        app.value("session.close", json!({"id": it.one}));
        if name == "archived" {
            app.value(close, json!({"id": it.one}));
        }
        let of_one = app.list_in(project, &of(&it.one));
        assert_eq!(of_one["tasks"].as_array().map(Vec::len), Some(2), "{name}");

        let closed = "session_not_open";
        let moved = app.move_to(&it.tasks[1], Some(&it.one));
        assert_eq!(moved, refused(closed), "{name}");
        let add = json!({"project_id": project, "session_id": it.one, "title": "x"});
        assert_eq!(app.code("tasks.add", add), closed);
        let again = json!({
            "project_id": project, "session_id": it.one, "tool": tasks::kickoff::TOOL,
        });
        assert_eq!(app.code("tasks.review", again), closed);
        assert_eq!(app.code("tasks.leave_out", left_out.clone()), closed);
        assert_eq!(app.confirm(&review), refused(closed));
        let mut start = json!({
            "project": project, "session": it.one, "confirmation": confirmation,
        });
        assert_eq!(app.code("test.text", start.clone()), closed);
        start["was_shown"] = true.into();
        assert_eq!(app.code("test.start", start.clone()), closed);
        let nothing = json!({"project": project, "session": it.one, "confirmation": null});
        assert_eq!(app.code("test.start", nothing), closed);
        assert_eq!(runs(&mut app), 0, "{name}");

        // Open again, it is as good as before.
        app.value("session.reopen", json!({"id": it.one}));
        assert_eq!(state(&mut app, &confirmation), "confirmed");
        app.call("test.start", start);
        app.value("session.close", json!({"id": it.one}));
        let out = app.move_to(&it.tasks[0], Some(&it.two)).expect("moves");
        assert_eq!(out["plan_session_id"], *it.two);
        // An Undo of that would bring it in.
        let back = app.move_to(&it.tasks[0], Some(&it.one));
        assert_eq!(back, refused(closed));
        app.value("session.reopen", json!({"id": it.one}));
        app.move_to(&it.tasks[0], Some(&it.one)).expect("moves");
        app.add_to(project, Some(&it.one), "One more");
        assert_eq!(in_review(&app.review_of(project, &it.one)).len(), 1);
    }
}

/// Nobody reads the tasks for a build without saying whose plan it is, and there is
/// one way to say that.
#[test]
fn set_has_session() {
    let confirm = Path::new(env!("CARGO_MANIFEST_DIR")).join("src/services/tasks/confirm");
    let read = |name: &str| {
        let text = fs::read_to_string(confirm.join(name)).expect("reads");
        let code = text.split("#[cfg(test)]").next();
        code.expect("a part").to_owned()
    };
    let (set, steps, kickoff) = (read("set.rs"), read("mod.rs"), read("kickoff.rs"));
    let calls = |text: &str| -> Vec<String> {
        let calls = text.split("Set::read(").skip(1);
        let second = calls.map(|call| call.split(',').nth(1).expect("two").trim().to_owned());
        second.collect()
    };
    // The one that the user reviews, and then always that of the review or of the
    // confirmation.
    assert_eq!(calls(&steps), ["&plan", "plan", "plan"]);
    // Without tasks, without those that the user leaves out, and what was confirmed.
    assert_eq!(calls(&kickoff), ["plan", "plan", "shown.from.plan()?"]);
    assert_eq!(steps.matches("let plan = old.set.plan()?;").count(), 2);
    assert_eq!(calls(&set), [""; 0]);
    assert_eq!(set.matches("Self::read(db, plan, ").count(), 1);
    // The one query of open tasks for a build.
    let all = [&*set, &steps, &kickoff].concat();
    assert_eq!(all.matches("t.state = 'open'\n").count(), 1);
    assert_eq!(set.matches("t.plan_session_id = ?2").count(), 1);
    // For a review, for a start, and for what is open before one.
    assert_eq!(all.matches("Plan::open(").count(), 3);
    assert_eq!(
        all.matches("Plan {").count(),
        2,
        "its type and its functions"
    );
}
