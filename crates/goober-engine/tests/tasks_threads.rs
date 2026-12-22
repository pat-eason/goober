//! Tasks and the conversations they come from: several sessions, threads that
//! come back or are let go, and threads that the user wants back.

mod chat;
mod common;
mod delivery;
mod tasks;
mod workspace;

use chat::Talk;
use delivery::Follower;
use serde_json::{Value, json};
use tasks::{Plan, first, line, room, start, with_list};
use workspace::{App, id};

#[test]
fn tasks_two_sessions_threads() {
    let engine = start();
    let mut app = Follower::enter(&engine);
    let room = room(&mut app, &["ana"]);
    let (project, one) = (room.project.as_str(), room.session.as_str());
    let two = app.session(project);
    app.says(
        one,
        None,
        &with_list(&["Clean the cache | a | done when: x"]),
    );
    app.says(
        &two,
        None,
        &with_list(&["clean  THE cache | b | done when: x"]),
    );
    let cyrillic = "\u{441}lean the \u{441}ache | c | done when: x";
    app.says(&two, None, &with_list(&[cyrillic]));
    let list = app.list(project);
    let found = list["suggestions"].as_array().expect("a list");
    let of = |field: &str| found.iter().map(|it| it[field].clone()).collect::<Vec<_>>();
    assert_eq!(of("session_id"), [one, &*two, &*two]);
    assert_eq!(of("same_title"), [json!([2]), json!([1]), json!([])]);
    assert_eq!(of("similar_title"), [json!([3]), json!([3]), json!([1, 2])]);

    let hello = id(&app.page(one)["messages"][0]);
    // Merged: everything stays, with where it came from.
    let thread = app.fork(one, None, &hello);
    let lines = [line("Plant"), line("Water")];
    app.says(one, Some(&thread), &with_list(&[&lines[0], &lines[1]]));
    let found = app.list(project)["suggestions"][3].clone();
    let task = app.accept(&found).expect("accepts");
    assert_eq!(
        (&task["thread_id"], &task["thread_status"]),
        (&json!(thread), &json!("open"))
    );
    let counted = app.value("tasks.counts", json!({"of": "thread", "id": thread}));
    assert_eq!(
        counted,
        json!({"waiting": 1, "accepted": 1, "open": 1, "open_elsewhere": 0, "in_plan": 0})
    );
    app.merge(&thread, json!({"mode": "recap", "text": "Good"}))
        .expect("merges");
    let after = app.task(&id(&task));
    assert_eq!(after["thread_status"], "merged");
    assert_eq!(after["set_aside"], false);
    assert_eq!(
        app.waiting(project).last().expect("one"),
        "#5 Water (suggested)"
    );

    // Let go: what waited is skipped, and what is open is set aside.
    let thread = app.fork(one, None, &hello);
    let lines = [line("Dig"), line("Sow"), line("Reap"), line("Rest")];
    let lines: Vec<_> = lines.iter().map(String::as_str).collect();
    app.says(one, Some(&thread), &with_list(&lines));
    let waiting = app.list(project)["suggestions"].clone();
    let dug = app.accept(&waiting[4]).expect("accepts");
    let sown = app.accept(&waiting[5]).expect("accepts");
    let reaped = app.accept(&waiting[6]).expect("accepts");
    app.value(
        "tasks.mark_done",
        json!({"task_id": reaped["id"], "revision": 1}),
    );
    app.value("thread.discard", json!({"id": thread}));
    assert_eq!(app.dropped(project), ["#9 Rest (dropped)"]);
    for (task, aside) in [
        (&dug, true),
        (&sown, true),
        (&reaped, false),
        (&task, false),
    ] {
        assert_eq!(app.task(&id(task))["set_aside"], aside, "{task}");
    }
    // One by one, or all with the thread.
    let back = app.value("tasks.restore", json!({"id": dug["id"]}));
    assert_eq!(
        (&back["set_aside"], &back["state"]),
        (&json!(false), &json!("open"))
    );
    let restored = app.value("thread.restore", json!({"id": thread}));
    assert_eq!(restored["tasks"], 1);
    assert_eq!(app.task(&id(&sown))["set_aside"], false);
    assert_eq!(app.dropped(project), ["#9 Rest (dropped)"], "still skipped");
    assert_eq!(app.call("test.rebuild", json!({})), true);
}

/// A message is stored first and read in the moment after. What happened in
/// between counts.
#[test]
fn suggest_after_the_thread_was_let_go() {
    let engine = start();
    let mut app = Follower::enter(&engine);
    let room = room(&mut app, &["ana"]);
    let said = app.says(&room.session, None, "Hello.");
    let thread = app.fork(&room.session, None, &said);
    app.run("fake.tasks", json!({"fault": "fail"}));
    let dig = app.says(&room.session, Some(&thread), &with_list(&[&line("Dig")]));
    let sow = app.says(&room.session, Some(&thread), &with_list(&[&line("Sow")]));
    let read = |app: &mut Follower, message: &str| {
        app.run("fake.tasks", json!({"fault": "none", "read": message}));
        app.waiting(&room.project)
    };
    app.value("thread.discard", json!({"id": thread}));
    assert_eq!(read(&mut app, &dig), [""; 0]);
    app.value("thread.restore", json!({"id": thread}));
    app.value("message.purge", json!({"id": dig}));
    assert_eq!(read(&mut app, &dig), [""; 0]);
    assert_eq!(read(&mut app, &sow), ["#1 Sow (suggested)"]);
    // Read once, whatever became of it.
    let found = first(&mut app, &room.project);
    app.value("thread.discard", json!({"id": thread}));
    assert_eq!(app.accept(&found), Err("suggestion_stale".to_owned()));
    app.value("thread.restore", json!({"id": thread}));
    assert_eq!(read(&mut app, &sow), [""; 0]);
    // Only the two that were made to fail did.
    assert_eq!(engine.log().matches("were not read").count(), 2);
}

#[test]
fn thread_restore() {
    let engine = start();
    let mut app = Follower::enter(&engine);
    let room = room(&mut app, &["ana"]);
    let session = room.session.as_str();
    let said = app.says(session, None, "Hello.");
    let parent = app.fork(session, None, &said);
    let above = app.says(session, Some(&parent), "In the parent.");
    let thread = app.fork(session, Some(&parent), &above);
    let here = app.says(session, Some(&thread), "In the thread.");
    let child = app.fork(session, Some(&thread), &here);
    app.says(session, Some(&child), "In the child.");

    let seen = |app: &mut Follower, thread: &str| {
        (
            app.view(session, Some(thread)),
            app.lines_in(session, thread),
        )
    };
    let threads = [&parent, &thread, &child];
    let before = threads.map(|it| seen(&mut app, it));
    let open = app.code("thread.restore", json!({"id": thread}));
    assert_eq!(open, "thread_not_discarded");
    app.value("thread.discard", json!({"id": thread}));
    let restored = app.value("thread.restore", json!({"id": thread}));
    assert_eq!(restored["thread"]["status"], "open");
    assert_eq!(restored["thread"]["merge_mode"], Value::Null);
    assert_eq!(
        (&restored["into"]["id"], &restored["rerouted"]),
        (&json!(parent), &json!(false))
    );
    assert_eq!(threads.map(|it| seen(&mut app, it)), before);
    assert_eq!(
        app.value("thread.get", json!({"id": child}))["status"],
        "open"
    );
    // It goes on as any other.
    app.says(session, Some(&thread), "And on.");

    // Its parent has gone back meanwhile, so it belongs further up.
    app.value("thread.discard", json!({"id": thread}));
    app.merge(&parent, json!({"mode": "recap", "text": "The parent"}))
        .expect("merges");
    let restored = app.value("thread.restore", json!({"id": thread}));
    assert_eq!(
        (&restored["into"], &restored["rerouted"]),
        (&Value::Null, &json!(true))
    );
    let preview = app.value("thread.merge.preview", json!({"id": thread}));
    assert_eq!(preview["into"], Value::Null);

    // What left something elsewhere stays over.
    app.merge(&child, json!({"mode": "handoff", "text": "A note"}))
        .expect("hands off");
    let events = app.number("SELECT count(*) FROM events");
    for over in [&parent, &child] {
        let code = app.code("thread.restore", json!({"id": over}));
        assert_eq!(code, "thread_not_discarded");
    }
    assert_eq!(
        app.code("thread.restore", json!({"id": session})),
        "thread_not_found"
    );
    assert_eq!(app.number("SELECT count(*) FROM events"), events);
    assert_eq!(app.call("test.rebuild", json!({})), true);
}
