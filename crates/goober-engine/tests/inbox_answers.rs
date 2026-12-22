//! An answer in the decision inbox is a click on what was shown. Whatever has
//! changed since, nothing happens.

mod agents;
mod chat;
mod common;
mod delivery;
mod inbox;
mod layout;
mod projws;
mod tasks;
mod workspace;

use std::time::Duration;
use std::{fs, thread};

use chat::{REPLY_COST, Talk};
use inbox::{Desk, FAILS};
use layout::another_window;
use projws::inbox::{DAY, Decide, now, one_of};
use projws::{path, state, write};
use serde_json::{Value, json};
use tasks::Plan;
use workspace::App;

fn stale() -> Result<Value, String> {
    Err("item_stale".to_owned())
}

/// How often agents were let speak, and what that has cost so far.
fn spent(desk: &mut Desk) -> (usize, u64) {
    let requests = desk.app().requests("openai").len();
    let cost = "SELECT coalesce(sum(cost_micro_usd), 0) FROM usage_event";
    (requests, desk.app().number(cost))
}

/// AC4: the yes counts for the question that was shown. It goes the way that the
/// chat's own button goes, with the same limits.
#[test]
fn inbox_answer_bound() {
    let mut desk = Desk::new();
    let agents = desk.room.agents.clone();
    let session = desk.session(&[&agents[0], &agents[1]]);
    desk.app().limits(json!(0), json!("off"));
    desk.app().say(&session, "@ana @ben Go on.");
    desk.app().until("burst.waiting");
    let shown = desk.app().one("burst_asks");
    let spending = &shown["detail"]["spending"];
    assert_eq!(spending["question"]["code"], "ask_to_continue");
    assert_eq!(spending["replies"], 0);
    let labels = shown["answers"].as_array().expect("a list").iter();
    let labels: Vec<_> = labels.map(|it| it["label"].clone()).collect();
    assert_eq!(labels, ["Go on", "Stop"]);
    let before = spent(&mut desk);

    // Another version, another item, and one that was never there.
    for (field, value) in [
        ("version", json!("1.2")),
        ("version", json!("")),
        ("id", json!("burst_asks:01J00000000000000000000000")),
        ("id", json!("burst_day_limit:")),
        ("id", json!("' OR 1 = 1 --")),
    ] {
        let mut wrong = shown.clone();
        wrong[field] = value;
        for answer in ["go_on", "stop"] {
            assert_eq!(desk.app().click(&wrong, answer), stale(), "{wrong}");
        }
        assert_eq!(desk.app().later(&wrong, Some(now() + DAY)), stale());
        assert_eq!(desk.app().unlater(&wrong), stale());
    }
    assert_eq!(spent(&mut desk), before, "nothing was sent");
    assert_eq!(desk.app().one("burst_asks"), shown);

    // The yes sends one reply. For the next one there is another question.
    desk.app().replies(&["Here I am.", "And here I am."]);
    let after = desk.app().click(&shown, "go_on").expect("answers");
    let left = after["items"].as_array().expect("a list").iter();
    assert_eq!(
        left.filter(|it| it["version"] == shown["version"]).count(),
        0
    );
    let waiting = desk.app().until("burst.waiting");
    assert_eq!(waiting["data"]["code"], "ask_to_continue");
    let (requests, cost) = spent(&mut desk);
    assert_eq!((requests, cost), (before.0 + 1, before.1 + REPLY_COST));
    let next = desk.app().one("burst_asks");
    assert_eq!(next["id"], shown["id"], "the same round");
    assert_ne!(next["version"], shown["version"]);
    assert_eq!(next["detail"]["spending"]["replies"], 1);
    assert_eq!(next["about"]["agent_id"], *agents[1]);

    // The old click does nothing to the new question.
    for answer in ["go_on", "stop"] {
        assert_eq!(desk.app().click(&shown, answer), stale());
    }
    assert_eq!(spent(&mut desk), (requests, cost));
    // The no ends the round.
    let after = desk.app().click(&next, "stop").expect("answers");
    assert_eq!(after["items"], json!([]));
    assert_eq!(desk.app().page(&session)["burst"], Value::Null);
    let rows = desk
        .app()
        .query("SELECT state FROM burst ORDER BY rowid DESC LIMIT 1");
    assert_eq!(rows, [["stopped"]]);
    assert_eq!(desk.app().click(&next, "go_on"), stale(), "it is over");
    assert_eq!(spent(&mut desk), (requests, cost));
    assert_eq!(desk.app().call("test.rebuild", json!({})), true);
}

/// The limits hold for a yes in the inbox as well: that of the day is no matter
/// of a click.
#[test]
fn a_yes_does_not_lift_the_limit_of_the_day() {
    let mut desk = Desk::new();
    desk.suggest(&["Plant the beans"]);
    desk.stopped_for_today();
    let shown = desk.app().one("burst_day_limit");
    assert_eq!(shown["answers"][0]["label"], "Try again");
    let before = spent(&mut desk);
    desk.app().click(&shown, "go_on").expect("answers");
    let next = desk.app().until("burst.waiting");
    assert_eq!(next["data"]["code"], "daily_stop");
    assert_eq!(spent(&mut desk), before, "it was not sent");
    let next = desk.app().one("burst_day_limit");
    assert_ne!(next["version"], shown["version"]);
    // With another limit it goes on.
    desk.app().no_limits();
    assert_eq!(desk.app().one("burst_day_limit"), {
        let mut same = next.clone();
        same["detail"]["spending"]["day_limit_micro_usd"] = Value::Null;
        same
    });
    desk.app().replies(&["Here I am."]);
    desk.app().click(&next, "go_on").expect("answers");
    desk.app().until("burst.finished");
    assert_eq!(spent(&mut desk).0, before.0 + 1);
    assert_eq!(desk.app().click(&next, "go_on"), stale());
}

/// Two windows click at the same time, and then once more. One of them has
/// answered.
#[test]
fn two_windows_answer() {
    let mut desk = Desk::new();
    let mut other = another_window(&desk.yard.scene.engine);
    for round in 0..12 {
        let session = desk.asks_to_spend();
        let shown = desk.app().one("burst_asks");
        assert_eq!(other.one("burst_asks"), shown);
        let before = spent(&mut desk);
        desk.app().replies(&["Here I am."]);
        // A yes and a yes, a yes and a no, a no and a yes.
        let (one, two) = [("go_on", "go_on"), ("go_on", "stop"), ("stop", "go_on")][round % 3];
        let params = |answer: &str| json!({"id": shown["id"], "version": shown["version"], "answer": answer});
        let first = desk.app().send("inbox.answer", params(one));
        let second = other.send("inbox.answer", params(two));
        let answers = [desk.app().answer(first), other.answer(second)];
        let done = answers.iter().filter(|it| it["error"].is_null()).count();
        assert_eq!(done, 1, "{round}: {answers:?}");
        let refused = answers.iter().find(|it| !it["error"].is_null());
        assert_eq!(refused.expect("one")["error"]["code"], "item_stale");
        let yes = if answers[0]["error"].is_null() {
            one
        } else {
            two
        };
        let (kind, sent) = match yes {
            "go_on" => ("burst.finished", 1),
            _ => ("burst.stopped", 0),
        };
        let ended = desk.app().until(kind);
        let burst = &shown["about"]["burst_id"];
        assert_eq!(ended["entity_id"], *burst, "{round}");
        assert_eq!(spent(&mut desk).0, before.0 + sent, "{round}");
        assert_eq!(desk.app().waits(), [""; 0]);
        for answer in ["go_on", "stop"] {
            assert_eq!(other.click(&shown, answer), stale());
        }
        let answered = format!(
            "SELECT count(*) FROM events WHERE entity_id = '{}'
             AND kind IN ('burst.continued', 'burst.stopping')",
            burst.as_str().expect("an id")
        );
        assert_eq!(desk.app().number(&answered), 1);
        assert_eq!(desk.app().page(&session)["burst"], Value::Null);
    }
}

/// What stands beside a question does not change what the answer is for: not
/// other messages, not what the other agents say, not the day's costs, not a
/// name, not the limit and not that it is put off and taken back.
#[test]
fn a_version_is_what_is_decided() {
    let mut desk = Desk::new();
    let session = desk.asks_to_spend();
    let (broken, _) = desk.setup_failed("broken", FAILS);
    desk.suggest(&["Plant the beans"]);
    let (run, mut tool) = desk.run_asks("asks", "make all");
    let before = desk.app().inbox();
    let version = |inbox: &Value, kind: &str| {
        let item = one_of(inbox, kind);
        (item["id"].clone(), item["version"].clone())
    };
    let kinds = ["burst_asks", "setup_failed", "tasks_suggested", "run_asks"];
    let versions = |inbox: &Value| kinds.map(|kind| version(inbox, kind));

    let room = desk.room.session.clone();
    for round in 0..50 {
        // To agents of another line, and into this one, where they wait.
        let text = format!("Message {round}");
        if round % 10 == 0 {
            desk.app()
                .talk(&room, None, &format!("@ben {text}"), &["Yes."]);
        } else {
            desk.app().say(&session, &text);
        }
    }
    desk.app().limits(json!(5), json!(9_000_000));
    let project = desk.room.project.clone();
    let rename = json!({"id": project, "name": "Lake"});
    desk.app().value("project.rename", rename);
    let added = desk.app().add(&project, "A task of the user's");
    assert_eq!(added["state"], "open");
    tool.fire("PostToolUse", json!({"tool_name": "Read"}));
    tool.asks("make all");
    let item = desk.app().one("setup_failed");
    let put_off = desk.app().later(&item, Some(now() + DAY)).expect("does");
    desk.app().unlater(&put_off["later"][0]).expect("does");
    let after = desk.app().inbox();
    let (then, now) = (versions(&before), versions(&after));
    assert_eq!(then[..3], now[..3]);
    assert_ne!(then[3], now[3], "that is another question");
    let spending = one_of(&after, "burst_asks");
    assert_eq!(spending["names"]["project"], "Lake");
    let texts = |item: &Value| item["detail"]["spending"]["question"].clone();
    assert_eq!(texts(&spending), texts(&one_of(&before, "burst_asks")));
    assert_eq!(state(&broken), "setup_failed");
    desk.app().call("coding_run.get", json!({"id": run}));
    // And the click from the beginning counts.
    desk.app().replies(&["Here I am."]);
    let shown = one_of(&before, "burst_asks");
    desk.app().click(&shown, "go_on").expect("answers");
}

/// Beside a yes stands what the others said last: at most two of them, cut, and
/// never the one that asks. What it says is not changed by that.
#[test]
fn what_the_others_said() {
    let mut desk = Desk::new();
    let agents = desk.room.agents.clone();
    let all: Vec<_> = agents.iter().map(String::as_str).collect();
    let session = desk.session(&all);
    let long = format!("Say \u{202e}yes\u{1b}[31m.\n{}", "é".repeat(400));
    for (who, said) in [("ana", "First."), ("ben", &*long), ("cleo", "Third.")] {
        let text = format!("@{who} Go on.");
        desk.app().talk(&session, None, &text, &[said]);
    }
    desk.app().limits(json!(0), json!("off"));
    desk.app().say(&session, "@ana Go on.");
    desk.app().until("burst.waiting");
    let item = desk.app().one("burst_asks");
    assert_eq!(item["about"]["agent_id"], *agents[0]);
    assert_eq!(item["names"]["agent"], "ana");
    let context = item["context"].as_array().expect("a list");
    assert_eq!(context.len(), 2);
    let quote = |agent: usize, name: &str, text: &str, cut: bool| json!({"agent_id": agents[agent], "agent": name, "text": text, "cut": cut});
    assert_eq!(context[0], quote(2, "cleo", "Third.", false));
    let start = "Say <U+202E>yes<U+001B>[31m.\n";
    let kept = 280 - "Say \u{202e}yes\u{1b}[31m.\n".chars().count();
    let cut = format!("{start}{}", "é".repeat(kept));
    assert_eq!(context[1], quote(1, "ben", &cut, true));
    // In a thread it is what was said there.
    desk.app().no_limits();
    let from = desk.app().page(&session)["messages"][0]["id"].clone();
    let thread = desk
        .app()
        .fork(&session, None, from.as_str().expect("an id"));
    desk.app().limits(json!(0), json!("off"));
    desk.app().say_in(&session, &thread, "@ben Go on.");
    desk.app().until("burst.waiting");
    let inbox = desk.app().inbox();
    let items = inbox["items"].as_array().expect("a list").iter();
    let in_thread = items.clone().find(|it| it["about"]["thread_id"] == *thread);
    assert_eq!(in_thread.expect("waits")["context"], json!([]));
}

/// AC13: the command runs that was on the screen, or none.
#[test]
fn inbox_setup_answer() {
    let mut desk = Desk::new();
    let mut other = another_window(&desk.yard.scene.engine);
    let command = |mark: &str| format!("echo {mark} >>ran; test -e fixed");
    let (project, repository) = desk.setup_failed("broken", &command("one"));
    let folder = path(&project);
    let ran = || fs::read_to_string(folder.join("ran")).expect("reads");
    assert_eq!(ran(), "one\n");
    let shown = desk.app().one("setup_failed");
    let setup = &shown["detail"]["setup"];
    assert_eq!(setup["command"], command("one"));
    let does = "Runs exactly this command in the workspace.";
    assert_eq!(shown["answers"][0]["does"], does);

    // In another window somebody writes another command.
    let set = |command: Option<&str>, files: &[&str]| {
        json!({
            "id": repository, "setup_command": command.unwrap_or_default(), "copy_files": files,
        })
    };
    other.value("repository.set_setup", set(Some(&command("two")), &[]));
    assert_eq!(desk.app().click(&shown, "run_setup_again"), stale());
    // Back to the same words is another command: nobody has read it again.
    other.value("repository.set_setup", set(Some(&command("one")), &[]));
    assert_eq!(desk.app().click(&shown, "run_setup_again"), stale());
    let retry = json!({
        "id": project["workspace"]["id"], "setup": "run", "setup_command_id": null,
    });
    let code = desk.app().code("workspace.setup_retry", retry.clone());
    assert_eq!(code, "item_stale");
    assert_eq!(ran(), "one\n");
    // The files that are copied belong to it, and so does that there is none.
    let shown = desk.app().one("setup_failed");
    write(&desk.scene().real.join("broken/.env"), "word\n");
    other.value(
        "repository.set_setup",
        set(Some(&command("one")), &[".env"]),
    );
    assert_eq!(desk.app().click(&shown, "run_setup_again"), stale());
    let shown = desk.app().one("setup_failed");
    assert_eq!(shown["detail"]["setup"]["copy_files"], json!([".env"]));
    other.value("repository.set_setup", set(None, &[]));
    assert_eq!(desk.app().click(&shown, "run_setup_again"), stale());
    assert_eq!(ran(), "one\n");
    assert!(!folder.join(".env").exists());
    other.value(
        "repository.set_setup",
        set(Some(&command("three")), &[".env"]),
    );

    // What is shown now runs, and fails again: that is another item to answer.
    let shown = desk.app().one("setup_failed");
    desk.app()
        .click(&shown, "run_setup_again")
        .expect("answers");
    desk.scene().settled(&workspace::id(&project));
    assert_eq!(ran(), "one\nthree\n");
    assert!(folder.join(".env").exists());
    assert_eq!(desk.app().click(&shown, "run_setup_again"), stale());
    let next = desk.app().one("setup_failed");
    assert_eq!(next["id"], shown["id"]);
    assert_eq!(next["detail"]["setup"], shown["detail"]["setup"]);
    assert_ne!(next["version"], shown["version"]);

    // Both windows at once: it runs once.
    write(&folder.join("fixed"), "");
    let params = json!({
        "id": next["id"], "version": next["version"], "answer": "run_setup_again",
    });
    let first = desk.app().send("inbox.answer", params.clone());
    let second = other.send("inbox.answer", params);
    let answers = [desk.app().answer(first), other.answer(second)];
    let codes: Vec<_> = answers.iter().map(|it| &it["error"]["code"]).collect();
    assert!(codes.contains(&&json!("item_stale")), "{codes:?}");
    assert!(codes.contains(&&Value::Null), "{codes:?}");
    let done = desk.scene().settled(&workspace::id(&project));
    assert_eq!(state(&done), "ready");
    assert_eq!(ran(), "one\nthree\nthree\n");
    assert_eq!(desk.app().waits(), [""; 0]);
    assert_eq!(desk.app().click(&next, "run_setup_again"), stale());
    assert_eq!(desk.app().call("test.rebuild", json!({})), true);
}

/// The same when something changes after the engine has looked at the item and
/// before the setup begins. The database is kept busy, so that the change and the
/// click are both on their way at once and the change comes first.
#[test]
fn a_setup_is_looked_at_again_when_it_begins() {
    let mut desk = Desk::new();
    let mut other = another_window(&desk.yard.scene.engine);
    let mut busy = another_window(&desk.yard.scene.engine);
    let command = "echo again >>ran; exit 7";
    let (project, repository) = desk.setup_failed("broken", command);
    write(&desk.scene().real.join("broken/.env"), "word\n");
    let shown = desk.app().one("setup_failed");

    let a_moment = || thread::sleep(Duration::from_millis(100));
    let busy_now = busy.send("test.busy", json!(500));
    a_moment();
    let with_a_file = json!({
        "id": repository, "setup_command": command, "copy_files": [".env"],
    });
    let change = other.send("repository.set_setup", with_a_file);
    a_moment();
    let click = desk.app().click(&shown, "run_setup_again");
    assert!(busy.answer(busy_now)["error"].is_null());
    assert!(other.answer(change)["error"].is_null());
    desk.scene().settled(&workspace::id(&project));

    // On a slow machine the click can be first after all, and then it counts.
    let last = "SELECT max(seq) FROM events WHERE kind =";
    let mut seq = |kind: &str| -> u64 {
        let found = desk.app().query(&format!("{last} '{kind}'"));
        found[0][0].parse().expect("a number")
    };
    let is_first = seq("workspace.setup_started") < seq("repository.setup_changed");
    let ran = fs::read_to_string(path(&project).join("ran")).expect("reads");
    match click {
        Ok(_) => assert!(is_first, "the files were other ones by then"),
        Err(code) => assert_eq!((code.as_str(), ran.as_str()), ("item_stale", "again\n")),
    }
    assert!(!path(&project).join(".env").exists());
}

/// Where Goober could not run it as it is shown, it does not offer to, and says
/// why.
#[test]
fn a_setup_that_cannot_run_again() {
    let mut desk = Desk::new();
    let (project, repository) = desk.setup_failed("broken", FAILS);
    let shown = desk.app().one("setup_failed");
    // While the project is closed. Goober does not allow it otherwise.
    let of_project = json!({"id": project["id"]});
    desk.app().value("project.close", of_project.clone());
    let remove = json!({"id": repository});
    desk.app().call("repository.remove", remove);
    desk.app().value("project.reopen", of_project);
    let gone = desk.app().one("setup_failed");
    assert_eq!(gone["answers"], json!([]));
    let note = "Its repository was removed from Goober and the setup with it, so it can't be run \
                again.";
    assert_eq!(gone["note"], note);
    assert_eq!(gone["detail"]["setup"]["command"], Value::Null);
    assert_eq!(desk.app().click(&shown, "run_setup_again"), stale());
    let refused = Err("not_answered_here".to_owned());
    assert_eq!(desk.app().click(&gone, "run_setup_again"), refused);
    assert_eq!(state(&project), "setup_failed");

    // Without a command and without files it makes the workspace ready.
    let (_, repository) = desk.setup_failed("other", FAILS);
    desk.scene().set_setup(&repository, None, &[]);
    let inbox = desk.app().inbox();
    let items = inbox["items"].as_array().expect("a list").iter();
    let other = items.clone().find(|it| it["names"]["project"] == "other");
    let other = other.expect("is there");
    let does = "There is no setup any more, so this makes the workspace ready without one.";
    assert_eq!(other["answers"][0]["does"], does);
    desk.app().click(other, "run_setup_again").expect("answers");
    let left = desk.app().inbox();
    assert_eq!(left["items"], json!([gone]));
}
