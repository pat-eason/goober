//! Every session has a plan of its own: what is in it, how a task gets into another
//! one, and what an agent that compares it can reach.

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
use tasks::{Build, Plan, first, ids, line, room, shown, start, with_list};
use workspace::{App, Canary, folders, id};

fn of(session: &str) -> Value {
    json!({"session": session})
}

fn at(task: &Value) -> Value {
    json!({"task_id": task["id"], "revision": task["revision"]})
}

fn refused<T>(code: &str) -> Result<T, String> {
    Err(code.to_owned())
}

/// Three sessions and none: each has one that is open, one that is done and one
/// that was dropped.
#[test]
fn tasks_scoped_calls() {
    let engine = start();
    let mut app = Follower::enter(&engine);
    let room = room(&mut app, &["ana"]);
    let project = room.project.as_str();
    let sessions = [
        Some(room.session.clone()),
        Some(app.session(project)),
        Some(app.session(project)),
        None,
    ];
    let scope = |session: &Option<String>| session.as_ref().map_or(json!("none"), |it| of(it));
    let mut all = Vec::new();
    for (at_place, session) in sessions.iter().enumerate() {
        let titles = ["Open", "Done", "Dropped"].map(|it| format!("{it} {at_place}"));
        let made = titles.map(|it| app.add_to(project, session.as_deref(), &it));
        for task in &made {
            assert_eq!(task["plan_session_id"], json!(session));
            // It did not come up there.
            assert_eq!(task["session_id"], Value::Null);
        }
        app.value("tasks.mark_done", at(&made[1]));
        app.value("tasks.drop", at(&made[2]));
        all.push(made);
    }
    // Without saying where, it is nowhere.
    let params = json!({"project_id": project, "title": "By itself"});
    let alone = app.value("tasks.add", params);
    assert_eq!(alone["plan_session_id"], Value::Null);
    app.value("tasks.drop", at(&alone));

    let past = |app: &mut Follower, scope: &Value, state: &str| {
        let params = json!({"project_id": project, "scope": scope, "state": state});
        ids(&app.call("tasks.past", params)["items"])
    };
    for (session, made) in sessions.iter().zip(&all) {
        let scope = scope(session);
        let list = app.list_in(project, &scope);
        assert_eq!(ids(&list["tasks"]), [id(&made[0])], "{scope}");
        let dropped = if session.is_none() { 2 } else { 1 };
        assert_eq!(
            (&list["done"], &list["dropped"]),
            (&json!(1), &json!(dropped))
        );
        let outside = match session {
            Some(_) => json!({"other_sessions": 2, "no_session": 1}),
            None => json!({"other_sessions": 3, "no_session": 0}),
        };
        assert_eq!(list["outside_scope"], outside);
        assert_eq!(past(&mut app, &scope, "done"), [id(&made[1])]);
        let gone = past(&mut app, &scope, "dropped");
        assert_eq!(gone.last(), Some(&id(&made[2])));
        assert_eq!(gone.len(), dropped);
    }
    let list = app.list(project);
    let plans = list["tasks"].as_array().expect("a list").iter();
    let plans: Vec<_> = plans.map(|it| it["plan_session_id"].clone()).collect();
    assert_eq!(plans, sessions.each_ref().map(|it| json!(it)));
    assert_eq!((&list["done"], &list["dropped"]), (&json!(4), &json!(5)));
    let nothing = json!({"other_sessions": 0, "no_session": 0});
    assert_eq!(list["outside_scope"], nothing);
    assert_eq!(past(&mut app, &json!("all"), "done").len(), 4);

    // Not those of another project, and not a line of one that is no session.
    let channel = app.value("project.get", json!({"id": project}))["channel_id"].clone();
    let (_dir, path) = folders();
    let other = id(&app.folder(channel.as_str().expect("an id"), "Elsewhere", &path));
    let foreign = app.session(&other);
    for session in [&foreign, project, "nonsense"] {
        let list = json!({"project_id": project, "scope": of(session)});
        assert_eq!(app.code("tasks.list", list), "session_not_found");
        let past = json!({"project_id": project, "scope": of(session), "state": "done"});
        assert_eq!(app.code("tasks.past", past), "session_not_found");
        let add = json!({"project_id": project, "session_id": session, "title": "x"});
        assert_eq!(app.code("tasks.add", add), "session_not_found");
        let review = json!({
            "project_id": project, "session_id": session, "tool": tasks::kickoff::TOOL,
        });
        assert_eq!(app.code("tasks.review", review), "session_not_found");
    }
    assert_eq!(app.call("test.rebuild", json!({})), true);
}

/// What came up in a session is for its plan, also in a thread of it.
#[test]
fn suggestion_lands_in_source_plan() {
    let engine = start();
    let mut app = Follower::enter(&engine);
    let room = room(&mut app, &["ana"]);
    let (project, one) = (room.project.as_str(), room.session.as_str());
    let two = app.session(project);
    let said = app.says(&two, None, &with_list(&[&line("From two")]));
    let thread = app.fork(&two, None, &said);
    app.says(&two, Some(&thread), &with_list(&[&line("From its thread")]));
    app.says(one, None, &with_list(&[&line("From one")]));

    let waits = app.list_in(project, &of(&two))["suggestions"].clone();
    assert_eq!(
        shown(&waits),
        ["#1 From two (suggested)", "#2 From its thread (suggested)"]
    );
    for task in waits.as_array().expect("a list") {
        let accepted = app.accept(task).expect("accepts");
        assert_eq!(accepted["plan_session_id"], *two);
        assert_eq!(accepted["session_id"], *two);
    }
    let of_one = app.list_in(project, &of(one));
    assert_eq!(shown(&of_one["suggestions"]), ["#3 From one (suggested)"]);
    assert_eq!(of_one["tasks"], json!([]));

    // An agent in one session can aim only at its plan. A name of another one is
    // a new task that says so, and to drop it from here is nothing.
    let mine = app.add_to(project, Some(one), "Mine");
    app.says(one, None, "Hello.");
    let lines = [
        "replace #1 | Another two | | done when: x",
        "drop #2 | Not needed",
        "replace #4 | Mine, better | | done when: x",
        "replace #99 | Out of nowhere | | done when: x",
    ];
    assert_eq!(
        check(&mut app, one, &lines)["counts"],
        json!({"suggested": 3, "repeated": 0, "skipped": 1, "over": 0})
    );
    let waits = app.list_in(project, &of(one))["suggestions"].clone();
    let suggestions = [1, 2, 3].map(|at| waits[at]["suggestion"].clone());
    let elsewhere = json!({
        "kind": "add", "target": null, "named_number": 1, "named_elsewhere": true,
    });
    let target = json!({
        "task_id": mine["id"], "number": 4, "revision": 1, "elsewhere": false,
    });
    let replaces = json!({
        "kind": "replace", "target": target, "named_number": null, "named_elsewhere": false,
    });
    let nowhere = json!({
        "kind": "add", "target": null, "named_number": 99, "named_elsewhere": false,
    });
    assert_eq!(suggestions, [elsewhere, replaces, nowhere]);
    let accepted = app.accept(&waits[1]).expect("accepts");
    assert_eq!(accepted["plan_session_id"], *one);
    assert_eq!(app.task(&id(&waits[1]))["state"], "open");
    assert_eq!(app.call("test.rebuild", json!({})), true);
}

/// Let the agent answer with these lines, for the price that is shown now.
fn check(app: &mut Follower, session: &str, lines: &[&str]) -> Value {
    let place = json!({"session_id": session, "thread_id": null});
    let price = app.value("tasks.check.preview", place)["micro_usd"].clone();
    app.replies(&[&with_list(lines)]);
    let params = json!({"session_id": session, "thread_id": null, "shown_micro_usd": price});
    app.value("tasks.check", params)
}

/// All that the database has of a task: its row, and then what is in other tables.
fn all_of(app: &mut Follower, task: &str) -> Vec<Vec<String>> {
    let mut rows = app.query(&format!("SELECT * FROM task WHERE id = '{task}'"));
    for table in ["task_version", "task_asked"] {
        let sql = format!("SELECT * FROM {table} WHERE task_id = '{task}' ORDER BY 1, 2");
        rows.extend(app.query(&sql));
    }
    let deps = format!("SELECT * FROM task_dep WHERE '{task}' IN (task_id, depends_on_task_id)");
    rows.extend(app.query(&deps));
    rows
}

#[test]
fn move_task() {
    let engine = start();
    let mut app = Follower::enter(&engine);
    let room = room(&mut app, &["ana"]);
    let (project, one) = (room.project.as_str(), room.session.as_str());
    let canary = Canary::new();
    let word = canary.0.as_str();
    let named = json!({"project_id": project, "title": format!("{word} session")});
    let two = id(&app.value("session.create", named));
    app.says(one, None, &with_list(&[&line(&format!("{word} a"))]));
    let found = first(&mut app, project);
    let task = app.accept(&found).expect("accepts");
    let next = app.add(project, "Comes after it");
    let after = json!({"task_id": next["id"], "after": [task["id"]]});
    app.value("tasks.set_deps", after);
    let asked = json!({"session": one, "brief": "Go", "tasks": [task["id"]]});
    app.call("test.hand_off", asked);

    let task = id(&task);
    let events = app.number("SELECT max(seq) FROM events");
    for to in [Some(&*two), None, Some(one)] {
        let from = app.task(&task)["plan_session_id"].clone();
        let before = all_of(&mut app, &task);
        assert_eq!(before.len(), 4);
        let moved = app.move_to(&task, to).expect("moves");
        assert_eq!(moved["plan_session_id"], json!(to));
        assert_eq!(moved["session_id"], *one, "where it came up");
        // That is the only thing that is different.
        let now = all_of(&mut app, &task);
        let columns = before[0].iter().zip(&now[0]);
        assert_eq!(columns.filter(|(was, is)| was != is).count(), 1);
        assert_eq!(now[1..], before[1..]);
        // The Undo.
        let back = app.move_to(&task, from.as_str()).expect("moves");
        assert_eq!(back["plan_session_id"], from);
        assert_eq!(all_of(&mut app, &task), before);
        app.move_to(&task, to).expect("moves");
    }
    // To where it is already is nothing.
    let count = app.number("SELECT count(*) FROM events");
    app.move_to(&task, Some(one)).expect("is there");
    assert_eq!(app.number("SELECT count(*) FROM events"), count);

    let sql = format!("SELECT kind, actor, payload FROM events WHERE seq > {events} ORDER BY seq");
    let moves = app.query(&sql);
    assert_eq!(moves.len(), 9);
    for event in &moves {
        assert_eq!(event[..2], ["task.moved", "user"]);
        assert!(!canary.is_in(event[2].as_bytes()), "{event:?}");
        let payload: Value = serde_json::from_str(&event[2]).expect("parses");
        let data = payload["data"].as_object().expect("an object");
        let names: Vec<_> = data.keys().collect();
        assert_eq!(names, ["from_session", "project_id", "to_session"]);
    }

    // Not to another project, nor to what is no session of anybody's.
    let channel = app.value("project.get", json!({"id": project}))["channel_id"].clone();
    let (_dir, path) = folders();
    let other = id(&app.folder(channel.as_str().expect("an id"), "Elsewhere", &path));
    let foreign = app.session(&other);
    for to in [&foreign, project, word] {
        assert_eq!(app.move_to(&task, Some(to)), refused("session_not_found"));
    }
    let params = json!({
        "task_id": project, "revision": 1, "from_session": null, "to_session": null,
    });
    assert_eq!(app.code("tasks.move", params), "task_not_found");
    assert_eq!(app.task(&task)["plan_session_id"], *one);
    assert_eq!(app.call("test.rebuild", json!({})), true);
    app.value("project.close", json!({"id": project}));
    assert_eq!(app.move_to(&task, None), refused("project_closed"));
}

/// What is moved is what the user sees there, and not whatever it is by now.
#[test]
fn move_bound_to_what_was_seen() {
    let engine = start();
    let mut app = Follower::enter(&engine);
    let room = room(&mut app, &["ana"]);
    let (project, one) = (room.project.as_str(), room.session.as_str());
    let (two, three) = (app.session(project), app.session(project));
    let task = app.add(project, "One");
    let from_to = |revision: u32, from: Option<&str>, to: Option<&str>| {
        json!({
            "task_id": task["id"], "revision": revision, "from_session": from, "to_session": to,
        })
    };
    // Two windows show it in the first session.
    let mut second = Follower::enter(&engine);
    app.value("tasks.move", from_to(1, Some(one), Some(&two)));
    let late = from_to(1, Some(one), Some(&three));
    assert_eq!(second.code("tasks.move", late), "task_moved");
    // Also when it would go where it is.
    let late = from_to(1, Some(one), Some(&two));
    assert_eq!(second.code("tasks.move", late), "task_moved");
    assert_eq!(app.task(&id(&task))["plan_session_id"], *two);
    // The other window moves it on, and then the first one wants its Undo.
    second.value("tasks.move", from_to(1, Some(&two), None));
    let undo = from_to(1, Some(&two), Some(one));
    assert_eq!(app.code("tasks.move", undo), "task_moved");
    assert_eq!(app.task(&id(&task))["plan_session_id"], Value::Null);
    app.value("tasks.move", from_to(1, None, Some(one)));
    // Another text is another task to move.
    let mut edit = at(&task);
    edit["title"] = "Other".into();
    edit["details"] = "".into();
    edit["done_when"] = "".into();
    app.value("tasks.edit", edit);
    let late = from_to(1, Some(one), Some(&two));
    assert_eq!(second.code("tasks.move", late), "task_changed");
    // At the same moment, one of them is first.
    let sent = (
        app.send("tasks.move", from_to(2, Some(one), Some(&two))),
        second.send("tasks.move", from_to(2, Some(one), Some(&three))),
    );
    let answers = [app.answer(sent.0), second.answer(sent.1)];
    let codes = answers.iter().filter_map(|it| it["error"]["code"].as_str());
    assert_eq!(codes.collect::<Vec<_>>(), ["task_moved"], "{answers:?}");

    // What is on a plan or was on it can be moved. The rest is of none.
    let mut in_state = |state: &str| {
        let made = app.add(project, state);
        match state {
            "open" => {}
            "asked" => {
                let run = json!({"session": one, "brief": "Go", "tasks": [made["id"]]});
                app.call("test.hand_off", run);
            }
            "done" => drop(app.value("tasks.mark_done", at(&made))),
            "dropped" => drop(app.value("tasks.drop", at(&made))),
            _ => {
                app.says(one, None, &with_list(&[&line("Waits")]));
                let found = first(&mut app, project);
                let moved = app.move_to(&id(&found), Some(&two));
                return (found, moved);
            }
        }
        let moved = app.move_to(&id(&made), Some(&two));
        (made, moved)
    };
    for state in ["open", "asked", "done"] {
        let moved = in_state(state).1.expect("moves");
        assert_eq!(
            (&moved["state"], &moved["plan_session_id"]),
            (&json!(state), &json!(two))
        );
    }
    for state in ["suggested", "dropped"] {
        let (task, moved) = in_state(state);
        assert_eq!(moved, refused("task_wrong_state"), "{state}");
        assert_eq!(task["plan_session_id"], *one);
    }
}

/// An agent that compares a plan is shown no other one, and what it says reaches
/// only that one: when it is asked, when it answers and when the user accepts.
#[test]
fn check_stays_in_its_plan() {
    let engine = start();
    let mut app = Follower::enter(&engine);
    let room = room(&mut app, &["ana"]);
    let (project, one) = (room.project.as_str(), room.session.as_str());
    let two = app.session(project);
    app.says(one, None, "Hello.");
    let (canary, by_hand) = (Canary::new(), Canary::new());
    app.add_to(project, Some(&two), &canary.0);
    app.add_to(project, None, &by_hand.0);
    let tasks = ["To replace", "To drop"].map(|it| id(&app.add(project, it)));

    // It moves away while the agent writes.
    let place = json!({"session_id": one, "thread_id": null});
    let price = app.value("tasks.check.preview", place)["micro_usd"].clone();
    app.script(
        "openai",
        json!([{"text": ["Agreed.\n\nTASKS:\n- replace #3 | New"], "open": true}]),
    );
    let params = json!({"session_id": one, "thread_id": null, "shown_micro_usd": price});
    let sent = app.requests("openai").len();
    let mut second = Follower::enter(&engine);
    std::thread::scope(|scope| {
        let waits = scope.spawn(move || second.ask("tasks.check", params));
        common::wait_for("the request", || {
            (app.requests("openai").len() > sent).then_some(())
        });
        app.move_to(&tasks[0], Some(&two)).expect("moves");
        app.more(
            "openai",
            json!({"text": [" one | a | done when: b\n- drop #4 | Not needed"]}),
        );
        let answer = waits.join().expect("ends");
        let counts = &answer["result"]["value"]["counts"];
        assert_eq!(counts["suggested"], 2, "{answer}");
    });
    let request = app.requests("openai").pop().expect("a request").to_string();
    assert!(request.contains("To replace") && request.contains("To drop"));
    assert!(!canary.is_in(request.as_bytes()) && !by_hand.is_in(request.as_bytes()));
    let waits = app.list_in(project, &of(one))["suggestions"].clone();
    assert_eq!(
        waits[0]["suggestion"],
        json!({"kind": "add", "target": null, "named_number": 3, "named_elsewhere": true})
    );
    // Back in this plan it can be aimed at again.
    app.move_to(&tasks[0], Some(one)).expect("moves");
    let replace = "replace #3 | Another text | | done when: x";
    assert_eq!(check(&mut app, one, &[replace])["counts"]["suggested"], 1);

    // It moves away while the user looks at the suggestion.
    let waits = app.list_in(project, &of(one))["suggestions"].clone();
    let [drops, replaces] = [1, 2].map(|at| waits[at].clone());
    assert_eq!(drops["suggestion"]["kind"], "drop");
    assert_eq!(replaces["suggestion"]["kind"], "replace");
    for (suggestion, task) in [(&replaces, &tasks[0]), (&drops, &tasks[1])] {
        let before = app.task(task);
        for to in [Some(&*two), None] {
            app.move_to(task, to).expect("moves");
            assert_eq!(app.accept(suggestion), refused("suggestion_stale"));
            let now = app.task(&id(suggestion));
            assert_eq!(now["state"], "suggested");
            assert_eq!(now["suggestion"]["target"]["elsewhere"], true);
        }
        let now = app.move_to(task, Some(one)).expect("moves");
        assert_eq!(now, before, "nothing else has happened to it");
        app.accept(suggestion).expect("accepts");
    }
    assert_eq!(app.task(&tasks[0])["title"]["text"], "Another text");
    assert_eq!(app.task(&tasks[1])["state"], "dropped");
}

/// What a review says that is beside this plan, and what is in it and not in the
/// build.
#[test]
fn outside_scope_two_numbers() {
    let engine = start();
    let mut app = Follower::enter(&engine);
    let room = room(&mut app, &["ana"]);
    let (project, one) = (room.project.as_str(), room.session.as_str());
    let (two, three) = (app.session(project), app.session(project));
    // In each plan one that is open, one that is set aside and one suggestion. Two
    // of them have one more.
    for (at_place, session) in [one, &two, &three].into_iter().enumerate() {
        app.add_to(project, Some(session), &format!("Open {at_place}"));
        let said = app.says(session, None, "Hello.");
        let thread = app.fork(session, None, &said);
        let lines = [line(&format!("Aside {at_place}"))];
        app.says(session, Some(&thread), &with_list(&[&lines[0]]));
        let waits = app.list_in(project, &of(session))["suggestions"][0].clone();
        app.accept(&waits).expect("accepts");
        app.value("thread.discard", json!({"id": thread}));
        let waiting = line(&format!("Waits {at_place}"));
        app.says(session, None, &with_list(&[&waiting]));
    }
    app.add_to(project, Some(&two), "More");
    // The same without a plan. Nothing that waits is without one.
    app.add_to(project, None, "Nowhere");
    let said = app.says(&three, None, "Hello.");
    let thread = app.fork(&three, None, &said);
    let more = line("Aside nowhere");
    app.says(&three, Some(&thread), &with_list(&[&more]));
    let waits = app.list_in(project, &of(&three))["suggestions"][1].clone();
    let aside = app.accept(&waits).expect("accepts");
    app.move_to(&id(&aside), None).expect("moves");
    app.value("thread.discard", json!({"id": thread}));

    for (session, others, aside) in [
        (one, 3, "#2 Aside 0 (open)"),
        (&two, 2, "#5 Aside 1 (open)"),
        (&three, 3, "#8 Aside 2 (open)"),
    ] {
        let review = app.review_of(project, session);
        let outside = json!({"other_sessions": others, "no_session": 1});
        assert_eq!(review["outside_scope"], outside);
        assert_eq!(shown(&review["set_aside"]), [aside]);
        assert_eq!(review["waiting"], 1);
        assert_eq!(app.list_in(project, &of(session))["outside_scope"], outside);
    }
    let none = app.list_in(project, &json!("none"));
    assert_eq!(
        shown(&none["tasks"]),
        ["#11 Nowhere (open)", "#12 Aside nowhere (open)"]
    );
    assert_eq!(
        none["outside_scope"],
        json!({"other_sessions": 4, "no_session": 0})
    );
}

/// What comes from a thread goes and comes back with it, in whatever plan it is.
#[test]
fn thread_acts_in_every_plan() {
    let engine = start();
    let mut app = Follower::enter(&engine);
    let room = room(&mut app, &["ana"]);
    let (project, one) = (room.project.as_str(), room.session.as_str());
    let two = app.session(project);
    let said = app.says(one, None, "Hello.");
    let thread = app.fork(one, None, &said);
    let lines = [line("Stays"), line("Goes")];
    app.says(one, Some(&thread), &with_list(&[&lines[0], &lines[1]]));
    let made = [(), ()].map(|()| {
        let waits = first(&mut app, project);
        id(&app.accept(&waits).expect("accepts"))
    });
    app.add_to(project, Some(&two), "Its own");
    app.move_to(&made[1], Some(&two)).expect("moves");
    let counts = |app: &mut Follower, of: &str, id: &str| {
        app.value("tasks.counts", json!({"of": of, "id": id}))
    };
    let expected = json!({
        "waiting": 0, "accepted": 2, "open": 2, "open_elsewhere": 1, "in_plan": 0,
    });
    assert_eq!(counts(&mut app, "thread", &thread), expected);
    let mut of_session = expected.clone();
    of_session["in_plan"] = 1.into();
    assert_eq!(counts(&mut app, "session", one), of_session);
    // The same number for whoever has none of its own.
    let of_two = counts(&mut app, "session", &two);
    assert_eq!(
        of_two,
        json!({"waiting": 0, "accepted": 0, "open": 0, "open_elsewhere": 0, "in_plan": 2})
    );

    let confirmation = app.confirmed_of(project, &two);
    app.value("thread.discard", json!({"id": thread}));
    let begun = app.begin_of(project, &two, Some(&confirmation));
    assert_eq!(begun, refused("tasks_changed"));
    let review = app.review_of(project, &two);
    assert_eq!(shown(&review["set_aside"]), ["#2 Goes (open)"]);
    let back = app.value("thread.restore", json!({"id": thread}));
    assert_eq!(
        (&back["tasks"], &back["tasks_elsewhere"]),
        (&json!(2), &json!(1))
    );
    let review = app.review_of(project, &two);
    let there = review["tasks"].as_array().expect("a list").iter();
    let there: Vec<_> = there.map(|it| id(&it["task"])).collect();
    assert!(there.contains(&made[1]), "{review}");
    assert_eq!(app.call("test.rebuild", json!({})), true);
}

/// A file of the repository, however its lines are broken.
fn read(path: &str) -> String {
    let path = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../..")
        .join(path);
    let text = fs::read_to_string(path).expect("reads");
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// Whoever moves a task is told so, and the documents say what the engine does.
#[test]
fn sentences_are_true() {
    let engine = start();
    let mut app = Follower::enter(&engine);
    let room = room(&mut app, &["ana"]);
    let (project, one) = (room.project.as_str(), room.session.as_str());
    let [stays, goes] = ["Stays", "Goes"].map(|title| id(&app.add_to(project, Some(one), title)));
    let two = app.session(project);
    let review = app.review_of(project, one);
    app.move_to(&goes, Some(&two)).expect("moves");
    let change = |task: &str, number: u32, what: &str| json!([{"task_id": task, "number": number, "what": what}]);
    let now = app.confirm(&review).expect("an answer");
    assert_eq!(now["outcome"], "tasks_changed");
    assert_eq!(now["changes"], change(&goes, 2, "moved_out"));
    app.move_to(&goes, Some(one)).expect("moves");
    let now = app.confirm(&now).expect("an answer");
    assert_eq!(now["changes"], change(&goes, 2, "added"));
    // One that is off the list was not moved.
    let task = app.task(&stays);
    app.value("tasks.drop", at(&task));
    let now = app.confirm(&now).expect("an answer");
    assert_eq!(now["changes"], change(&stays, 1, "removed"));

    let tasks = read("docs/TASKS.md");
    for sentence in [
        "Every session has a plan of its own.",
        "With nothing in the plan",
        "A task was moved into the plan",
        "A task was moved out of the plan",
        "They can't be handed off until you move them.",
        "asked for, not known to be done",
        "named task #N, which is in another plan",
        "good for the plan of one session",
    ] {
        assert!(tasks.contains(sentence), "docs/TASKS.md: {sentence}");
    }
    let security = read("docs/SECURITY.md");
    for sentence in [
        "the plan of one session",
        "Nothing changes the tasks without a click of the user's",
        "`tasks.move` cannot be asked for by an outside tool",
    ] {
        assert!(security.contains(sentence), "docs/SECURITY.md: {sentence}");
    }
}

/// What a tool may do is in the registry, which no crate of the engine reads. Its test
/// has the entry of `tasks.move`: `scripts/lib/tool-registry.test.ts`.
#[test]
fn registry_and_docs() {
    let protocol = read("docs/PROTOCOL.md");
    for row in [
        "| `tasks.list` | `ListTasks` |",
        "| `tasks.move` | `MoveTask` |",
        "| `task_moved` |",
        "| `session_not_open` |",
        "| `confirmation_other_session` |",
    ] {
        assert!(protocol.contains(row), "docs/PROTOCOL.md: {row}");
    }
}
