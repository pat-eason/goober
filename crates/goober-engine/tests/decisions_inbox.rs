//! An open decision waits where it was asked: in the inbox, on its tab and in
//! every count, once.

mod chat;
mod common;
mod decisions;
mod delivery;
mod tasks;
mod workspace;

use std::time::{SystemTime, UNIX_EPOCH};

use chat::Talk;
use decisions::{
    Decide, another_project, another_session, ask, asking, asking_with, crash_and_restart, room,
    start, text,
};
use delivery::Follower;
use serde_json::{Value, json};
use workspace::{App, id};

const HOUR: i64 = 3_600_000;

fn now() -> i64 {
    let now = SystemTime::now().duration_since(UNIX_EPOCH).expect("after");
    i64::try_from(now.as_millis()).expect("fits")
}

/// Put an item off until then, or for good.
fn put_off(app: &mut Follower, item: &Value, until: Option<i64>) -> Result<Value, String> {
    let params = json!({"id": item["id"], "version": item["version"], "until": until});
    app.try_run("inbox.later", params)
}

fn choose(position: u32) -> Value {
    json!({"choose": position})
}

/// Whoever answers in the inbox can have an agent go on, as on the page.
#[test]
fn inbox_goes_on() {
    let engine = start();
    let mut app = Follower::enter(&engine);
    let room = room(&mut app, &["ana", "ben"]);
    let session = room.session.as_str();
    let ana = room.agents[0].as_str();
    let decision = ask(&mut app, session, None, &asking("Color?", &["Red", "Blue"]));
    let item = app.in_inbox().remove(0);
    let click = |app: &mut Follower, answer: Value, agent: &str| {
        let params = json!({
            "id": item["id"], "version": item["version"], "answer": answer, "go_on_with": agent,
        });
        app.try_run("inbox.answer", params)
    };
    let nobody = || Err("nobody_to_answer".to_owned());
    // Whoever is not there, and an answer that nobody can go on with.
    assert_eq!(click(&mut app, choose(2), session), nobody());
    for answer in ["go_on", "stop", "run_setup_again"] {
        assert_eq!(click(&mut app, json!(answer), ana), nobody(), "{answer}");
    }
    assert_eq!(app.decision(&id(&decision)), decision);
    assert_eq!(app.told(), [""; 0]);

    app.replies(&["Blue it is."]);
    click(&mut app, choose(2), ana).expect("decides");
    app.until("burst.finished");
    let lines = app.lines(session);
    assert_eq!(lines.last().expect("a line"), "agent: Blue it is.");
    assert_eq!(app.told().len(), 1);
}

/// AC17: the item has everything that is decided on, and a click in it is as good
/// as one on the page.
#[test]
fn inbox_decision_answer() {
    let engine = start();
    let mut app = Follower::enter(&engine);
    let room = room(&mut app, &["ana", "ben"]);
    let (project, session) = (room.project.as_str(), room.session.as_str());
    let reply = asking_with(
        "Which color?",
        &["Red | by @ben", "Bl\u{200b}ue"],
        2,
        "it is calm",
    );
    let decision = ask(&mut app, session, None, &reply);
    let item = app.in_inbox().remove(0);
    assert_eq!(item["detail"], json!({ "decision": decision }));
    assert_eq!(item["class"], 3);
    assert_eq!(item["title"], "A decision waits for you");
    assert_eq!(item["waits"], "It stays open until you choose.");
    let about = &item["about"];
    assert_eq!(about["decision_id"], decision["id"]);
    assert_eq!(
        (&about["session_id"], &about["thread_id"]),
        (&json!(session), &Value::Null)
    );
    assert_eq!(about["agent_id"], *room.agents[0]);
    assert_eq!(
        (&item["names"]["project"], &item["names"]["agent"]),
        (&json!("Pond"), &json!("ana"))
    );
    assert_eq!(
        item["open"],
        json!({"place": "decision", "label": "Open decision"})
    );
    assert_eq!(
        (&item["project_id"], &item["note"]),
        (&json!(project), &Value::Null)
    );
    let does = "Makes this your decision and tells the agents there.";
    let offers = [1, 2].map(
        |at| json!({"answer": choose(at), "label": format!("Choose answer {at}"), "does": does}),
    );
    assert_eq!(item["answers"], json!(offers));

    // Whatever is not what was shown.
    let stale = || Err("decision_stale".to_owned());
    for (field, value) in [
        ("version", json!("1.2")),
        ("version", json!("")),
        ("id", json!("decision_open:x")),
    ] {
        let mut wrong = item.clone();
        wrong[field] = value;
        assert_eq!(app.click(&wrong, &choose(1)), stale());
    }
    // An answer that is not offered.
    for answer in [choose(0), choose(3), json!("go_on"), json!("skip")] {
        assert!(app.click(&item, &answer).is_err(), "{answer}");
    }
    assert_eq!(app.decision(&id(&decision)), decision);

    let after = app.click(&item, &choose(2)).expect("decides");
    assert_eq!(after["items"], json!([]));
    let decided = app.decision(&id(&decision));
    assert_eq!(decided["decided"]["position"], 2);
    let told = app.told();
    assert_eq!(told.len(), 1);
    assert!(told[0].contains("Bl<U+200B>ue"), "{told:?}");
    assert_eq!(app.page(session)["burst"], Value::Null);
    assert_eq!(app.click(&item, &choose(1)), stale());
    assert_eq!(app.told().len(), 1);

    // Answered on the page while the inbox is open, and the other way round.
    let decision = ask(
        &mut app,
        session,
        None,
        &asking("How big?", &["Small", "Large"]),
    );
    let item = app.in_inbox().remove(0);
    app.choose(&decision, 1).expect("decides");
    assert_eq!(app.click(&item, &choose(1)), stale());
    // Deleted, let go, changed: the click was for something else.
    let decision = ask(&mut app, session, None, &asking("Deleted?", &["Yes", "No"]));
    let item = app.in_inbox().remove(0);
    app.value("message.purge", json!({"id": decision["message_id"]}));
    assert_eq!(app.click(&item, &choose(1)), stale());
    let decision = ask(&mut app, session, None, &asking("Changed?", &["Yes", "No"]));
    let item = app.in_inbox().remove(0);
    app.edit(&decision, "New?", &["No", "Yes"]).expect("edits");
    assert_eq!(app.click(&item, &choose(1)), stale());
    let item = app.in_inbox().remove(0);
    assert_eq!(item["detail"]["decision"]["question"]["text"], "New?");
    app.click(&item, &choose(1)).expect("decides");
    app.value("project.close", json!({"id": project}));
    assert_eq!(app.click(&item, &choose(1)), stale());
    assert_eq!(app.call("test.rebuild", json!({})), true);
}

/// What is too long to be read in a list is not decided there.
#[test]
fn a_long_one_is_decided_on_its_page() {
    let engine = start();
    let mut app = Follower::enter(&engine);
    let room = room(&mut app, &["ana"]);
    let session = room.session.as_str();
    let long = |letter: &str, count: usize| letter.repeat(count);
    let answers = ["a", "b", "c", "d"].map(|it| long(it, 200));
    let answers = answers.each_ref().map(String::as_str);
    let whole = asking_with(&long("q", 200), &answers, 1, &long("w", 300));
    let decision = ask(&mut app, session, None, &whole);
    let item = app.in_inbox().remove(0);
    let texts = item["detail"]["decision"].to_string();
    assert!(texts.contains(&long("w", 300)), "{texts}");
    assert_eq!(item["answers"].as_array().map(Vec::len), Some(4));
    // Exactly as much as there is room for, and all that there can be: with an
    // answer of the user's own that they have taken back.
    let own = app
        .answer_own(&decision, &long("e", 200))
        .expect("own words");
    app.reopen(&own).expect("opens again");
    let item = app.in_inbox().remove(0);
    let texts = item["detail"]["decision"].to_string();
    assert!(
        texts.contains(&long("w", 300)) && texts.contains(&long("e", 200)),
        "{texts}"
    );
    assert_eq!(item["answers"].as_array().map(Vec::len), Some(5));
    assert_eq!(item["note"], Value::Null);
    app.click(&item, &choose(5)).expect("decides");

    // A character that nobody sees is written out, and is longer that way.
    let hidden = "\u{202e}".repeat(200);
    let decision = ask(
        &mut app,
        session,
        None,
        &asking(&hidden_question(&hidden), &["Yes", "No"]),
    );
    let item = app.in_inbox().remove(0);
    assert_eq!(item["answers"], json!([]));
    assert_eq!(
        item["note"],
        "This is too long to decide here. Open it to see all of it."
    );
    assert_eq!(item["open"]["label"], "Open decision");
    for position in 1..=2 {
        assert_eq!(
            app.click(&item, &choose(position)),
            Err("not_answered_here".to_owned())
        );
    }
    app.choose(&decision, 1).expect("decides on the page");
}

/// Nobody chooses when they cannot read all that there is to choose from. That
/// goes for the inbox and for the page, and also when somebody still has it on
/// the screen.
#[test]
fn nothing_is_chosen_with_a_text_gone() {
    let engine = start();
    let mut app = Follower::enter(&engine);
    let room = room(&mut app, &["ana"]);
    let asking = asking_with("Which color?", &["Red", "Blue"], 1, "it is warm");
    for text in ["question", "why", "1", "2"] {
        // A project for each, because only so many wait in one.
        let (_dir, _, session) = another_project(&mut app, &room.agents);
        let shown = ask(&mut app, &session, None, &asking);
        let own = |app: &mut Follower| {
            let mut items = app.in_inbox().into_iter();
            items.find(|it| it["about"]["decision_id"] == shown["id"])
        };
        let before = own(&mut app).expect("it waits");
        app.call("test.lose", json!({"decision": shown["id"], "text": text}));
        let refused = match own(&mut app) {
            // Without its question it asks nothing.
            None => {
                assert_eq!(text, "question");
                "decision_stale"
            }
            Some(item) => {
                assert_eq!(item["answers"], json!([]), "{text}");
                assert_eq!(
                    item["note"],
                    "Some of its text was deleted, so nothing can be chosen."
                );
                "not_answered_here"
            }
        };
        for position in 1..=2 {
            assert_eq!(
                app.click(&before, &choose(position)),
                Err(refused.to_owned()),
                "{text}"
            );
            assert_eq!(
                app.choose(&shown, position),
                Err("decision_stale".to_owned())
            );
        }
        let now = app.decision(&id(&shown));
        assert_eq!(now["state"], "open", "{text}");
        assert_eq!(app.told(), [""; 0]);
        let open = app.for_handoff(&session)["open"].clone();
        // A build is told of the question, which says nothing of the rest.
        let there = usize::from(text != "question");
        assert_eq!(open.as_array().map(Vec::len), Some(there), "{text}");
    }
}

/// As long as a question can be, with something in it that can be read.
fn hidden_question(hidden: &str) -> String {
    let mut question: String = hidden.chars().skip(2).collect();
    question.push('?');
    format!("A{question}")
}

/// AC21: it is a mark on the tab where it was asked, is counted once, and is none
/// on any plan.
#[test]
fn decision_waiting_where_asked() {
    let engine = start();
    let mut app = Follower::enter(&engine);
    let room = room(&mut app, &["ana", "ben"]);
    let (project, one) = (room.project.as_str(), room.session.as_str());
    let two = another_session(&mut app, project, &room.agents);
    let tab = |kind: &str, id: &str| format!("{kind} {id}: decision_open");
    let is = |app: &mut Follower, tabs: &[String]| {
        let (waiting, there) = app.marks(project);
        let expected = tabs.iter().cloned().collect();
        assert_eq!(there, expected);
        (waiting, app.in_inbox().len())
    };
    let first = ask(&mut app, one, None, &asking("First?", &["Yes", "No"]));
    assert_eq!(is(&mut app, &[tab("session", one)]), (1, 1));
    let hello = id(&app.page(one)["messages"][0]);
    let thread = app.fork(one, None, &hello);
    let second = asking("Second?", &["Yes", "No"]);
    app.talk(one, Some(&thread), "@ben go on.", &[&second]);
    let both = [tab("session", one), tab("thread", &thread)];
    assert_eq!(is(&mut app, &both), (2, 2));
    // Two in one conversation are one tab that waits.
    let third = ask(&mut app, one, None, &asking("Third?", &["Yes", "No"]));
    assert_eq!(is(&mut app, &both).1, 3);

    // The plan that it is in has nothing to do with that.
    app.put_into(&first, Some(&two)).expect("moves");
    assert_eq!(is(&mut app, &both).1, 3);

    // Put off it does not wait, and nothing says that it does.
    let items = app.in_inbox();
    let of = |decision: &Value| {
        let wanted = items
            .iter()
            .find(|it| it["about"]["decision_id"] == decision["id"]);
        wanted.expect("an item").clone()
    };
    let until = now() + HOUR;
    put_off(&mut app, &of(&first), Some(until)).expect("waits");
    assert_eq!(is(&mut app, &both).1, 2);
    put_off(&mut app, &of(&third), Some(until)).expect("waits");
    assert_eq!(is(&mut app, &[tab("thread", &thread)]), (1, 1));
    let count = app.value("inbox.count", json!({}));
    assert_eq!(count, json!({"open": 1, "stopped": 0, "later": 2}));
    assert_eq!(app.decision(&id(&first))["later"]["until"], until);
    // Not for good. It can still be decided all the while.
    assert_eq!(
        put_off(&mut app, &of(&first), None),
        Err("later_needs_a_time".to_owned())
    );
    app.choose(&first, 1).expect("decides");
    // When the time has come it waits again.
    app.call("test.inbox_time", json!({"time": until + 1}));
    assert_eq!(app.in_inbox().len(), 2);
    app.call("test.inbox_time", json!({"time": null}));

    // The thread comes back, so it is asked in the main line.
    app.merge(&thread, json!({"mode": "recap", "text": "Done."}))
        .expect("merges");
    assert_eq!(is(&mut app, &[tab("session", one)]), (1, 1));
    // A closed session bothers nobody. On the page its question can be answered.
    app.value("session.close", json!({"id": one}));
    assert_eq!(is(&mut app, &[]), (0, 0));
    assert_eq!(app.open(project).len(), 2);
    app.value("session.reopen", json!({"id": one}));
    assert_eq!(is(&mut app, &[tab("session", one)]), (1, 1));

    // Another project has its own. So it is after a crash.
    let (_dir, other, there) = another_project(&mut app, &room.agents);
    ask(&mut app, &there, None, &asking("There?", &["Yes", "No"]));
    let both = |app: &mut Follower| {
        assert_eq!(app.marks(&other).1, [tab("session", &there)].into());
        assert_eq!(app.marks(project).1, [tab("session", one)].into());
        assert_eq!(app.in_inbox().len(), 2);
    };
    both(&mut app);
    drop(app);
    let engine = crash_and_restart(engine);
    both(&mut Follower::enter(&engine));
}

/// One that was asked in no conversation waits too. There is no tab for it.
#[test]
fn asked_from_nowhere() {
    let engine = start();
    let mut app = Follower::enter(&engine);
    let room = room(&mut app, &["ana"]);
    let project = room.project.as_str();
    let raise = json!({
        "by": {"pairing": null}, "project": project, "session": null, "question": "Which?",
        "answers": ["This", "That"], "opinion": null,
    });
    app.call("test.raise", raise);
    assert_eq!(app.marks(project), (1, [].into()));
    let item = app.in_inbox().remove(0);
    let about = &item["about"];
    assert_eq!(
        (&about["session_id"], &about["agent_id"]),
        (&Value::Null, &Value::Null)
    );
    let does = "Makes this your decision. No session asked for it, so no agent is told.";
    assert_eq!(item["answers"][0]["does"], does);
    assert_eq!(
        text(&item["detail"]["decision"]["asked_by"]["kind"]),
        "assistant"
    );
    app.click(&item, &choose(2)).expect("decides");
    assert_eq!(app.told(), [""; 0]);
    assert_eq!(app.marks(project).0, 0);
}
