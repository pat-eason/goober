//! What decisions say is content. Events, the log and errors have ids and numbers,
//! and what people call a decision is never a number sign.

mod chat;
mod common;
mod decisions;
mod delivery;
mod tasks;
mod workspace;

use std::collections::BTreeSet;
use std::fs;
use std::path::{Path, PathBuf};

use chat::Talk;
use common::{is_of_the_decisions, temp_dir};
use decisions::{Decide, another_session, ask, asking, asking_with, room, start, start_with_log};
use delivery::Follower;
use serde_json::{Value, json};
use tasks::Plan;
use workspace::{App, Canary, id};

/// AC2: every method of decisions, where it works and where it is refused, with
/// words that must not be in an event, in the log or in a refusal.
#[test]
fn decisions_events_ids_only() {
    let engine = start_with_log(temp_dir(), "trace");
    let mut app = Follower::enter(&engine);
    let room = room(&mut app, &["ana"]);
    let (project, session) = (room.project.as_str(), room.session.as_str());
    let other = another_session(&mut app, project, &room.agents);
    let canary = Canary::new();
    let word = canary.0.as_str();
    let (mut called, mut failures) = (BTreeSet::new(), Vec::new());
    let mut ask_for = |app: &mut Follower, method: &str, params: Value| {
        called.insert(method.to_owned());
        let answer = app.ask(method, params);
        failures.extend(answer.get("error").map(Value::to_string));
        answer["result"].clone()
    };
    let mut answer = json!({"decision_id": word, "revision": 1, "position": 1});
    let mut to = json!({
        "decision_id": word, "revision": 1, "from_session": word, "to_session": word,
    });
    for (method, params) in [
        (
            "decisions.list",
            json!({"project_id": word, "scope": "all"}),
        ),
        (
            "decisions.list",
            json!({"project_id": project, "scope": {"session": word}}),
        ),
        (
            "decisions.list",
            json!({"project_id": project, "scope": word}),
        ),
        (
            "decisions.past",
            json!({"project_id": word, "scope": "all", "state": "decided"}),
        ),
        (
            "decisions.past",
            json!({"project_id": project, "scope": "all", "state": word}),
        ),
        ("decisions.get", json!({"id": word})),
        (
            "decisions.reply_price",
            json!({"decision_id": word, "agent_id": word}),
        ),
        ("decisions.blocks", json!({"session_id": word})),
        ("decisions.for_handoff", json!({"id": word})),
        ("decisions.of_run", json!({"id": word})),
        ("decisions.answer", answer.clone()),
        ("decisions.move", to.clone()),
        ("decisions.restore", json!({"id": word})),
        (
            "decisions.drop",
            json!({"decision_id": word, "revision": 1, "state": "open", "position": null}),
        ),
        (
            "decisions.reopen",
            json!({"decision_id": word, "revision": 1, "state": word, "position": 1}),
        ),
        (
            "decisions.change",
            json!({"decision_id": word, "revision": 1, "from": 1, "own_text": word}),
        ),
        (
            "decisions.edit",
            json!({"decision_id": word, "revision": 1, "question": word, "answers": [word]}),
        ),
        (
            "decisions.add",
            json!({"project_id": word, "question": word, "answers": [word, "No"]}),
        ),
        ("fake.decisions", json!({"fault": word})),
        (
            "project.set_decisions_suggest",
            json!({"id": word, "decisions_suggest": true}),
        ),
        ("project.decisions_suggest_price", json!({"id": word})),
    ] {
        ask_for(&mut app, method, params);
    }

    // And where it works.
    let reply = asking_with(
        &format!("{word} q"),
        &[&format!("{word} a"), &format!("{word} b")],
        1,
        &format!("{word} w"),
    );
    let decision = ask(&mut app, session, None, &reply);
    answer["decision_id"] = decision["id"].clone();
    // Not yet: these are all refused, and say nothing of it.
    for (field, value) in [
        ("revision", json!(2)),
        ("position", json!(9)),
        ("go_on_with", json!(word)),
        ("own_text", json!(word)),
    ] {
        let mut wrong = answer.clone();
        wrong[field] = value;
        ask_for(&mut app, "decisions.answer", wrong);
    }
    ask_for(&mut app, "decisions.restore", json!({"id": decision["id"]}));
    to["decision_id"] = decision["id"].clone();
    ask_for(&mut app, "decisions.move", to.clone());
    to["from_session"] = json!(session);
    ask_for(&mut app, "decisions.move", to.clone());
    to["to_session"] = json!(other);
    let moved = ask_for(&mut app, "decisions.move", to);
    assert_eq!(moved["value"]["plan_session_id"], *other);
    let decided = ask_for(&mut app, "decisions.answer", answer.clone());
    assert_eq!(decided["value"]["state"], "decided");
    ask_for(&mut app, "decisions.answer", answer);
    // And what they take back, again refused first.
    let shown = json!({
        "decision_id": decision["id"], "revision": 1, "state": "decided", "position": 1,
    });
    let mut change = json!({"decision_id": decision["id"], "revision": 1, "from": 1});
    for own_text in [
        format!("{word}\u{202e}"),
        format!("{word} b"),
        word.repeat(20),
    ] {
        change["own_text"] = json!(own_text);
        ask_for(&mut app, "decisions.change", change.clone());
    }
    change["own_text"] = json!(format!("{word} c"));
    let changed = ask_for(&mut app, "decisions.change", change);
    assert_eq!(changed["value"]["decided"]["position"], 3);
    ask_for(&mut app, "decisions.reopen", shown.clone());
    ask_for(&mut app, "decisions.drop", shown);
    let now = decisions::as_shown(&changed["value"]);
    let open = ask_for(&mut app, "decisions.reopen", now);
    assert_eq!(open["value"]["state"], "open");
    app.choose(&open["value"], 1).expect("decides again");
    // What the user writes themselves, in every way that it is refused and works.
    let own = |question: &str, answers: Value| {
        let question = format!("{word}{question}");
        json!({"project_id": project, "question": question, "answers": answers})
    };
    let two = json!([word, "No"]);
    let added = ask_for(&mut app, "decisions.add", own(" o", two.clone()));
    let written = |question: &str, answers: Value| {
        let mut written = own(question, answers);
        written["project_id"].take();
        let fields = written.as_object_mut().expect("fields");
        fields.remove("project_id");
        fields.insert("decision_id".to_owned(), added["value"]["id"].clone());
        fields.insert("revision".to_owned(), json!(1));
        written
    };
    for (question, answers) in [
        ("\u{202e}", two.clone()),
        (" q", two.clone()),
        (" ?", json!([word, word])),
        (" ?", json!([word])),
        (&*word.repeat(20), two.clone()),
    ] {
        ask_for(&mut app, "decisions.add", own(question, answers.clone()));
        ask_for(&mut app, "decisions.edit", written(question, answers));
    }
    let edited = ask_for(&mut app, "decisions.edit", written(" e", two));
    assert_eq!(edited["value"]["revision"], 2);
    app.drop_it(&edited["value"]).expect("drops");
    let (run, _) = app.build(&other);
    let of_run = ask_for(&mut app, "decisions.of_run", json!({"id": run}));
    assert!(canary.is_in(of_run.to_string().as_bytes()));
    app.says(session, None, &reply);
    let blocks = ask_for(&mut app, "decisions.blocks", json!({"session_id": session}));
    assert_eq!(blocks["items"][1]["outcome"], "repeated");
    let hello = id(&app.page(session)["messages"][0]);
    let thread = app.fork(session, None, &hello);
    let aside = asking(&format!("{word} t"), &[&format!("{word} u"), "No"]);
    ask(&mut app, session, Some(&thread), &aside);
    app.value("thread.discard", json!({"id": thread}));
    app.value("thread.restore", json!({"id": thread}));
    app.merge(&thread, json!({"mode": "full"})).expect("merges");
    let item = app.in_inbox().remove(0);
    let refused = app.ask(
        "inbox.answer",
        json!({"id": item["id"], "version": "1.1", "answer": {"choose": 1}}),
    );
    failures.push(refused["error"].to_string());
    app.click(&item, &json!({"choose": 1})).expect("decides");
    for by in [json!({"pairing": null}), json!({"pairing": session})] {
        let raise = json!({
            "by": by, "project": project, "session": word, "question": word,
            "answers": [word], "opinion": [7, word],
        });
        failures.push(app.ask("test.raise", raise)["error"].to_string());
    }
    let change = json!({"id": project, "decisions_suggest": false});
    app.value("project.set_decisions_suggest", change);
    let message = json!({"id": decision["message_id"], "copies": true});
    // Before that it was there, so that this looks at something.
    let bodies = format!("SELECT count(*) FROM content WHERE body LIKE '%{word}%'");
    assert!(app.number(&bodies) > 5);

    let look = |app: &mut Follower| {
        for event in app.query("SELECT kind || entity_id || payload FROM events") {
            assert!(!canary.is_in(event[0].as_bytes()), "{event:?}");
        }
        let log = engine.log();
        assert!(log.len() > 1_000 && !canary.is_in(log.as_bytes()), "{log}");
    };
    look(&mut app);
    app.value("message.purge", message);
    look(&mut app);

    let described = goober_engine::describe_protocol();
    let methods = described["methods"].as_array().expect("methods").iter();
    let names = methods.map(|method| method["name"].as_str().expect("a name").to_owned());
    let all: BTreeSet<_> = names.filter(|name| is_of_the_decisions(name)).collect();
    assert_eq!(called, all);
    assert!(failures.len() > 20, "{}", failures.len());
    for failure in &failures {
        assert!(!canary.is_in(failure.as_bytes()), "{failure}");
        assert!(!failure.contains("\"internal\""), "{failure}");
    }
}

/// Whether somebody could read a number in it as that of a decision with a
/// number sign.
fn has_a_sign(text: &str) -> bool {
    let after = text.split('#').skip(1);
    after
        .into_iter()
        .any(|it| it.starts_with(|it: char| it.is_ascii_digit() || it == '{'))
}

/// AC14: people say "Decision 3". `#3` is a task.
#[test]
fn decision_numbers_in_words() {
    let engine = start();
    let mut app = Follower::enter(&engine);
    let room = room(&mut app, &["ana"]);
    let (project, session) = (room.project.as_str(), room.session.as_str());
    let mut said = Vec::new();
    for at in 1..=3 {
        let question = format!("Question {at}?");
        let decision = ask(&mut app, session, None, &asking(&question, &["Yes", "No"]));
        assert_eq!(decision["number"], json!(at), "a plain number");
        said.push(app.inbox().to_string());
        said.push(app.value("inbox.list", json!({})).to_string());
        if at < 3 {
            let decided = app.choose(&decision, 1).expect("decides");
            let changed = app.change_to(&decided, 2).expect("changes");
            let open = app.reopen(&changed).expect("opens again");
            app.drop_it(&open).expect("drops");
            let open = app.decision(&id(&open));
            let open = app.reopen(&open).expect("opens again");
            app.choose(&open, 1).expect("decides");
        }
    }
    app.says(session, None, &asking("Question 1?", &["Other", "Another"]));
    let (run, envelope) = app.build(session);
    said.extend(app.below(session));
    said.extend(app.told());
    said.extend(app.of_run_now(&run));
    said.push(app.decisions(project).to_string());
    said.push(envelope);
    for by in [json!({"pairing": null})] {
        let read = json!({"by": by, "project": project});
        said.push(app.call("test.reads", read)["text"].to_string());
        for question in ["Question 1?", "New?"] {
            let raise = json!({
                "by": by, "project": project, "session": null, "question": question,
                "answers": ["Yes", "No"], "opinion": null,
            });
            said.push(app.call("test.raise", raise).to_string());
        }
    }
    assert!(said.concat().matches("Decision 1").count() > 3);
    for text in &said {
        assert!(!has_a_sign(text), "{text}");
    }

    // And in what none of this has said.
    let services = Path::new(env!("CARGO_MANIFEST_DIR")).join("src/services");
    let mut files: Vec<PathBuf> = fs::read_dir(services.join("decisions"))
        .expect("lists")
        .map(|it| it.expect("a file").path())
        .collect();
    files.extend(["chat/told.rs", "inbox/words.rs", "inbox/shown.rs"].map(|it| services.join(it)));
    files.push(services.join("../../../goober-chat/src/decision.rs"));
    assert!(files.len() > 8);
    for file in files {
        let text = fs::read_to_string(&file).expect("reads");
        for line in text.lines().filter(|it| !it.trim_start().starts_with("//")) {
            assert!(!has_a_sign(line), "{}: {line}", file.display());
        }
    }
}
