//! What the user does to the list: adding, changing, ordering and finishing.

mod chat;
mod common;
mod delivery;
mod tasks;
mod workspace;

use std::collections::BTreeSet;

use chat::Talk;
use common::is_of_the_tasks;
use delivery::Follower;
use serde_json::{Value, json};
use tasks::{Build, Plan, first, ids, line, room, show, start, with_list};
use workspace::{App, Canary, files_with, folders, id};

#[test]
fn tasks_by_hand() {
    let engine = start();
    let mut app = Follower::enter(&engine);
    let room = room(&mut app, &["ana"]);
    let project = room.project.as_str();
    let task = app.value(
        "tasks.add",
        json!({
            "project_id": project, "title": "  Plant the beans ",
            "details": "Two rows.\n\tIn the shade.", "done_when": "They grow",
        }),
    );
    assert_eq!(task["title"]["text"], "Plant the beans");
    assert_eq!(task["details"]["text"], "Two rows.\n\tIn the shade.");
    assert_eq!(
        (&task["number"], &task["revision"], &task["state"]),
        (&json!(1), &json!(1), &json!("open"))
    );
    assert_eq!(
        task["source"],
        json!({
            "kind": "user", "agent_id": null, "session_id": null, "thread_id": null,
            "message_id": null, "message_purged": false,
        })
    );
    assert_eq!(
        (&task["suggestion"], &task["has_hidden"]),
        (&Value::Null, &json!(false))
    );

    let edit = |task: &Value, title: &str| {
        json!({
            "task_id": task["id"], "revision": task["revision"], "title": title,
            "details": "", "done_when": "They grow",
        })
    };
    let edited = app.value("tasks.edit", edit(&task, "Plant the peas"));
    assert_eq!(
        (&edited["revision"], &edited["details"]),
        (&json!(2), &Value::Null)
    );
    // Somebody else has the old one on screen.
    for method in ["tasks.edit", "tasks.drop", "tasks.mark_done"] {
        let mut params = edit(&task, "Plant nothing");
        if method != "tasks.edit" {
            params = json!({"task_id": task["id"], "revision": 1});
        }
        assert_eq!(app.code(method, params), "task_changed");
    }
    let versions = app.call("tasks.versions", json!({"task_id": task["id"]}));
    let titles = versions["items"].as_array().expect("a list").iter();
    let titles: Vec<_> = titles.map(|it| &it["title"]["text"]).collect();
    assert_eq!(titles, ["Plant the peas", "Plant the beans"]);

    // Only the user says what is done, and can take it back.
    let seen = json!({"task_id": task["id"], "revision": 2});
    let done = app.value("tasks.mark_done", seen.clone());
    assert_eq!(done["state"], "done");
    assert!(done["done_at"].as_i64() > task["created_at"].as_i64());
    assert_eq!(app.listed(project), [""; 0]);
    assert_eq!(app.list(project)["done"], 1);
    assert_eq!(app.code("tasks.drop", seen.clone()), "task_wrong_state");
    let again = app.value("tasks.edit", edit(&done, "Plant the peas"));
    assert_eq!(
        (&again["state"], &again["revision"], &again["done_at"]),
        (&json!("open"), &json!(2), &Value::Null)
    );
    app.value("tasks.drop", seen.clone());
    assert_eq!(app.dropped(project), ["#1 Plant the peas (dropped)"]);
    for method in ["tasks.drop", "tasks.mark_done", "tasks.accept"] {
        let code = app.code(method, seen.clone());
        assert!(
            ["task_wrong_state", "suggestion_stale"].contains(&&*code),
            "{method}"
        );
    }
    // A number is never given twice.
    assert_eq!(app.add(project, "Water them")["number"], 2);
    for (title, code) in [
        ("", "name_empty"),
        ("two\nlines", "name_characters"),
        ("rtl\u{202e}", "name_characters"),
        (&"x".repeat(201), "text_too_long"),
    ] {
        let params = json!({"project_id": project, "title": title});
        assert_eq!(app.code("tasks.add", params), code);
    }
    app.value("project.close", json!({"id": project}));
    let closed = json!({"project_id": project, "title": "Too late"});
    assert_eq!(app.code("tasks.add", closed), "project_closed");
    assert_eq!(app.call("test.rebuild", json!({})), true);
}

/// The order always lets what comes first come first.
#[test]
fn tasks_reorder_order_kept() {
    let engine = start();
    let mut app = Follower::enter(&engine);
    let room = room(&mut app, &["ana"]);
    let project = room.project.as_str();
    let ids: Vec<_> = ["a", "b", "c", "d"]
        .iter()
        .map(|title| id(&app.add(project, title)))
        .collect();
    let after = |task: &str, after: &[&String]| json!({"task_id": task, "after": after});
    let set = app.value("tasks.set_deps", after(&ids[2], &[&ids[0], &ids[0]]));
    assert_eq!(set["after"], json!([ids[0]]));
    app.value("tasks.set_deps", after(&ids[3], &[&ids[2]]));

    let before =
        |task: &str, before: Option<&String>| json!({"task_id": task, "before_task_id": before});
    let order = |app: &mut Follower| -> Vec<String> {
        let list = app.list(project);
        let tasks = list["tasks"].as_array().expect("a list").iter();
        tasks
            .map(|it| it["title"]["text"].as_str().expect("a title").to_owned())
            .collect()
    };
    let events = app.number("SELECT count(*) FROM events");
    for (params, number) in [
        // Above the one that it comes after, and below the one after it.
        (before(&ids[2], Some(&ids[0])), "#1"),
        (before(&ids[2], None), "#4"),
        (before(&ids[0], None), "#3"),
    ] {
        let (code, message) = app.refusal("tasks.reorder", params);
        assert_eq!(code, "order_breaks_dependency");
        assert!(message.contains(number), "{message}");
    }
    let late = after(&ids[0], &[&ids[1]]);
    let (code, message) = app.refusal("tasks.set_deps", late);
    assert_eq!(code, "order_breaks_dependency");
    assert!(message.contains("#2"), "{message}");
    assert_eq!(order(&mut app), ["a", "b", "c", "d"]);
    assert_eq!(app.number("SELECT count(*) FROM events"), events);

    app.value("tasks.reorder", before(&ids[1], None));
    assert_eq!(order(&mut app), ["a", "c", "d", "b"]);
    app.value("tasks.reorder", before(&ids[1], Some(&ids[0])));
    assert_eq!(order(&mut app), ["b", "a", "c", "d"]);
    // The numbers stay.
    assert_eq!(app.listed(project)[0], "#2 b (open)");

    let channel = channel_of(&mut app, project);
    let (_dir, path) = folders();
    let other = app.folder(&channel, "Elsewhere", &path);
    let strange = id(&app.add(&id(&other), "x"));
    for params in [
        after(&ids[0], &[&strange]),
        after(&ids[0], &[&project.to_owned()]),
    ] {
        assert_eq!(app.code("tasks.set_deps", params), "task_not_found");
    }
    let odd = before(&ids[0], Some(&strange));
    assert_eq!(app.code("tasks.reorder", odd), "task_not_found");

    // Nothing comes after a task that is off the list.
    app.value("tasks.drop", json!({"task_id": ids[2], "revision": 1}));
    assert_eq!(app.task(&ids[3])["after"], json!([]));
    app.value("tasks.reorder", before(&ids[3], Some(&ids[0])));
    assert_eq!(order(&mut app), ["b", "d", "a"]);
    assert_eq!(app.call("test.rebuild", json!({})), true);
}

fn channel_of(app: &mut Follower, project: &str) -> String {
    let project = app.value("project.get", json!({"id": project}));
    project["channel_id"].as_str().expect("an id").to_owned()
}

#[test]
fn tasks_caps_and_untrusted() {
    let engine = start();
    let mut app = Follower::enter(&engine);
    let room = room(&mut app, &["ana"]);
    let project = room.project.as_str();
    let hostile = "<img src=x onerror=alert(1)> [x](javascript:alert(1)) | a\u{1b}[31m | done when: \u{202e}x";
    app.says(&room.session, None, &with_list(&[hostile]));
    let found = first(&mut app, project);
    assert_eq!(
        found["title"]["text"],
        "<img src=x onerror=alert(1)> [x](javascript:alert(1))"
    );
    assert_eq!(found["details"]["text"], "a<U+001B>[31m");
    assert_eq!(found["done_when"]["text"], "<U+202E>x");
    assert_eq!(found["has_hidden"], true);

    for number in 0..60 {
        app.add(project, &format!("Task {number}"));
    }
    let more = json!({"project_id": project, "title": "One more"});
    assert_eq!(app.code("tasks.add", more.clone()), "task_limit");
    assert_eq!(app.accept(&found), Err("task_limit".to_owned()));
    // Done is not to do, and to do it again there has to be room.
    let some = app.list(project)["tasks"][0].clone();
    let seen = json!({"task_id": some["id"], "revision": 1});
    app.value("tasks.mark_done", seen);
    app.value("tasks.add", more);
    let edit = json!({
        "task_id": some["id"], "revision": 1, "title": "Again", "details": "", "done_when": "",
    });
    assert_eq!(app.code("tasks.edit", edit), "task_limit");
    assert_eq!(app.listed(project).len(), 60);
}

/// Every kind of text that hides something, in every place that a task has.
#[test]
fn tasks_hidden_chars() {
    let engine = start();
    let mut app = Follower::enter(&engine);
    let room = room(&mut app, &["ana"]);
    let project = room.project.as_str();
    let cases = [
        format!("\u{1f469}{}", "\u{fe0f}".repeat(8)),
        format!("\u{1f469}{}\u{1f4bb}", "\u{200d}".repeat(4)),
        "a\u{202e}b".to_owned(),
        "c\u{e0041}d".to_owned(),
        "e\u{115f}\u{3164}f".to_owned(),
    ];
    for text in &cases {
        let line = format!("{text} | {text} | done when: {text}");
        app.says(&room.session, None, &with_list(&[&line]));
        let found = first(&mut app, project);
        assert_eq!(found["has_hidden"], true, "{text:?}");
        for field in ["title", "details", "done_when"] {
            let shown = found[field]["text"].as_str().expect("a text");
            assert!(shown.contains("<U+"), "{shown:?}");
            assert!(!goober_text::has_hidden(shown), "{shown:?}");
        }
        // What the user saves is what they saw.
        let mut edit = json!({"task_id": found["id"], "revision": 1});
        for field in ["title", "details", "done_when"] {
            edit[field] = found[field]["text"].clone();
        }
        edit["title"] = format!("{}!", found["title"]["text"].as_str().expect("x")).into();
        let edited = app.value("tasks.edit", edit);
        assert_eq!(edited["has_hidden"], false);
        assert_eq!(edited["details"], found["details"]);
        // The same list makes names with these impossible.
        let named = json!({"id": project, "name": text});
        assert_eq!(app.code("project.rename", named), "name_characters");
        app.value("tasks.drop", json!({"task_id": found["id"], "revision": 2}));
    }
}

/// Every method once with a word that is found again in any eight letters of it.
/// No event, log line or refusal has it.
#[test]
fn tasks_events_ids_only() {
    let engine = start();
    let mut app = Follower::enter(&engine);
    let room = room(&mut app, &["ana"]);
    let project = room.project.as_str();
    let canary = Canary::new();
    let word = canary.0.as_str();
    let (mut called, mut failures) = (BTreeSet::new(), Vec::new());
    let mut ask = |app: &mut Follower, method: &str, params: Value| {
        called.insert(method.to_owned());
        let answer = app.ask(method, params);
        failures.extend(answer.get("error").map(Value::to_string));
        answer["result"].clone()
    };
    for (method, params) in [
        ("tasks.list", json!({"project_id": word, "scope": "all"})),
        (
            "tasks.list",
            json!({"project_id": project, "scope": {"session": word}}),
        ),
        ("tasks.list", json!({"project_id": project, "scope": word})),
        (
            "tasks.past",
            json!({"project_id": word, "scope": "all", "state": "done"}),
        ),
        (
            "tasks.past",
            json!({"project_id": project, "scope": "all", "state": word}),
        ),
        (
            "tasks.move",
            json!({"task_id": word, "revision": 1, "from_session": word, "to_session": word}),
        ),
        ("tasks.get", json!({"id": word})),
        ("tasks.versions", json!({"task_id": word})),
        ("tasks.blocks", json!({"session_id": word})),
        ("tasks.counts", json!({"of": word, "id": word})),
        ("tasks.counts", json!({"of": "message", "id": word})),
        ("tasks.add", json!({"project_id": word, "title": word})),
        (
            "tasks.add",
            json!({"project_id": project, "title": format!("{word}\n")+"x"}),
        ),
        (
            "tasks.add",
            json!({"project_id": project, "title": "x", "details": word.repeat(100)}),
        ),
        (
            "tasks.edit",
            json!({"task_id": word, "revision": 1, "title": word, "details": word, "done_when": word}),
        ),
        ("tasks.accept", json!({"task_id": word, "revision": 1})),
        ("tasks.drop", json!({"task_id": word, "revision": word})),
        ("tasks.drop", json!({"task_id": word, "revision": 1})),
        ("tasks.restore", json!({"id": word})),
        (
            "tasks.reorder",
            json!({"task_id": word, "before_task_id": word}),
        ),
        ("tasks.set_deps", json!({"task_id": word, "after": [word]})),
        ("tasks.mark_done", json!({"task_id": word, "revision": 1})),
        (
            "tasks.check.preview",
            json!({"session_id": word, "thread_id": word}),
        ),
        (
            "tasks.check",
            json!({"session_id": word, "thread_id": word, "shown_micro_usd": 1}),
        ),
        (
            "project.set_tasks_suggest",
            json!({"id": word, "tasks_suggest": true}),
        ),
        ("project.tasks_suggest_price", json!({"id": word})),
        ("thread.restore", json!({"id": word})),
        ("fake.tasks", json!({"fault": word})),
        ("fake.let_pass", json!({"minutes": word})),
        (
            "tasks.review",
            json!({"project_id": word, "session_id": word, "tool": word}),
        ),
        (
            "tasks.review",
            json!({"project_id": project, "session_id": word, "tool": word}),
        ),
        (
            "tasks.review",
            json!({
                "project_id": project, "session_id": room.session, "tool": format!("{word} x"),
            }),
        ),
        (
            "tasks.leave_out",
            json!({"review_id": word, "task_id": word, "leave_out": true}),
        ),
        (
            "tasks.confirm",
            json!({"review_id": word, "items_seen": [word]}),
        ),
        ("tasks.of_run", json!({"id": word})),
    ] {
        ask(&mut app, method, params);
    }
    // And where it works.
    let text = json!({
        "project_id": project, "session_id": room.session, "title": word,
        "details": format!("{word} a"), "done_when": format!("{word} b"),
    });
    let task = ask(&mut app, "tasks.add", text)["value"].clone();
    // To a session whose name has it too, and back.
    let named = json!({"project_id": project, "title": word});
    let other = id(&app.value("session.create", named));
    for (from, to) in [(&room.session, &other), (&other, &room.session)] {
        let there = json!({
            "task_id": task["id"], "revision": 1, "from_session": from, "to_session": to,
        });
        let moved = ask(&mut app, "tasks.move", there);
        assert_eq!(moved["value"]["plan_session_id"], **to, "{moved}");
    }
    let edit = json!({
        "task_id": task["id"], "revision": 1, "title": format!("{word} c"), "details": word,
        "done_when": word,
    });
    ask(&mut app, "tasks.edit", edit);
    let lines = [
        line(&format!("{word} d")),
        line(&format!("{word} e")),
        format!("{word} no task"),
    ];
    let lines: Vec<_> = lines.iter().map(String::as_str).collect();
    app.says(&room.session, None, &with_list(&lines));
    let found = first(&mut app, project);
    app.accept(&found).expect("accepts");
    let found = first(&mut app, project);
    ask(
        &mut app,
        "tasks.drop",
        json!({"task_id": found["id"], "revision": 1}),
    );
    let checked = json!({"session_id": room.session, "thread_id": null});
    let price = ask(&mut app, "tasks.check.preview", checked);
    app.replies(&[&format!("TASKS:\n- replace #1 | {word} f | | done when: g")]);
    let check = json!({
        "session_id": room.session, "thread_id": null,
        "shown_micro_usd": price["value"]["micro_usd"],
    });
    let checked = ask(&mut app, "tasks.check", check);
    assert_eq!(checked["value"]["counts"]["suggested"], 1, "{checked}");
    let found = first(&mut app, project);
    app.accept(&found).expect("accepts");
    // From the list to a build, with a yes that comes too late first.
    let late = app.review(project);
    let more = ask(
        &mut app,
        "tasks.add",
        json!({
            "project_id": project, "session_id": room.session, "title": format!("{word} h"),
        }),
    );
    let changed = app.confirm(&late).expect("an answer");
    assert_eq!(changed["outcome"], "tasks_changed");
    let without = app.leave_out(&changed, &id(&more["value"]), true);
    let confirmed = app.confirm(&without).expect("confirms");
    let confirmation = confirmed["confirmation_id"].as_str();
    let begun = app
        .begin_with(project, confirmation, Some(word), "")
        .expect("starts");
    assert!(app.of_run(&begun["run"])["text"].to_string().contains(word));
    let nothing = json!({"project": project, "session": room.session, "brief": word});
    let refused = app.ask("test.start", nothing);
    assert_eq!(refused["error"]["code"], "tasks_open");
    failures.push(refused["error"].to_string());

    let described = goober_engine::describe_protocol();
    let methods = described["methods"].as_array().expect("methods").iter();
    let names = methods.map(|method| method["name"].as_str().expect("a name").to_owned());
    let all: BTreeSet<_> = names.filter(|name| is_of_the_tasks(name)).collect();
    assert_eq!(called, all);
    assert!(failures.len() > 20, "{}", failures.len());
    for failure in &failures {
        assert!(!canary.is_in(failure.as_bytes()), "{failure}");
        assert!(!failure.contains("\"internal\""), "{failure}");
    }
    for event in app.query("SELECT kind || entity_id || payload FROM events") {
        assert!(!canary.is_in(event[0].as_bytes()), "{event:?}");
    }
    let log = engine.log();
    assert!(log.contains("tasks.add"), "{log}");
    assert!(!canary.is_in(log.as_bytes()), "{log}");
    // Once the texts are gone no file has any of it, so there was no copy.
    let texts = app.query("SELECT id FROM content WHERE kind = 'task'");
    assert!(texts.len() > 8);
    app.value("project.close", json!({"id": project}));
    app.value("project.purge", json!({"id": project}));
    let left = app.number("SELECT count(*) FROM content WHERE kind = 'task'");
    assert_eq!(left, 0);
    app.value("session.purge", json!({"id": room.session}));
    app.value("session.purge", json!({"id": other}));
    let briefs = app.query("SELECT id FROM content WHERE kind = 'brief'");
    app.call("test.purge_text", json!({"ids": briefs[0]}));
    assert_eq!(files_with(&engine.data_dir(), &[&canary]), [""; 0]);
    assert_eq!(show(&app.task(&id(&task))), "#1 purged (asked)");
    assert_eq!(ids(&app.list(project)["tasks"]).len(), 3);
    assert_eq!(app.of_run(&begun["run"])["purged"], true);
}
