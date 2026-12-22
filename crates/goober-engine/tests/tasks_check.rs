//! Letting an agent compare the list with a conversation: what it costs, what it
//! is shown, and that its answer is nothing but suggestions.

mod chat;
mod common;
mod delivery;
mod tasks;
mod workspace;

use chat::{REPLY_COST, Room, Talk, blocks};
use delivery::Follower;
use serde_json::{Value, json};
use tasks::{Plan, line, room, start, with_list};
use workspace::{App, id};

fn price(app: &mut Follower, session: &str) -> Value {
    let params = json!({"session_id": session, "thread_id": null});
    app.value("tasks.check.preview", params)
}

fn ask(app: &mut Follower, session: &str, shown: &Value) -> Result<Value, String> {
    let params = json!({"session_id": session, "thread_id": null, "shown_micro_usd": shown});
    let answer = app.try_run("tasks.check", params)?;
    Ok(answer["value"].clone())
}

/// Let the agent answer with these lines, for the price that is shown now.
fn check(app: &mut Follower, session: &str, lines: &[&str]) -> Value {
    let shown = price(app, session)["micro_usd"].clone();
    app.replies(&[&with_list(lines)]);
    ask(app, session, &shown).expect("answers")
}

/// A project with three tasks that the user added, and something said.
fn three(app: &mut Follower) -> (Room, Vec<Value>) {
    let room = room(app, &["ana", "ben"]);
    app.says(&room.session, None, "Hello.");
    let tasks = ["One", "Two", "Three"].map(|title| app.add(&room.project, title));
    (room, tasks.to_vec())
}

#[test]
fn find_tasks_draft() {
    let engine = start();
    let mut app = Follower::enter(&engine);
    let room = app.room(&["ana", "ben"]);
    let (project, session) = (room.project.as_str(), room.session.as_str());
    app.add(project, "One");
    // Nothing is sent while the user has chosen no limits.
    let asked = ask(&mut app, session, &json!(1_000_000));
    assert_eq!(asked, Err("limits_not_set".to_owned()));
    assert_eq!(app.requests("openai"), [Value::Null; 0]);
    app.no_limits();
    app.run("events.subscribe", json!({"since_seq": 0}));
    app.says(session, None, "Hello.");
    app.talk(session, None, "@ben and you?", &["Hello too."]);
    let view = app.view(session, None);

    let shown = price(&mut app, session);
    // Who spoke last, because the provider has the conversation for that one.
    assert_eq!(shown["agent_id"], *room.agents[1]);
    let amount = shown["micro_usd"].as_u64().expect("an amount");
    let sent = app.requests("openai").len();
    for wrong in [json!(amount - 1), Value::Null] {
        let asked = ask(&mut app, session, &wrong);
        assert_eq!(asked, Err("price_changed".to_owned()));
    }
    assert_eq!(app.requests("openai").len(), sent);

    let before = app.list(project);
    let spent = app.run("usage.today", json!({}));
    let answer = check(&mut app, session, &[&line("Two"), &line("One more")]);
    assert_eq!(
        answer,
        json!({
            "agent_id": room.agents[1], "complete": true, "problem": null,
            "counts": {"suggested": 2, "repeated": 0, "skipped": 0, "over": 0},
        })
    );
    // It is in the books like any other.
    let now = app.run("usage.today", json!({}));
    let cost = |it: &Value| it["micro_usd"].as_u64();
    assert_eq!(
        cost(&now),
        cost(&spent).map(|spent| spent + REPLY_COST),
        "{now}"
    );
    let purposes = app.query("SELECT purpose FROM usage_event ORDER BY seq DESC LIMIT 1");
    assert_eq!(purposes, [["tasks"]]);
    let request = app.requests("openai").pop().expect("a request");
    let seen = blocks(&request);
    let question = seen.last().expect("the question");
    assert!(question.contains("#1 One"), "{question}");
    assert_eq!(seen[..seen.len() - 1].len(), view.len());
    // The conversation is the same as ever, and so is the list.
    assert_eq!(app.view(session, None), view);
    let after = app.list(project);
    assert_eq!(after["tasks"], before["tasks"]);
    let found = &after["suggestions"][0];
    assert_eq!(found["source"]["kind"], "draft");
    assert_eq!(found["source"]["agent_id"], *room.agents[1]);

    // The same limits as for messages, for all of one agent together.
    let many: Vec<_> = (0..12).map(|it| line(&format!("More {it}"))).collect();
    let many: Vec<_> = many.iter().map(String::as_str).collect();
    let answer = check(&mut app, session, &many);
    assert_eq!(
        answer["counts"],
        json!({"suggested": 8, "repeated": 0, "skipped": 0, "over": 4})
    );
    let answer = check(&mut app, session, &[&line("two"), "nothing"]);
    assert_eq!(
        answer["counts"],
        json!({"suggested": 0, "repeated": 1, "skipped": 1, "over": 0})
    );

    // Half an answer, none, and one in another form.
    let shown = price(&mut app, session)["micro_usd"].clone();
    let half = with_list(&[&line("Half")]);
    for (reply, problem) in [
        (json!({"text": [half], "stop": "max_tokens"}), Value::Null),
        (json!({"text": ["The list is right."]}), Value::Null),
        (
            json!({"error": {"code": "overloaded"}}),
            json!("overloaded"),
        ),
    ] {
        app.script("openai", json!([reply]));
        let answer = ask(&mut app, session, &shown).expect("answers");
        assert_eq!(answer["complete"], false);
        assert_eq!(answer["counts"]["suggested"], 0);
        assert_eq!(answer["problem"]["code"], problem);
    }
    // The limit of the day holds.
    app.limits(json!("off"), json!(1));
    let asked = ask(&mut app, session, &shown);
    assert_eq!(asked, Err("daily_stop".to_owned()));
    assert_eq!(app.call("test.rebuild", json!({})), true);
}

/// What a replacement can aim at, and that it has its effect only on what the
/// user has seen.
#[test]
fn replace_targets() {
    let engine = start();
    let mut app = Follower::enter(&engine);
    let (room, tasks) = three(&mut app);
    let (project, session) = (room.project.as_str(), room.session.as_str());
    let [one, two, three] = [0, 1, 2].map(|at| id(&tasks[at]));
    app.call(
        "test.hand_off",
        json!({"session": session, "brief": "Go", "tasks": [three]}),
    );
    let done = app.add(project, "Four");
    app.value(
        "tasks.mark_done",
        json!({"task_id": done["id"], "revision": 1}),
    );
    let gone = app.add(project, "Five");
    app.value("tasks.drop", json!({"task_id": gone["id"], "revision": 1}));
    app.says(session, None, &with_list(&[&line("Six")]));

    // Asked for, done, dropped, waiting, and never heard of.
    let aims = [3, 4, 5, 6, 99];
    let lines = aims.map(|aim| format!("replace #{aim} | New {aim} |  | done when: x"));
    let mut lines: Vec<_> = lines.iter().map(String::as_str).collect();
    lines.push("drop #4 | It is done");
    let answer = check(&mut app, session, &lines);
    assert_eq!(answer["counts"]["suggested"], 5);
    assert_eq!(answer["counts"]["skipped"], 1);
    let list = app.list(project);
    for (found, aim) in list["suggestions"].as_array().expect("a list")[1..]
        .iter()
        .zip(aims)
    {
        assert_eq!(
            found["suggestion"],
            json!({
                "kind": "add", "target": null, "named_number": aim, "named_elsewhere": false,
            })
        );
    }

    let lines = [
        "replace #1 | One, but better | Why | done when: y",
        "drop #2 | Nobody needs it",
        "drop #2 | Said in other words",
    ];
    let answer = check(&mut app, session, &lines);
    assert_eq!(answer["counts"]["suggested"], 2);
    assert_eq!(answer["counts"]["repeated"], 1);
    let list = app.list(project);
    let waiting = list["suggestions"].as_array().expect("a list");
    let [replace, drop] = [waiting.len() - 2, waiting.len() - 1].map(|at| waiting[at].clone());
    assert_eq!(
        replace["suggestion"],
        json!({
            "kind": "replace", "named_number": null, "named_elsewhere": false,
            "target": {"task_id": one, "number": 1, "revision": 1, "elsewhere": false},
        })
    );
    let accept = |task: &Value, seen: Value| json!({"task_id": task["id"], "revision": 1, "replaces_revision": seen});
    // Without saying what was seen beside it, or with another one.
    for seen in [Value::Null, json!(2)] {
        assert_eq!(
            app.code("tasks.accept", accept(&replace, seen)),
            "suggestion_stale"
        );
    }
    // Another place in the list is no other task.
    app.value(
        "tasks.reorder",
        json!({"task_id": one, "before_task_id": null}),
    );
    // Another text is.
    let edit = json!({
        "task_id": one, "revision": 1, "title": "One by hand", "details": "", "done_when": "",
    });
    app.value("tasks.edit", edit);
    let stale = app.code("tasks.accept", accept(&replace, json!(1)));
    assert_eq!(stale, "suggestion_stale");
    assert_eq!(app.task(&one)["title"]["text"], "One by hand");

    let replaced = app.value("tasks.accept", accept(&replace, json!(2)));
    assert_eq!(
        (&replaced["id"], &replaced["number"], &replaced["revision"]),
        (&json!(one), &json!(1), &json!(3))
    );
    assert_eq!(replaced["title"]["text"], "One, but better");
    assert_eq!(replaced["details"]["text"], "Why");
    assert_eq!(replaced["source"]["kind"], "draft");
    let order = app.listed(project);
    assert_eq!(order.last().expect("one"), "#1 One, but better (open)");
    app.value("tasks.accept", accept(&drop, json!(1)));
    assert_eq!(app.task(&two)["state"], "dropped");
    // Both suggestions are over, and neither was ever a task.
    for task in [&replace, &drop] {
        assert_eq!(app.task(&id(task))["state"], "dropped");
    }
    assert_eq!(app.call("test.rebuild", json!({})), true);
}

/// The agent read something that was deleted while it wrote.
#[test]
fn an_answer_about_deleted_text_is_not_taken() {
    let engine = start();
    let mut app = Follower::enter(&engine);
    let (room, tasks) = three(&mut app);
    let session = room.session.as_str();
    let other = app.session(&room.project);
    let secret = app.says(&other, None, &with_list(&[&line("Secret")]));
    let found = app.list(&room.project)["suggestions"][0].clone();
    app.accept(&found).expect("accepts");
    let shown = price(&mut app, session)["micro_usd"].clone();
    let open = json!({"text": ["TASKS:\n- The secret"], "open": true});
    app.script("openai", json!([open]));
    let params = json!({"session_id": session, "thread_id": null, "shown_micro_usd": shown});
    let mut second = Follower::enter(&engine);
    std::thread::scope(|scope| {
        let waits = scope.spawn(move || second.ask("tasks.check", params));
        let sent = app.requests("openai").len();
        common::wait_for("the request", || {
            (app.requests("openai").len() > sent - 1
                && app.number("SELECT count(*) FROM usage_event WHERE purpose = 'tasks'") == 1)
                .then_some(())
        });
        // The task is in the list that the agent is reading.
        app.value("message.purge", json!({"id": secret, "copies": true}));
        app.more("openai", json!({"text": [" | a | done when: b"]}));
        let answer = waits.join().expect("ends");
        assert_eq!(answer["error"]["code"], "check_stale", "{answer}");
    });
    assert_eq!(app.waiting(&room.project), [""; 0]);
    assert_eq!(app.task(&id(&tasks[0]))["state"], "open");
}
