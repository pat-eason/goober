//! Deleting what tasks say, with the message, the session or the project that it
//! came from.

mod chat;
mod common;
mod delivery;
mod tasks;
mod workspace;

use chat::Talk;
use common::Engine;
use delivery::Follower;
use serde_json::{Value, json};
use tasks::{Plan, room, start, with_list};
use workspace::{App, Canary, files_with, id};

/// Which of these are in a file of the engine's, by their place here.
fn left(engine: &Engine, canaries: &[&Canary]) -> Vec<usize> {
    let is_left = |it: &&Canary| !files_with(&engine.data_dir(), &[it]).is_empty();
    let all = canaries.iter().enumerate();
    all.filter(|(_, it)| is_left(it)).map(|it| it.0).collect()
}

fn line(canary: &Canary) -> String {
    format!("{0} a | {0} b | done when: {0} c", canary.0)
}

/// What is listed as a copy, as `kind id`.
fn copies(purged: &Value) -> Vec<String> {
    let copies = purged["copies"].as_array().expect("a list").iter();
    copies
        .map(|it| format!("{} {}", it["kind"].as_str().expect("a kind"), id(it)))
        .collect()
}

/// One canary each for a suggestion that waits, one that was skipped, one that
/// the user has changed first, a task, and a task that was replaced.
#[test]
fn tasks_purge_reach() {
    for (copies_too, of) in [(false, "message"), (true, "message"), (true, "session")] {
        let engine = start();
        let mut app = Follower::enter(&engine);
        let room = room(&mut app, &["ana"]);
        let (project, session) = (room.project.as_str(), room.session.as_str());
        let words: Vec<Canary> = (0..5).map(|_| Canary::new()).collect();
        let lines: Vec<_> = words.iter().map(line).collect();
        let lines: Vec<_> = lines.iter().map(String::as_str).collect();
        let message = app.says(session, None, &with_list(&lines));
        let found = app.list(project)["suggestions"].clone();
        app.value(
            "tasks.drop",
            json!({"task_id": found[1]["id"], "revision": 1}),
        );
        let own = Canary::new();
        let edit = |task: &Value| {
            json!({
                "task_id": task["id"], "revision": 1, "title": own.0, "details": "",
                "done_when": "",
            })
        };
        app.value("tasks.edit", edit(&found[2]));
        let task = app.accept(&found[3]).expect("accepts");
        let replaced = app.accept(&found[4]).expect("accepts");
        app.value("tasks.edit", edit(&replaced));

        // Both went into a run that began in another session.
        let other = app.session(project);
        let run = json!({
            "session": other, "brief": "Do it", "tasks": [task["id"], replaced["id"]],
        });
        let run = app.call("test.hand_off", run);
        let run = run.as_str().expect("an id").to_owned();

        let counted = app.value(
            "tasks.counts",
            json!({"of": of, "id": match of {
                "message" => &message,
                _ => session,
            }}),
        );
        let in_plan = if of == "session" { 2 } else { 0 };
        assert_eq!(
            counted,
            json!({
                "waiting": 2, "accepted": 2, "open": 0, "open_elsewhere": 0, "in_plan": in_plan,
            })
        );
        let purge = |app: &mut Follower, copies: bool| match of {
            "message" => app.value("message.purge", json!({"id": message, "copies": copies})),
            _ => app.value("session.purge", json!({"id": session, "copies": copies})),
        };
        let purged = purge(&mut app, copies_too);
        let kept = if copies_too { 0 } else { 2 };
        assert_eq!(
            purged["tasks"],
            json!({"suggestions": 2, "kept": kept, "left_without_plan": in_plan})
        );
        let words: Vec<&Canary> = words.iter().chain([&own]).collect();
        let brief = format!("brief {run}");
        if copies_too {
            assert_eq!(copies(&purged), [brief]);
            assert_eq!(left(&engine, &words), [0; 0]);
        } else {
            let tasks = [&task, &replaced].map(|it| format!("task {}", id(it)));
            assert_eq!(copies(&purged), [tasks[0].clone(), tasks[1].clone(), brief]);
            assert_eq!(left(&engine, &words), [3, 4, 5]);
            let now = app.task(&id(&task));
            assert_eq!(now["source"]["message_purged"], true);
            assert_eq!(now["title"]["text"], format!("{} a", words[3].0));
        }
        // What waited is off the list. What was asked for stays what it is.
        assert_eq!(app.waiting(project), [""; 0]);
        assert_eq!(app.task(&id(&found[0]))["state"], "dropped");
        assert_eq!(app.task(&id(&task))["state"], "asked");
        // Asking again is fine.
        let again = purge(&mut app, copies_too);
        assert_eq!(copies(&again), copies(&purged));
        assert_eq!(app.call("test.rebuild", json!({})), true);

        app.value("project.close", json!({"id": project}));
        app.value("project.purge", json!({"id": project}));
        assert_eq!(left(&engine, &words), [0; 0], "the project has all of them");
    }
}

/// What an agent wrote that had read it, when it compared the list.
#[test]
fn tasks_purge_reaches_drafts() {
    let engine = start();
    let mut app = Follower::enter(&engine);
    let room = room(&mut app, &["ana"]);
    let (project, session) = (room.project.as_str(), room.session.as_str());
    let one = app.add(project, "One");
    let check = |app: &mut Follower, session: &str, lines: &[&str]| {
        let place = json!({"session_id": session, "thread_id": null});
        let price = app.value("tasks.check.preview", place)["micro_usd"].clone();
        app.replies(&[&with_list(lines)]);
        let params = json!({
            "session_id": session, "thread_id": null, "shown_micro_usd": price,
        });
        app.value("tasks.check", params)
    };
    app.says(session, None, "Nothing yet.");
    let words: Vec<Canary> = (0..4).map(|_| Canary::new()).collect();
    // Before it was said, so it cannot repeat it.
    check(&mut app, session, &[&line(&words[0])]);
    let secret = app.says(session, None, "The secret.");
    let replace = format!("replace #1 | {}", line(&words[1]));
    check(&mut app, session, &[&replace, &line(&words[2])]);
    // Elsewhere, where nobody has read it.
    let other = app.session(project);
    app.says(&other, None, "Something else.");
    check(&mut app, &other, &[&line(&words[3])]);
    let found = app.list(project)["suggestions"].clone();
    // Changed by the user first, and then taken.
    let mut edit = json!({"task_id": found[1]["id"], "revision": 1, "details": ""});
    edit["title"] = format!("{} and more", words[1].0).into();
    edit["done_when"] = "".into();
    let edited = app.value("tasks.edit", edit);
    app.accept(&edited).expect("accepts");
    assert_eq!(app.task(&id(&one))["source"]["kind"], "user");

    let purged = app.value("message.purge", json!({"id": secret}));
    let mut listed = copies(&purged);
    listed.sort();
    let mut expected = [&one, &found[1], &found[2]].map(|it| format!("task {}", id(it)));
    expected.sort();
    assert_eq!(listed, expected);
    let all: Vec<_> = words.iter().collect();
    assert_eq!(left(&engine, &all), [0, 1, 2, 3]);
    let purged = app.value("message.purge", json!({"id": secret, "copies": true}));
    assert_eq!(copies(&purged), [""; 0]);
    assert_eq!(left(&engine, &all), [0, 3]);
    assert_eq!(app.task(&id(&one))["state"], "dropped");
    // All that was made from a session goes with it.
    app.value("session.purge", json!({"id": session}));
    assert_eq!(left(&engine, &all), [3]);
    assert_eq!(app.call("test.rebuild", json!({})), true);
}
