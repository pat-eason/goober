//! What is in the decision inbox, in which order, and how an item ends.

mod agents;
mod chat;
mod common;
mod delivery;
mod inbox;
mod layout;
mod projws;
mod tasks;
mod workspace;

use std::collections::BTreeSet;
use std::fs;
use std::path::Path;

use chat::Talk;
use common::wait_for;
use goober_engine::describe_protocol;
use goober_protocol::inbox::InboxKind;
use inbox::{Desk, FAILS};
use layout::{another_window, sources};
use projws::inbox::{DAY, Decide, ids, now, one_of};
use projws::path;
use serde_json::{Value, json};
use tasks::Plan;
use workspace::{App, id};

fn kinds(items: &Value) -> Vec<String> {
    let items = items.as_array().expect("a list").iter();
    let kind = |it: &Value| it["kind"].as_str().expect("a kind").to_owned();
    items.map(kind).collect()
}

/// One of each, in the order of the rules, although they came about the
/// other way round. The table for the user is compared in `services/inbox/words.rs`.
#[test]
fn inbox_order() {
    let mut desk = Desk::new();
    assert_eq!(desk.app().waits(), [""; 0]);
    desk.suggest(&["Plant the beans", "Water them"]);
    desk.asks_to_decide("Which beans?");
    let (finished, _tool) = desk.run_finished("finished");
    let (failed, _other) = desk.run_failed("failed");
    let cut_off = desk.run_cut_off("cut-off");
    let request = desk.request(Some("Some editor"));
    let (broken, _) = desk.setup_failed("broken", FAILS);
    let (gone, _) = desk.folder_missing("gone");
    let no_key = desk.has_no_key();
    let to_spend = desk.asks_to_spend();
    let for_today = desk.stopped_for_today();
    let used_up = desk.plan_is_used_up();
    let (asks, _third) = desk.run_asks("asks", "make all");

    let inbox = desk.app().inbox();
    let all = [
        "burst_held",
        "burst_asks",
        "burst_day_limit",
        "plan_used_up",
        "run_asks",
        "setup_failed",
        "folder_missing",
        "tasks_suggested",
        "decision_open",
        "run_finished",
        "run_failed",
        "run_cut_off",
        "request",
    ];
    assert_eq!(kinds(&inbox["items"]), all);
    assert_eq!(
        inbox["count"],
        json!({"open": 13, "stopped": 5, "later": 0})
    );

    let about = |kind: &str| one_of(&inbox, kind)["about"].clone();
    assert_eq!(about("burst_held")["session_id"], *no_key);
    assert_eq!(about("burst_asks")["session_id"], *to_spend);
    assert_eq!(about("burst_day_limit")["session_id"], *for_today);
    assert_eq!(about("plan_used_up")["session_id"], *used_up);
    for (kind, run) in [
        ("run_asks", &asks),
        ("run_finished", &finished),
        ("run_failed", &failed),
        ("run_cut_off", &cut_off),
    ] {
        assert_eq!(about(kind)["run_id"], **run);
        assert_eq!(about(kind)["tool"], "claude");
        assert_eq!(one_of(&inbox, kind)["open"]["place"], "run");
    }
    let tasks = one_of(&inbox, "tasks_suggested");
    assert_eq!(tasks["count"], 2);
    let first = json!([
        {"title": "Plant the beans", "change": "add", "agent": "ana"},
        {"title": "Water them", "change": "add", "agent": "ana"},
    ]);
    assert_eq!(tasks["detail"], json!({"tasks": {"first": first}}));
    assert_eq!(tasks["about"]["session_id"], *desk.room.session);
    assert_eq!(tasks["names"]["project"], "Pond");

    let setup = one_of(&inbox, "setup_failed");
    assert_eq!(
        setup["detail"]["setup"],
        json!({
            "command": FAILS, "copy_files": [],
            "failure": {"code": "setup_command_failed", "exit_code": 7, "file": null},
        })
    );
    assert_eq!(setup["project_id"], broken["id"]);
    assert_eq!(setup["names"]["project"], "broken");
    let folder = one_of(&inbox, "folder_missing");
    let place = json!({"folder": {"path": path(&gone)}});
    assert_eq!(folder["detail"], place);
    let asked = one_of(&inbox, "request");
    assert_eq!(asked["id"], format!("request:{request}"));
    assert_eq!(asked["detail"]["request"]["from"], "Some editor");
    assert_eq!(asked["can_wait"], Value::Null);
    let lost = one_of(&inbox, "run_cut_off");
    assert_eq!(lost["detail"], json!({"run": {"question_lost": true}}));
    let note = "The question was not kept. Open the terminal.";
    assert_eq!(lost["note"], note);

    // The tools read the same list, in the same order.
    let list = desk.app().got("inbox.list", json!({}));
    assert_eq!(ids(&list["rows"]), ids(&inbox["items"]));
    assert_eq!(list["count"], inbox["count"]);
    assert_eq!(desk.app().got("inbox.count", json!({})), inbox["count"]);

    // The limit is said by the agents that it stops. Without them it is an item
    // of its own, as old as the reply that came to it: that was before all else.
    let burst = one_of(&inbox, "burst_day_limit")["about"]["burst_id"].clone();
    desk.app().value("burst.stop", json!({"id": burst}));
    let inbox = desk.app().inbox();
    let expected = [
        "burst_held",
        "burst_asks",
        "plan_used_up",
        "run_asks",
        "day_limit",
        "setup_failed",
    ];
    assert_eq!(kinds(&inbox["items"])[..6], expected);
    let day = one_of(&inbox, "day_limit");
    let first = desk.app().number("SELECT min(ts) FROM usage_event");
    assert_eq!(day["since"], first);
    let spent = json!({"spent_micro_usd": 220,"limit_micro_usd": 1});
    assert_eq!(day["detail"], json!({ "day": spent }));
    assert_eq!(day["project_id"], Value::Null);

    // Every kind that there is was in one of the two lists.
    let all: BTreeSet<_> = all.into_iter().chain(expected).collect();
    assert_eq!(all.len(), InboxKind::ALL.len());
}

/// There is one order, for every window and for tools. The user goes from the
/// first item to the next, and after each step all of them name the same one.
#[test]
fn one_order_one_list() {
    let mut desk = Desk::new();
    let mut other = another_window(&desk.yard.scene.engine);
    desk.suggest(&["Plant the beans"]);
    let (_, _finished) = desk.run_finished("finished");
    desk.setup_failed("broken", FAILS);
    desk.folder_missing("gone");
    desk.asks_to_spend();
    let (_, _asks) = desk.run_asks("asks", "make all");
    let expected = [
        ("burst_asks", 1),
        ("run_asks", 1),
        ("setup_failed", 2),
        ("folder_missing", 2),
        ("tasks_suggested", 3),
        ("run_finished", 3),
    ];
    for step in 0..=expected.len() {
        let inbox = desk.app().inbox();
        let items = inbox["items"].as_array().expect("a list");
        let those: Vec<_> = items
            .iter()
            .map(|it| (it["kind"].as_str().expect("a kind"), it["class"].clone()))
            .collect();
        let left: Vec<_> = expected[step..]
            .iter()
            .map(|(kind, class)| (*kind, json!(class)))
            .collect();
        assert_eq!(those, left);
        assert_eq!(other.inbox(), inbox);
        // Those that are put off come after all that wait.
        let list = desk.app().got("inbox.list", json!({}));
        let mut all = ids(&inbox["items"]);
        all.extend(ids(&inbox["later"]));
        assert_eq!(ids(&list["rows"]), all);

        let Some(next) = items.first() else {
            continue;
        };
        if step == 0 {
            desk.app().click(next, "stop").expect("answers");
        } else {
            let until = Some(now() + DAY);
            desk.app().later(next, until).expect("puts it off");
        }
    }
    assert_eq!(desk.app().put_off().len(), expected.len() - 1);
}

/// Whoever ends it and wherever, it is gone for both windows, and both are
/// told of it by an event.
#[test]
fn inbox_derived_ends() {
    let mut desk = Desk::new();
    let mut other = another_window(&desk.yard.scene.engine);
    desk.suggest(&["Plant the beans", "Water them"]);
    let (finished, _finished) = desk.run_finished("finished");
    let request = desk.request(None);
    let (broken, repository) = desk.setup_failed("broken", FAILS);
    let (gone, away) = desk.folder_missing("gone");
    let session = desk.asks_to_spend();
    let (asks, mut tool) = desk.run_asks("asks", "make all");
    let both = |desk: &mut Desk, other: &mut delivery::Follower| {
        let (one, two) = (desk.app().inbox(), other.inbox());
        assert_eq!(one, two);
        kinds(&one["items"])
    };
    let all = both(&mut desk, &mut other);
    assert_eq!(all.len(), 7, "{all:?}");
    let last = desk.app().number("SELECT max(seq) FROM events");
    other.subscribe(last);

    // In the terminal of the run.
    tool.fire("PostToolUse", json!({"tool_name": "Bash"}));
    desk.yard.until(&asks, "working");
    assert_eq!(other.until("coding_run.working")["entity_id"], *asks);
    // In the chat.
    let burst = desk.app().page(&session)["burst"].clone();
    let go_on = json!({"id": burst["id"], "question": burst["question"]["id"]});
    desk.app().replies(&["Here I am."]);
    desk.app().value("burst.continue", go_on);
    other.until("burst.finished");
    // On the page of the project.
    desk.scene().set_setup(&repository, Some("echo fine"), &[]);
    let retry = desk.scene().retry(&broken);
    desk.app().call("workspace.setup_retry", retry);
    other.until("workspace.ready");
    // In the Finder.
    fs::rename(away, path(&gone)).expect("renames");
    desk.app().call("workspace.check", json!({}));
    // By looking at it.
    desk.app().call("coding_run.seen", json!({"id": finished}));
    assert_eq!(other.until("coding_run.seen")["entity_id"], *finished);
    // Where it was asked.
    desk.app().call("test.request_used", json!(request));
    let left = both(&mut desk, &mut other);
    assert_eq!(left, ["tasks_suggested"]);

    // One by one in the plan. The item is there until the last of them.
    let version = desk.app().one("tasks_suggested")["version"].clone();
    let project = desk.room.project.clone();
    let list = desk.app().list(&project);
    desk.app().accept(&list["suggestions"][0]).expect("accepts");
    let one = other.one("tasks_suggested");
    assert_eq!((&one["count"], &one["version"]), (&json!(1), &version));
    let last = &list["suggestions"][1];
    let skip = json!({"task_id": last["id"], "revision": last["revision"]});
    desk.app().value("tasks.drop", skip);
    assert_eq!(both(&mut desk, &mut other), [""; 0]);
    assert_eq!(desk.app().call("test.rebuild", json!({})), true);
}

/// Nothing waits in a project that is closed, and it waits again when that is
/// opened. What was finished before there was an inbox is not brought up.
#[test]
fn closed_projects_do_not_wait() {
    let mut desk = Desk::new();
    desk.suggest(&["Plant the beans"]);
    let (broken, _) = desk.setup_failed("broken", FAILS);
    let of_broken = json!({"id": broken["id"]});
    let of_room = json!({"id": desk.room.project});
    for project in [&of_broken, &of_room] {
        desk.app().value("project.close", project.clone());
    }
    assert_eq!(desk.app().waits(), [""; 0]);
    for project in [&of_broken, &of_room] {
        desk.app().value("project.reopen", project.clone());
    }
    let waits = kinds(&desk.app().inbox()["items"]);
    assert_eq!(waits, ["setup_failed", "tasks_suggested"]);

    let (_, _tool) = desk.run_finished("finished");
    desk.app().until_one("run_finished");
    let last = desk.app().number("SELECT max(seq) FROM events").to_string();
    let db = layout::database(&desk.yard.scene.engine.data_dir());
    let changed = db.execute("UPDATE inbox_start SET seq = ?1", [last]);
    assert_eq!(changed.expect("updates"), 1);
    assert_eq!(kinds(&desk.app().inbox()["items"]), waits);
}

/// A call has one item in it, and only Goober's own questions are answered.
#[test]
fn inbox_no_answer_all() {
    let described = describe_protocol();
    let methods = described["methods"].as_array().expect("a list").iter();
    let names = methods.map(|it| it["name"].as_str().expect("a name").to_owned());
    let names: Vec<_> = names.filter(|it| it.starts_with("inbox.")).collect();
    let ours = [
        "inbox.answer",
        "inbox.count",
        "inbox.items",
        "inbox.later",
        "inbox.list",
        "inbox.news",
        "inbox.unlater",
    ];
    assert_eq!(names, ours);

    let mut desk = Desk::new();
    desk.suggest(&["Plant the beans"]);
    let (_, _finished) = desk.run_finished("finished");
    desk.run_cut_off("cut-off");
    desk.request(Some("Some editor"));
    desk.setup_failed("broken", FAILS);
    desk.folder_missing("gone");
    desk.has_no_key();
    desk.asks_to_spend();
    desk.stopped_for_today();
    let (_, _tool) = desk.run_asks("asks", "make all");

    let before = desk.app().inbox();
    let items = before["items"].as_array().expect("a list");
    assert_eq!(items.len(), 10);
    let events = desk.app().number("SELECT count(*) FROM events");
    let mut offered = Vec::new();
    for item in items {
        let kind = item["kind"].as_str().expect("a kind");
        for answer in ["go_on", "stop", "run_setup_again"] {
            let offers = item["answers"].as_array().expect("a list").iter();
            if offers.clone().any(|it| it["answer"] == answer) {
                offered.push(format!("{kind} {answer}"));
            } else {
                let refused = desk.app().click(item, answer);
                assert_eq!(refused, Err("not_answered_here".to_owned()), "{kind}");
            }
        }
    }
    let only = [
        "burst_asks go_on",
        "burst_asks stop",
        "burst_day_limit go_on",
        "burst_day_limit stop",
        "setup_failed run_setup_again",
    ];
    assert_eq!(offered, only);
    // Nor are there two in one call.
    let item = one_of(&before, "burst_asks");
    let (id, version) = (&item["id"], &item["version"]);
    for wrong in [
        json!({"id": [id, id], "version": version, "answer": "stop"}),
        json!({"id": id, "version": version, "answer": ["stop"]}),
        json!({"id": id, "version": version, "answer": "stop", "all": true}),
        json!([{"id": id, "version": version, "answer": "stop"}]),
        json!({"id": id, "answer": "stop"}),
        json!({"id": id, "version": null, "answer": "stop"}),
    ] {
        for method in ["inbox.answer", "inbox.later", "inbox.unlater"] {
            let code = desk.app().code(method, wrong.clone());
            assert_eq!(code, "bad_params", "{method} {wrong}");
        }
    }
    assert_eq!(desk.app().inbox(), before);
    let now = desk.app().number("SELECT count(*) FROM events");
    assert_eq!(now, events, "nothing has happened");
}

/// What needs no answer is not in the list and not counted.
#[test]
fn inbox_news_apart() {
    let mut desk = Desk::new();
    let news = |desk: &mut Desk| desk.app().got("inbox.news", json!({}))["news"].clone();
    assert_eq!(news(&mut desk), json!([]));
    let (run, mut tool) = desk.run_finished("finished");
    assert_eq!(kinds(&desk.app().inbox()["items"]), ["run_finished"]);
    assert_eq!(news(&mut desk), json!([]), "it waits");
    desk.app().call("coding_run.seen", json!({"id": run}));
    assert_eq!(desk.app().waits(), [""; 0]);
    let now = news(&mut desk);
    assert_eq!(kinds(&now), ["run_finished"]);
    let done = "SELECT max(ts) FROM events WHERE kind = 'coding_run.done'";
    assert_eq!(now[0]["at"], desk.app().number(done));
    assert_eq!(now[0]["about"]["run_id"], *run);
    assert_eq!(now[0]["title"], "A coding agent is finished");
    // Looking once more changes nothing, and neither does the end of the program.
    let events = desk.app().number("SELECT count(*) FROM events");
    desk.app().call("coding_run.seen", json!({"id": run}));
    assert_eq!(desk.app().number("SELECT count(*) FROM events"), events);
    tool.order(json!({"exit": 0}));
    desk.yard.until(&run, "ended");
    assert_eq!(desk.app().waits(), [""; 0]);
    assert_eq!(news(&mut desk), now);

    // A run that failed waits, and is no news once the user has seen it.
    let (failed, _failed) = desk.run_failed("failed");
    desk.app().call("coding_run.seen", json!({"id": failed}));
    assert_eq!(desk.app().waits(), [""; 0]);
    assert_eq!(news(&mut desk), now);

    let session = desk.room.session.clone();
    let said = desk.app().talk(&session, None, "@ana Hi.", &["Hello."]);
    let thread = desk.app().fork(&session, None, &said[0]);
    desk.app()
        .talk(&session, Some(&thread), "@ana More.", &["Yes."]);
    let how = json!({"mode": "recap", "text": "We agreed."});
    desk.app().merge(&thread, how).expect("merges");
    let now = news(&mut desk);
    assert_eq!(kinds(&now), ["thread_merged", "run_finished"]);
    assert_eq!(now[0]["about"]["thread_id"], *thread);
    let count = desk.app().got("inbox.count", json!({}));
    assert_eq!(count, json!({"open": 0, "stopped": 0, "later": 0}));
    // The next thing that waits changes the one and not the other.
    desk.asks_to_spend();
    assert_eq!(desk.app().got("inbox.count", json!({}))["open"], 1);
    assert_eq!(news(&mut desk), now);
}

/// The number of runs that ask and of agents that are held is that of the
/// tabs that wait, whatever happens.
#[test]
fn inbox_same_source_as_tabs() {
    let mut desk = Desk::new();
    let same = |desk: &mut Desk, expected: usize| {
        let (tabs, items) = (desk.tabs_that_wait(), desk.stopped());
        assert_eq!((tabs, items), (expected, expected));
    };
    same(&mut desk, 0);
    let (first, mut tool) = desk.run_asks("first", "make all");
    same(&mut desk, 1);
    desk.has_no_key();
    desk.asks_to_spend();
    same(&mut desk, 3);
    let (_, _working) = desk.works("works");
    let (_, _finished) = desk.run_finished("finished");
    desk.setup_failed("broken", FAILS);
    same(&mut desk, 3);
    let item = desk.app().one("burst_asks");
    let later = Some(projws::inbox::now() + projws::inbox::DAY);
    desk.app().later(&item, later).expect("puts it off");
    same(&mut desk, 2);
    tool.fire("PostToolUse", json!({"tool_name": "Bash"}));
    desk.yard.until(&first, "working");
    same(&mut desk, 1);
    desk.app().unlater(&item).expect("takes it back");
    same(&mut desk, 2);
    // One that has reported nothing for a while: nobody can tell.
    desk.yard.waits(json!({"sign_ms": 200}));
    let (silent, mut tool) = desk.shop.start(&mut desk.yard, "silent");
    tool.prompted();
    desk.yard.until(&silent, "unknown");
    same(&mut desk, 2);
}

/// And the inbox has no other way to know it.
#[test]
fn nothing_else_says_what_waits() {
    let of_inbox = |name: &str| name.starts_with("services/inbox/");
    let sources = sources(Path::new(env!("CARGO_MANIFEST_DIR")));
    let ours: Vec<_> = sources.iter().filter(|it| of_inbox(&it.0)).collect();
    assert!(ours.len() >= 5, "{}", ours.len());
    let mut asked = 0;
    for (name, text) in ours {
        let text = text.replace('"', "'");
        let words: Vec<_> = text.split_whitespace().collect();
        let text = words.join(" ");
        for wrong in ["'needs_you'", "'waiting'", "question_seq", "FROM burst"] {
            assert!(!text.contains(wrong), "{name} asks for {wrong}");
        }
        assert!(!text.contains("JOIN burst"), "{name}");
        asked += text.matches("waiting::items(").count();
    }
    assert_eq!(asked, 1);
}

/// What a run asks is there as soon as the engine says that it asks, and never
/// one that has been answered.
#[test]
fn a_question_and_the_next_one() {
    let mut desk = Desk::new();
    let (run, mut tool) = desk.run_asks("asks", "make one");
    let first = desk.app().one("run_asks");
    let asked = &first["detail"]["question"]["question"];
    assert_eq!(
        (&asked["tool"], &asked["text"]),
        (&json!("Bash"), &json!("make one"))
    );
    assert_eq!(first["about"]["terminal_id"], *tool.terminal);
    let mut versions = vec![first["version"].clone()];
    let mut since = first["since"].clone();
    // The same words again, and others: each is another question.
    for command in ["make one", "make two", "make one"] {
        tool.fire("PostToolUse", json!({"tool_name": "Bash"}));
        desk.yard.until(&run, "working");
        assert_eq!(desk.app().waits(), [""; 0]);
        tool.asks(command);
        let next = desk.app().until_one("run_asks");
        assert_eq!(next["detail"]["question"]["question"]["text"], command);
        assert_eq!(next["id"], first["id"]);
        assert!(!versions.contains(&next["version"]), "{next}");
        assert!(next["since"].as_i64() >= since.as_i64());
        versions.push(next["version"].clone());
        since = next["since"].clone();
    }
    // One after the other without an answer in between.
    tool.asks("make three");
    wait_for("the next question", || {
        let now = desk.app().one("run_asks");
        let text = &now["detail"]["question"]["question"]["text"];
        (*text == "make three" && !versions.contains(&now["version"])).then_some(())
    });
    assert_eq!(id(&json!({"id": run})), run);
}
