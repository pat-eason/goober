//! Putting an item off in the decision inbox. It never loses one.

mod agents;
mod chat;
mod common;
mod delivery;
mod inbox;
mod layout;
mod projws;
mod tasks;
mod workspace;

use chat::Talk;
use inbox::{Desk, FAILS};
use layout::{another_window, database};
use projws::inbox::{DAY, Decide, MINUTE, ids, now, one_of};
use projws::path;
use serde_json::{Value, json};
use workspace::App;

fn refused(code: &str) -> Result<Value, String> {
    Err(code.to_owned())
}

/// What is stored of what was put off.
fn stored(desk: &mut Desk) -> u64 {
    desk.app().number("SELECT count(*) FROM inbox_later")
}

/// It is gone from the list and from the count until its time, and can be
/// found all the while.
#[test]
fn inbox_later() {
    let mut desk = Desk::new();
    let (_, _) = desk.setup_failed("broken", FAILS);
    desk.asks_to_spend();
    let (start, hour) = (now(), 60 * MINUTE);
    desk.app().at(Some(start));
    let shown = desk.app().one("setup_failed");
    let until = start + hour;
    let list = desk.app().later(&shown, Some(until)).expect("puts it off");
    assert_eq!(list["count"], json!({"open": 1, "stopped": 1, "later": 1}));
    let put_off = &list["later"][0];
    assert_eq!(put_off["later"], json!({"since": start, "until": until}));
    let mut same = put_off.clone();
    same["later"] = Value::Null;
    assert_eq!(same, shown, "all else about it is as it was");
    assert_eq!(list, desk.app().inbox());
    let rows = desk.app().got("inbox.list", json!({}))["rows"].clone();
    assert_eq!(rows[1]["later"], put_off["later"], "it is there as well");

    // In time, and the computer may have slept until then.
    desk.app().at(Some(until - 1));
    assert_eq!(desk.app().put_off().len(), 1);
    for time in [until, until + 2 * DAY] {
        desk.app().at(Some(time));
        assert_eq!(desk.app().put_off(), [""; 0], "{time}");
        assert_eq!(desk.app().one("setup_failed"), shown);
    }
    // A clock that is set back by years does not hide it for years.
    desk.app().at(Some(start - 1));
    assert_eq!(desk.app().one("setup_failed"), shown);

    // Put off again, and wanted back before the time.
    desk.app().at(Some(start));
    for _ in 0..2 {
        desk.app().later(&shown, Some(start + 1)).expect("does");
    }
    let list = desk.app().later(&shown, Some(start + DAY)).expect("does");
    assert_eq!(list["later"][0]["later"]["until"], start + DAY);
    let list = desk.app().unlater(&list["later"][0]).expect("takes back");
    assert_eq!(one_of(&list, "setup_failed"), shown);
    assert_eq!(stored(&mut desk), 0);
    assert_eq!(desk.app().unlater(&shown).expect("does nothing"), list);

    // An answer does not need it back.
    let spend = desk.app().one("burst_asks");
    let list = desk.app().later(&spend, Some(start + DAY)).expect("does");
    let spend = list["later"][0].clone();
    assert_eq!(spend["answers"][1]["answer"], "stop");
    let list = desk.app().click(&spend, "stop").expect("answers");
    assert_eq!(list["later"], json!([]));
}

/// Everything that `work_layout.marks` says about all projects: each tab with its
/// mark, then how many of them wait, and how many runs work.
fn marks(desk: &mut Desk) -> (Vec<String>, u64, u64) {
    let projects = desk.app().query("SELECT id FROM project");
    let (mut tabs, mut waiting, mut working) = (Vec::new(), 0, 0);
    for project in projects.into_iter().flatten() {
        let params = json!({"project_id": project});
        let places = desk.app().call("work_layout.marks", params);
        for place in places.as_array().expect("a list") {
            waiting += place["waiting"].as_u64().expect("a number");
            working += place["runs_working"].as_u64().expect("a number");
            for tab in place["tabs"].as_array().expect("a list") {
                let text = |it: &Value| it.as_str().expect("a text").to_owned();
                let why = [&tab["waiting"]["why"], &tab["unsure"]["why"]];
                let why = why.into_iter().find(|it| !it.is_null()).expect("a mark");
                tabs.push(format!("{} {}", text(why), text(&tab["ref"])));
            }
        }
    }
    tabs.sort();
    (tabs, waiting, working)
}

/// These tabs wait, each because of one thing, and no run works.
fn wait(tabs: &[&String]) -> (Vec<String>, u64, u64) {
    let mut tabs: Vec<_> = tabs.iter().copied().cloned().collect();
    tabs.sort();
    let waiting = u64::try_from(tabs.len()).expect("fits");
    (tabs, waiting, 0)
}

/// What is put off has no mark and is in no count of tabs. The inbox has it all
/// the while, and with its time or when it is taken back the mark is there again.
///
/// Broken in each of these ways it fails: `items` leaves out what is put off
/// (then a run and held agents are gone from `later` too), only decisions are
/// looked up, a run that is put off is `unsure`, and the marks have a clock of
/// their own.
#[test]
fn put_off_has_no_mark() {
    let mut desk = Desk::new();
    let (run, _tool) = desk.run_asks("asks", "make one");
    desk.asks_to_decide("Which color?");
    let held = desk.asks_to_spend();
    let decided_in = desk.room.session.clone();
    let start = now();
    desk.app().at(Some(start));
    let all = [
        ("run_asks", format!("run_asks {run}")),
        ("burst_asks", format!("burst_asks {held}")),
        ("decision_open", format!("decision_open {decided_in}")),
    ];
    let every: Vec<_> = all.iter().map(|(_, mark)| mark).collect();
    assert_eq!(marks(&mut desk), wait(&every));
    for (kind, mark) in &all {
        let others: Vec<_> = every.iter().copied().filter(|it| *it != mark).collect();
        let item = desk.app().one(kind);
        let until = start + DAY;
        let list = desk.app().later(&item, Some(until)).expect("puts it off");
        assert_eq!(marks(&mut desk), wait(&others), "{kind}");
        assert_eq!(list["later"][0]["id"], item["id"], "{kind}");
        assert_eq!(desk.app().inbox(), list);
        desk.app().unlater(&item).expect("takes it back");
        assert_eq!(marks(&mut desk), wait(&every), "{kind}");

        // Until its time, by the clock that the inbox has.
        desk.app().later(&item, Some(until)).expect("puts it off");
        for (time, there) in [(until - 1, &others), (until, &every), (start - 1, &every)] {
            desk.app().at(Some(time));
            assert_eq!(marks(&mut desk), wait(there), "{kind} at {time}");
        }
        desk.app().at(Some(start));
        desk.app().unlater(&item).expect("takes it back");
    }

    // All of them at once, one without a time.
    for (kind, _) in &all {
        let item = desk.app().one(kind);
        let until = (*kind != "run_asks").then_some(start + DAY);
        desk.app().later(&item, until).expect("puts it off");
    }
    assert_eq!(marks(&mut desk), wait(&[]));
    assert_eq!(desk.app().put_off().len(), 3);
}

/// A question that is another one waits, and its mark is back at once.
///
/// It fails when the marks go by the id of an item and not by its version.
#[test]
fn another_question_has_its_mark() {
    let mut desk = Desk::new();
    let far = Some(now() + 6 * DAY);
    let (run, mut tool) = desk.run_asks("asks", "make one");
    let item = desk.app().one("run_asks");
    desk.app().later(&item, far).expect("puts it off");
    assert_eq!(marks(&mut desk), wait(&[]));
    tool.fire("PostToolUse", json!({"tool_name": "Bash"}));
    desk.yard.until(&run, "working");
    assert_eq!(marks(&mut desk), (vec![], 0, 1));
    tool.asks("make one");
    desk.yard.until(&run, "needs_you");
    let of_run = format!("run_asks {run}");
    assert_eq!(marks(&mut desk), wait(&[&of_run]));

    // The next reply of the same round, with a price of its own.
    let agents = [desk.room.agents[0].clone(), desk.room.agents[1].clone()];
    let session = desk.session(&agents.each_ref().map(String::as_str));
    desk.app().limits(json!(0), json!("off"));
    desk.app().say(&session, "@ana @ben Go on.");
    desk.app().until("burst.waiting");
    let first = desk.app().one("burst_asks");
    let list = desk.app().later(&first, far).expect("puts it off");
    assert_eq!(marks(&mut desk), wait(&[&of_run]));
    desk.app()
        .click(&list["later"][0], "go_on")
        .expect("answers");
    desk.app().until("burst.waiting");
    let second = desk.app().one("burst_asks");
    assert_eq!(second["id"], first["id"]);
    let of_agents = format!("burst_asks {session}");
    assert_eq!(marks(&mut desk), wait(&[&of_run, &of_agents]));

    // A decision has one version today. This is one that was put off before it
    // got another.
    desk.app().no_limits();
    desk.asks_to_decide("Which color?");
    let item = desk.app().one("decision_open");
    desk.app().later(&item, far).expect("puts it off");
    assert_eq!(marks(&mut desk), wait(&[&of_run, &of_agents]));
    let version = item["version"].as_str().expect("a text");
    let (decision, _) = version.rsplit_once('.').expect("with a revision");
    let changed = database(&desk.yard.scene.engine.data_dir()).execute(
        "UPDATE inbox_later SET version = ?1 WHERE kind = 'decision_open'",
        [format!("{decision}.0")],
    );
    assert_eq!(changed.expect("updates"), 1);
    let of_decision = format!("decision_open {}", desk.room.session);
    assert_eq!(marks(&mut desk), wait(&[&of_run, &of_agents, &of_decision]));
    desk.app().one("decision_open");
}

/// For how long, and what cannot wait at all.
#[test]
fn how_long_something_waits() {
    let mut desk = Desk::new();
    desk.setup_failed("broken", FAILS);
    desk.request(Some("Some editor"));
    desk.suggest(&["Plant the beans"]);
    let (_, _tool) = desk.run_asks("asks", "make all");
    let start = now();
    desk.app().at(Some(start));
    let inbox = desk.app().inbox();
    let setup = one_of(&inbox, "setup_failed");
    for (until, code) in [
        (Some(start), "later_is_over"),
        (Some(start - 1), "later_is_over"),
        (Some(0), "later_is_over"),
        (Some(-1), "later_is_over"),
        (Some(i64::MIN), "later_is_over"),
        (Some(start + 7 * DAY + 1), "later_is_too_far"),
        (Some(i64::MAX), "later_is_too_far"),
        (None, "later_needs_a_time"),
    ] {
        assert_eq!(desk.app().later(&setup, until), refused(code), "{until:?}");
    }
    let request = one_of(&inbox, "request");
    for until in [Some(start + MINUTE), None] {
        assert_eq!(desk.app().later(&request, until), refused("cannot_wait"));
    }
    assert_eq!(desk.app().inbox(), inbox);
    assert_eq!(stored(&mut desk), 0);
    desk.app()
        .later(&setup, Some(start + 7 * DAY))
        .expect("a week");
    // What changes without the user can wait for that.
    for kind in ["run_asks", "tasks_suggested"] {
        let item = one_of(&inbox, kind);
        assert_eq!(item["can_wait"], "time_or_change");
        let list = desk.app().later(&item, None).expect("waits");
        let later = list["later"].as_array().expect("a list").iter();
        let found = later.clone().find(|it| it["id"] == item["id"]);
        let expected = json!({"since": start, "until": null});
        assert_eq!(found.expect("is there")["later"], expected);
    }
    desk.app().at(Some(start + 300 * DAY));
    assert_eq!(
        desk.app().put_off().len(),
        2,
        "only a change brings it back"
    );
}

/// What is new brings it back at once, however long it was put off.
#[test]
fn what_is_new_is_back() {
    let mut desk = Desk::new();
    let (run, mut tool) = desk.run_asks("asks", "make one");
    desk.suggest(&["Plant the beans"]);
    let (project, repository) = desk.setup_failed("broken", FAILS);
    let session = desk.asks_to_spend();
    let far = Some(now() + 6 * DAY);
    let inbox = desk.app().inbox();
    assert_eq!(ids(&inbox["items"]).len(), 4);
    for item in inbox["items"].as_array().expect("a list") {
        desk.app().later(item, far).expect("puts it off");
    }
    assert_eq!(desk.app().waits(), [""; 0]);

    // The second question of the same run.
    tool.fire("PostToolUse", json!({"tool_name": "Bash"}));
    desk.yard.until(&run, "working");
    assert_eq!(desk.app().put_off().len(), 3);
    tool.asks("make one");
    let back = desk.app().until_one("run_asks");
    assert_eq!(back["id"], one_of(&inbox, "run_asks")["id"]);

    // Another suggestion. That one of them is accepted is nothing new.
    desk.suggest(&["Water them"]);
    let back = desk.app().one("tasks_suggested");
    assert_eq!(back["count"], 2);
    desk.app().later(&back, None).expect("puts it off");
    let project_id = desk.room.project.clone();
    let list = tasks::Plan::list(desk.app(), &project_id);
    tasks::Plan::accept(desk.app(), &list["suggestions"][0]).expect("accepts");
    let put_off = desk.app().inbox()["later"].clone();
    let tasks = put_off.as_array().expect("a list").iter();
    let tasks = tasks.clone().find(|it| it["kind"] == "tasks_suggested");
    assert_eq!(tasks.expect("is there")["count"], 1);

    // The same setup that fails once more.
    let retry = desk.scene().retry(&project);
    desk.app().call("workspace.setup_retry", retry);
    desk.scene().settled(&workspace::id(&project));
    let back = desk.app().one("setup_failed");
    desk.app().later(&back, far).expect("puts it off");
    // And another command.
    desk.scene().set_setup(&repository, Some("exit 8"), &[]);
    let back = desk.app().one("setup_failed");
    assert_eq!(back["detail"]["setup"]["command"], "exit 8");

    // The question whether to go on, after the one before was answered.
    let burst = desk.app().page(&session)["burst"].clone();
    desk.app().value("burst.stop", json!({"id": burst["id"]}));
    desk.app().limits(json!(0), json!("off"));
    desk.app().say(&session, "Once more.");
    desk.app().until("burst.waiting");
    desk.app().one("burst_asks");
}

/// It holds in the next engine, also after a crash, and what has ended in the
/// meantime does not come back.
#[test]
fn put_off_across_a_restart() {
    let mut desk = Desk::new();
    let (project, _) = desk.setup_failed("broken", FAILS);
    desk.suggest(&["Plant the beans"]);
    let (_, away) = desk.folder_missing("gone");
    let (_, _finished) = desk.run_finished("finished");
    let until = now() + DAY;
    let inbox = desk.app().inbox();
    for item in inbox["items"].as_array().expect("a list") {
        desk.app().later(item, Some(until)).expect("puts it off");
    }
    let before = desk.app().inbox();
    assert_eq!(ids(&before["items"]), [""; 0]);
    assert_eq!(ids(&before["later"]).len(), 4);
    for killed in [true, false] {
        desk.yard = desk.yard.next_engine(killed);
        desk.scene().settled(&workspace::id(&project));
        assert_eq!(desk.app().inbox()["later"], before["later"], "{killed}");
    }

    // Two of them end now, and would have been back tomorrow.
    let gone = one_of(&json!({"items": before["later"]}), "folder_missing");
    let folder = gone["detail"]["folder"]["path"].as_str().expect("a path");
    std::fs::rename(away, folder).expect("renames");
    desk.app().call("workspace.check", json!({}));
    let room = desk.room.project.clone();
    let list = tasks::Plan::list(desk.app(), &room);
    tasks::Plan::accept(desk.app(), &list["suggestions"][0]).expect("accepts");
    let left = ["setup_failed", "run_finished"];
    let kinds = |ids: Vec<String>| -> Vec<String> {
        let kind = |it: String| it.split(' ').next().expect("a kind").to_owned();
        ids.into_iter().map(kind).collect()
    };
    assert_eq!(kinds(desk.app().put_off()), left);
    desk.app().at(Some(until));
    assert_eq!(kinds(desk.app().waits()), left);
    assert_eq!(desk.app().put_off(), [""; 0]);
    // The folder is gone again. That is a new item.
    let project = &gone["project_id"];
    let project = desk.app().value("project.get", json!({"id": project}));
    std::fs::remove_dir_all(path(&project)).expect("removes");
    desk.app().call("workspace.check", json!({}));
    desk.app().at(Some(until - 1));
    let again = desk.app().one("folder_missing");
    assert_eq!(again["id"], gone["id"]);
    assert_ne!(again["version"], gone["version"]);
    assert_eq!(desk.app().call("test.rebuild", json!({})), true);
    // What does not hide anything any more is not kept.
    assert_eq!(stored(&mut desk), 4);
    desk.app().at(Some(until));
    desk.app().unlater(&again).expect("does nothing");
    assert_eq!(stored(&mut desk), 0);
}

/// An item that ends and is there again as it was is still put off, whatever
/// else the user did in between.
#[test]
fn what_comes_back_as_it_was() {
    let mut desk = Desk::new();
    let start = now();
    desk.app().at(Some(start));
    let (broken, _) = desk.setup_failed("broken", FAILS);
    let (gone, away) = desk.folder_missing("gone");
    let setup = desk.app().one("setup_failed");
    let list = desk.app().later(&setup, Some(start + DAY)).expect("does");
    let folder = desk.app().one("folder_missing");
    let id = json!({"id": broken["id"]});
    desk.app().value("project.close", id.clone());
    assert_eq!(desk.app().inbox()["count"]["later"], 0);
    desk.app().later(&folder, Some(start + DAY)).expect("does");
    desk.app().unlater(&folder).expect("does");
    desk.app().value("project.reopen", id);
    assert_eq!(desk.app().inbox(), list);

    // The same with a folder that is away for a while: the failure is the one
    // from before.
    let folder = path(&broken);
    std::fs::rename(&folder, away.join("broken")).expect("renames");
    desk.app().call("workspace.check", json!({}));
    let missing = desk.app().inbox()["items"].clone();
    assert_eq!(
        missing.as_array().map(Vec::len),
        Some(2),
        "{gone} {missing}"
    );
    assert_eq!(desk.app().put_off(), [""; 0]);
    std::fs::rename(away.join("broken"), &folder).expect("renames");
    desk.app().call("workspace.check", json!({}));
    assert_eq!(desk.app().inbox(), list);
}

/// Another window is told of it, and also when the time has come while the
/// computer slept. No event says anything about it.
#[test]
fn others_are_told() {
    let mut desk = Desk::new();
    let mut other = another_window(&desk.yard.scene.engine);
    desk.setup_failed("broken", FAILS);
    let shown = desk.app().one("setup_failed");
    let events = desk.app().number("SELECT max(seq) FROM events");
    other.subscribe(events);
    let told = |other: &mut delivery::Follower| {
        let message = other.until("inbox.changed");
        assert_eq!(message["payload"], json!({}), "{message}");
        assert_eq!(message["seq"], Value::Null, "{message}");
    };
    let start = now();
    desk.app().at(Some(start));
    let list = desk.app().later(&shown, Some(start + DAY)).expect("does");
    told(&mut other);
    assert_eq!(other.inbox(), list);
    desk.app().unlater(&shown).expect("does");
    told(&mut other);
    assert_eq!(other.one("setup_failed"), shown);
    desk.app().later(&shown, Some(start + DAY)).expect("does");
    told(&mut other);
    assert_eq!(other.put_off().len(), 1);
    // Nobody says to the engine that it is another day.
    desk.app().at(Some(start + DAY));
    told(&mut other);
    assert_eq!(other.one("setup_failed"), shown);
    let now = desk.app().number("SELECT max(seq) FROM events");
    assert_eq!(now, events, "none of it is in the log");
}

/// Two windows put the same item off, take it back and answer it, all at once.
/// Whatever comes first, it is in exactly one place after that.
#[test]
fn later_from_two_windows() {
    let mut desk = Desk::new();
    let mut other = another_window(&desk.yard.scene.engine);
    desk.setup_failed("broken", FAILS);
    let shown = desk.app().one("setup_failed");
    for round in 0..40 {
        let until = now() + DAY + round;
        let later = json!({"id": shown["id"], "version": shown["version"], "until": until});
        let back = json!({"id": shown["id"], "version": shown["version"]});
        let (first, second) = if round % 2 == 0 {
            let first = desk.app().send("inbox.later", later);
            (first, other.send("inbox.unlater", back))
        } else {
            let first = desk.app().send("inbox.unlater", back);
            (first, other.send("inbox.later", later))
        };
        for answer in [desk.app().answer(first), other.answer(second)] {
            assert!(answer["error"].is_null(), "{answer}");
        }
        let inbox = desk.app().inbox();
        assert_eq!(inbox, other.inbox());
        assert_eq!(ids(&inbox["items"]).len() + ids(&inbox["later"]).len(), 1);
    }
}
