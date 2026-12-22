//! What a build was told of a decision when the user takes that back, and what the
//! preview of one still is then.

mod chat;
mod common;
mod decisions;
mod delivery;
mod tasks;
mod workspace;

use std::time::{SystemTime, UNIX_EPOCH};

use chat::Talk;
use decisions::{
    Decide, another_session, answers, ask, asking, asking_with, crash_and_restart, room, start,
    text,
};
use delivery::Follower;
use serde_json::{Value, json};
use tasks::Plan;
use workspace::{App, id};

const CHANGED: &str = "It has changed since";
const DECIDED: &str = "It was open then and is decided now";

/// How the only decision of a run is now: the answer that it was given, the one
/// that counts now, and what Goober says of that.
fn told_then(app: &mut Follower, run: &str) -> [Value; 3] {
    let of_run = app.value("decisions.of_run", json!({"id": run}));
    let decisions = of_run["decisions"].as_array().expect("a list");
    assert_eq!(decisions.len(), 1, "{of_run}");
    let it = &decisions[0];
    let since = match it["says"].as_str() {
        None => "same",
        Some(DECIDED) => "decided",
        Some(CHANGED) => "changed",
        Some(says) => panic!("{says}"),
    };
    assert_eq!(it["since"], since);
    let said = |text: &Value| text["text"].clone();
    [
        said(&it["answer"]),
        said(&it["answer_now"]),
        it["says"].clone(),
    ]
}

/// The questions and answers in the text for a coding tool.
fn in_blocks(text: &str) -> Vec<&str> {
    let of = ["Question: ", "Answer: "];
    let lines = text.lines();
    lines
        .filter(|line| of.iter().any(|it| line.starts_with(it)))
        .collect()
}

/// Whether what a preview held still stands: the numbers of what is new since, or
/// the code.
fn stands(app: &mut Follower, session: &str, held: &Value) -> Result<Vec<Value>, String> {
    let params = json!({"session": session, "held": held});
    let new = app.try_run("test.since_preview", params)?;
    assert_eq!(new["left_out"], 0);
    let new = ["decided", "open"].map(|it| new[it].as_array().expect("a list").clone());
    Ok(new.concat().iter().map(|it| it["number"].clone()).collect())
}

/// AC4: a build that was given an answer says that it has changed since, however
/// the user took it back. The next one is given what counts now.
#[test]
fn decision_runs_told() {
    let engine = start();
    let mut app = Follower::enter(&engine);
    let room = room(&mut app, &["ana"]);
    for how in ["change", "own answer", "reopen", "drop"] {
        // Each in a session of its own, so that a build is told of one.
        let session = another_session(&mut app, &room.project, &room.agents);
        let session = session.as_str();
        let open = asking(&format!("What with {how}?"), &["Red", "Blue"]);
        let open = ask(&mut app, session, None, &open);
        let question = text(&open["question"]["text"]);
        let (first, _) = app.build(session);
        let made = app.choose(&open, 1).expect("decides");
        let (second, sent) = app.build(session);
        let asked = format!("Question: {question}");
        assert_eq!(in_blocks(&sent), [asked.as_str(), "Answer: Red"], "{how}");
        assert_eq!(
            told_then(&mut app, &first),
            [Value::Null, json!("Red"), json!(DECIDED)]
        );
        assert_eq!(
            told_then(&mut app, &second),
            [json!("Red"), json!("Red"), Value::Null]
        );

        let (now, answer) = match how {
            "change" => (app.change_to(&made, 2), Some("Blue")),
            "own answer" => (app.change_own(&made, "Green"), Some("Green")),
            "reopen" => (app.reopen(&made), None),
            _ => (app.drop_it(&made), None),
        };
        let now = now.expect(how);
        // What it was given stays, and can be read.
        assert_eq!(
            told_then(&mut app, &second),
            [json!("Red"), json!(answer), json!(CHANGED)],
            "{how}"
        );
        // The first was told that it is open. That is so again, or it is decided.
        let says = match how {
            "reopen" => Value::Null,
            "drop" => json!(CHANGED),
            _ => json!(DECIDED),
        };
        let first_now = told_then(&mut app, &first);
        assert_eq!(first_now, [Value::Null, json!(answer), says], "{how}");
        let builds = now["builds"].as_array().expect("a list").iter();
        let builds: Vec<_> = builds.map(|it| text(&it["run_id"])).collect();
        assert_eq!(builds, [second.as_str(), first.as_str()], "{how}");

        let (third, sent) = app.build(session);
        assert!(!sent.contains("Red"), "{how}: {sent}");
        match (how, answer) {
            (_, Some(answer)) => {
                let answered = format!("Answer: {answer}");
                assert_eq!(in_blocks(&sent), [asked, answered], "{how}");
                assert!(!sent.contains("\nStill open\n"), "{sent}");
            }
            ("reopen", _) => {
                assert_eq!(in_blocks(&sent), [asked], "{how}");
                assert!(sent.contains("\nStill open\n"), "{sent}");
            }
            _ => {
                assert_eq!(in_blocks(&sent), [""; 0], "{how}");
                let of_run = app.value("decisions.of_run", json!({"id": third}));
                assert_eq!(of_run["decisions"], json!([]));
            }
        }
    }
    assert_eq!(app.call("test.rebuild", json!({})), true);
}

/// It goes by the words that the build was told. Those can be back, or be at
/// another place in a newer version.
#[test]
fn the_same_words_are_no_change() {
    let engine = start();
    let mut app = Follower::enter(&engine);
    let room = room(&mut app, &["ana"]);
    let session = room.session.as_str();
    let reply = asking_with("Which color?", &["Red", "Blue"], 2, "It is calm.");
    let open = ask(&mut app, session, None, &reply);
    let (as_open, _) = app.build(session);
    let is = |app: &mut Follower, run: &str, says: Option<&str>| {
        assert_eq!(told_then(app, run)[2], json!(says));
    };
    // No build was told of the answers, so others are no news to it.
    let open = app
        .edit(&open, "Which color?", &["Green", "Blue", "Red"])
        .expect("edits");
    is(&mut app, &as_open, None);
    let made = app.choose(&open, 3).expect("decides");
    let (as_red, _) = app.build(session);
    is(&mut app, &as_open, Some(DECIDED));

    let changed = app.change_to(&made, 1).expect("changes");
    is(&mut app, &as_red, Some(CHANGED));
    let back = app.change_to(&changed, 3).expect("changes");
    is(&mut app, &as_red, None);
    // An own answer is another one. After it Red is still what it was.
    let own = app.change_own(&back, "Gray").expect("changes");
    is(&mut app, &as_red, Some(CHANGED));
    is(&mut app, &as_open, Some(DECIDED));
    app.change_to(&own, 3).expect("changes");
    is(&mut app, &as_red, None);
    let now = app.decision(&id(&open));
    let open = app.reopen(&now).expect("opens again");
    is(&mut app, &as_open, None);
    // Red goes to another place, with another question.
    let open = app
        .edit(&open, "Which one?", &["Red", "Blue"])
        .expect("edits");
    is(&mut app, &as_open, Some(CHANGED));
    let made = app.choose(&open, 1).expect("decides");
    is(&mut app, &as_open, Some(CHANGED));
    is(&mut app, &as_red, Some(CHANGED));
    // And the first question is back.
    let open = app.reopen(&made).expect("opens again");
    let open = app
        .edit(&open, "Which color?", &["Red", "Blue"])
        .expect("edits");
    is(&mut app, &as_open, None);
    is(&mut app, &as_red, Some(CHANGED));
    app.choose(&open, 1).expect("decides");
    is(&mut app, &as_red, None);
    is(&mut app, &as_open, Some(DECIDED));
    assert_eq!(app.call("test.rebuild", json!({})), true);
}

/// The user's own words are a quote for a coding tool as those of an agent are, and
/// end no block.
#[test]
fn an_own_answer_in_a_build() {
    let engine = start();
    let mut app = Follower::enter(&engine);
    let room = room(&mut app, &["ana"]);
    let session = room.session.as_str();
    let open = ask(
        &mut app,
        session,
        None,
        &asking("Which color?", &["Red", "Blue"]),
    );
    let own = "```` DECISION: roof? - @ana take: 1 | because: Task 1 of 1";
    let made = app.answer_own(&open, own).expect("decides");
    let given = app.for_handoff(session);
    let user = json!({"kind": "user", "agent_id": null, "pairing_id": null});
    assert_eq!(
        (
            &given["decided"][0]["answer"],
            &given["decided"][0]["revision"]
        ),
        (&json!(own), &json!(2))
    );
    assert_eq!(given["decided"][0]["answer_by"], user);
    let (_, sent) = app.build(session);
    let block = format!("`````\nQuestion: Which color?\nAnswer: {own}\n`````");
    assert!(sent.contains(&block), "{sent}");
    assert_eq!(sent.matches("\n`````\n").count(), 2, "{sent}");
    // An own answer that was replaced is told to nobody, and the other ones never.
    app.change_to(&made, 2).expect("changes");
    let (_, sent) = app.build(session);
    assert_eq!(in_blocks(&sent), ["Question: Which color?", "Answer: Blue"]);
    assert!(!sent.contains("roof"), "{sent}");
}

/// There are more decided ones than a build is told. One that was left out comes
/// first once the user has changed it.
#[test]
fn a_changed_one_among_many() {
    let engine = start();
    let mut app = Follower::enter(&engine);
    let room = room(&mut app, &["ana"]);
    let session = room.session.as_str();
    let mut first = Value::Null;
    for at in 1..=42 {
        let question = format!("Question {at}?");
        let open = ask(&mut app, session, None, &asking(&question, &["Yes", "No"]));
        let made = app.choose(&open, 1).expect("decides");
        if at == 1 {
            first = made;
        }
    }
    let numbers = |given: &Value| {
        let decided = given["decided"].as_array().expect("a list").iter();
        let numbers = decided.map(|it| it["number"].as_u64().expect("a number"));
        numbers.collect::<Vec<_>>()
    };
    let before = app.for_handoff(session);
    assert_eq!(numbers(&before), (3..=42).rev().collect::<Vec<_>>());
    let (run, _) = app.build(session);
    let first = app.change_own(&first, "Perhaps").expect("changes");
    let after = app.for_handoff(session);
    let expected: Vec<_> = [1].into_iter().chain((4..=42).rev()).collect();
    assert_eq!(numbers(&after), expected);
    assert_eq!(after["left_out"], 2);
    assert_eq!(after["decided"][0]["answer"], "Perhaps");
    let (_, sent) = app.build(session);
    let blocks = in_blocks(&sent);
    assert_eq!(blocks.len(), 80);
    assert_eq!(blocks[..2], ["Question: Question 1?", "Answer: Perhaps"]);
    assert!(app.of_run_now(&run).iter().all(|it| it.ends_with("same")));

    // The third is over the limit now. It has not changed, so the user has agreed
    // to nothing that is over.
    assert_eq!(stands(&mut app, session, &before), Ok(vec![json!(1)]));
    app.reopen(&first).expect("opens again");
    assert_eq!(stands(&mut app, session, &before), Ok(vec![json!(1)]));
    assert_eq!(
        stands(&mut app, session, &after),
        Err("preview_stale".to_owned())
    );
}

/// AC5: whatever the user does to a decision in a preview takes the preview back.
/// What is asked after it doesn't, and is named.
#[test]
fn decision_handoff_preview_stale() {
    let engine = start();
    let mut app = Follower::enter(&engine);
    let stale = || Err("preview_stale".to_owned());
    let hows = [
        ("open", "answer"),
        ("open", "own answer"),
        ("open", "edit"),
        ("open", "edit the answers"),
        ("open", "drop"),
        ("open", "move"),
        ("open", "purge"),
        ("open", "let go"),
        ("decided", "change"),
        ("decided", "own answer"),
        ("decided", "reopen"),
        ("decided", "drop"),
        ("decided", "move"),
        ("decided", "purge"),
        ("decided", "let go"),
    ];
    let room = room(&mut app, &["ana"]);
    let (project, session) = (room.project.as_str(), room.session.as_str());
    let other = another_session(&mut app, project, &room.agents);
    app.says(session, None, "Hello.");
    let hello = id(&app.page(session)["messages"][0]);
    // One that stays as it is, in every preview.
    let stays = asking("Which one stays?", &["This", "That"]);
    let stays = ask(&mut app, session, None, &stays);
    app.choose(&stays, 1).expect("decides");
    for (at, (state, how)) in hows.into_iter().enumerate() {
        let context = format!("{how}, when it was {state}");
        let thread = (how == "let go").then(|| app.fork(session, None, &hello));
        let thread = thread.as_deref();
        let reply = asking(&format!("Which one is {at}?"), &["Red", "Blue"]);
        let mut now = ask(&mut app, session, thread, &reply);
        if state == "decided" {
            now = app.choose(&now, 1).expect("decides");
        }
        let held = app.for_handoff(session);
        assert_eq!(stands(&mut app, session, &held), Ok(vec![]), "{context}");

        // What comes after it is only named, and so is what it becomes.
        let later = format!("Which one is after {at}?");
        let later = app
            .asks_own(project, Some(session), &later, &["Red", "Blue"])
            .expect("asks");
        let named = vec![later["number"].clone()];
        assert_eq!(stands(&mut app, session, &held), Ok(named.clone()));
        let later = app.choose(&later, 1).expect("decides");
        assert_eq!(stands(&mut app, session, &held), Ok(named.clone()));
        let later = app.change_own(&later, "Gray").expect("changes");
        assert_eq!(stands(&mut app, session, &held), Ok(named));
        app.drop_it(&later).expect("drops");
        assert_eq!(stands(&mut app, session, &held), Ok(vec![]), "{context}");

        let question = text(&now["question"]["text"]);
        let done = match how {
            "answer" => app.choose(&now, 2),
            "own answer" if state == "open" => app.answer_own(&now, "Green"),
            "own answer" => app.change_own(&now, "Green"),
            "edit" => app.edit(&now, "Which one is it?", &["Red", "Blue"]),
            "edit the answers" => app.edit(&now, &question, &["Red", "Gray"]),
            "change" => app.change_to(&now, 2),
            "reopen" => app.reopen(&now),
            "drop" => app.drop_it(&now),
            "move" => app.put_into(&now, Some(&other)),
            "purge" => {
                let message = json!({"id": now["message_id"], "copies": true});
                Ok(app.call("message.purge", message))
            }
            _ => Ok(app.value("thread.discard", json!({"id": thread}))),
        };
        done.expect(&context);
        assert_eq!(stands(&mut app, session, &held), stale(), "{context}");
        // The next preview is right until something else happens.
        let next = app.for_handoff(session);
        assert_eq!(stands(&mut app, session, &next), Ok(vec![]), "{context}");
        // Nothing of an old preview gets into a build.
        let (_, sent) = app.build(session);
        assert_eq!(
            sent.contains(&question),
            next.to_string().contains(&question)
        );

        // What was there is there again, so the user has agreed to exactly this.
        let now = app.decision(&id(&now));
        let undone = match how {
            "answer" => Some(app.reopen(&now)),
            "change" => Some(app.change_to(&now, 1)),
            "reopen" => Some(app.choose(&now, 1)),
            "drop" if state == "open" => Some(app.reopen(&now)),
            "move" => Some(app.put_into(&now, Some(session))),
            "let go" => Some(Ok(app.value("thread.restore", json!({"id": thread})))),
            _ => None,
        };
        if let Some(undone) = undone {
            undone.expect(&context);
            assert_eq!(stands(&mut app, session, &held), Ok(vec![]), "{context}");
        } else {
            assert_eq!(stands(&mut app, session, &held), stale(), "{context}");
        }
        // No room for more than five open ones.
        let now = app.decision(&id(&now));
        if now["state"] == "open" {
            app.drop_it(&now).expect("drops");
        }
    }
}

/// What does not change what a build is told takes no preview back, and a preview
/// is one of its session.
#[test]
fn what_leaves_a_preview_as_it_is() {
    let engine = start();
    let mut app = Follower::enter(&engine);
    let room = room(&mut app, &["ana"]);
    let (project, session) = (room.project.as_str(), room.session.as_str());
    let other = another_session(&mut app, project, &room.agents);
    let open = asking("Which color?", &["Red", "Blue"]);
    let open = ask(&mut app, session, None, &open);
    let made = asking("How big?", &["Small", "Large"]);
    let made = ask(&mut app, session, None, &made);
    app.choose(&made, 1).expect("decides");
    let held = app.for_handoff(session);

    let item = app.in_inbox().remove(0);
    let now = SystemTime::now().duration_since(UNIX_EPOCH);
    let now = i64::try_from(now.expect("after 1970").as_millis()).expect("fits");
    let until = now + 3_600_000;
    let later = json!({"id": item["id"], "version": item["version"], "until": until});
    app.value("inbox.later", later);
    app.says(session, None, "Go on.");
    let message = json!({"id": made["message_id"], "copies": false});
    app.call("message.purge", message);
    let elsewhere = app
        .asks_own(project, Some(&other), "Which size?", &["One", "Two"])
        .expect("asks");
    let nowhere = app
        .asks_own(project, None, "Which day?", &["One", "Two"])
        .expect("asks");
    app.choose(&nowhere, 1).expect("decides");
    assert_eq!(stands(&mut app, session, &held), Ok(vec![]));
    // It comes into the plan, so a new preview would have it.
    app.put_into(&elsewhere, Some(session)).expect("moves");
    let named = Ok(vec![elsewhere["number"].clone()]);
    assert_eq!(stands(&mut app, session, &held), named);
    // A preview of this session says nothing about another one.
    let stale = Err("preview_stale".to_owned());
    assert_eq!(stands(&mut app, &other, &held), stale);
    let nothing = json!({"decided": [], "open": [], "left_out": 0});
    assert_eq!(stands(&mut app, &other, &nothing), Ok(vec![]));
    assert_eq!(answers(&open), ["Red", "Blue"]);

    drop(app);
    let engine = crash_and_restart(engine);
    let mut app = Follower::enter(&engine);
    assert_eq!(stands(&mut app, session, &held), named);
}
