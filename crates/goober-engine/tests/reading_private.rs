//! What agents have read is in the requests to their providers and nowhere else.

mod chat;
mod common;
mod delivery;
mod projws;
mod reading;
mod workspace;

use std::collections::BTreeSet;

use chat::Talk;
use common::is_of_the_reading;
use goober_engine::describe_protocol;
use projws::{Scene, files_with};
use reading::{Desk, answers, asks, asks_after, list, read, says};
use serde_json::{Value, json};
use workspace::{App, Canary, id};

/// Whose engine writes down as much as it can.
fn all_logged() -> Desk {
    let scene = Scene::with(|command, _| {
        command.env("GOOBER_LOG", "trace");
    });
    let top = projws::repository(&scene.real.join("pond"));
    Desk::over(scene, top, &["sage"])
}

/// AC7. The text of a file is nowhere, its name is a text of the message, and all
/// of it goes when that is deleted.
#[test]
fn nothing_of_a_file_is_kept() {
    let mut desk = all_logged();
    let [inside, name, hidden, secret, says_git] = [(); 5].map(|()| Canary::new());
    let path = format!("src/{}.txt", name.0);
    desk.write(&path, &format!("one\n{}\n", inside.0));
    desk.write(&format!("src/.env.{}", hidden.0), "");
    desk.write("src/config.ini", &format!("api_key = \"7{}\"\n", secret.0));
    let look = asks_after(
        "Let me look.",
        &[list("src"), read(&path), read("src/config.ini")],
    );
    let said = desk.talk("Look.", json!([look, says("It has two lines.")]));
    let given = answers(&desk.requests().pop().expect("a request")).concat();
    assert!(inside.is_in(given[1].as_bytes()), "it was there: {given:?}");
    assert!(name.is_in(given[0].as_bytes()));
    for it in &given {
        assert!(
            !hidden.is_in(it.as_bytes()) && !secret.is_in(it.as_bytes()),
            "{it}"
        );
    }
    let nowhere = [&inside, &hidden, &secret];
    assert_eq!(files_with(&desk.scene.engine, &nowhere), [""; 0]);

    // The names are for the user, as long as the message is there.
    let message = json!({"id": said[1]["id"]});
    let files = desk.app().value("message.files_read", message.clone());
    assert_eq!(
        files,
        json!({"purged": false, "read": [
            {"repository": "pond", "path": "src", "is_folder": true, "lines": []},
            {"repository": "pond", "path": path, "is_folder": false,
             "lines": [{"from": 1, "to": 2}]},
            {"repository": "pond", "path": "src/config.ini", "is_folder": false,
             "lines": [{"from": 1, "to": 1}]},
        ]})
    );
    let kept = |desk: &mut Desk| {
        let sql = format!(
            "SELECT count(*) FROM content WHERE body LIKE '%{}%'",
            name.0
        );
        desk.app().number(&sql)
    };
    assert_eq!(kept(&mut desk), 1);
    for (what, sql) in [
        ("events", "SELECT kind || entity_id || payload FROM events"),
        ("the search", "SELECT title || body FROM search_text"),
    ] {
        let rows = desk.app().query(sql).concat();
        assert!(!rows.is_empty(), "{what}");
        assert!(!name.is_in(rows.concat().as_bytes()), "{what}");
    }
    assert!(!name.is_in(desk.scene.engine.log().as_bytes()));
    let event = "SELECT payload FROM events WHERE kind = 'agent.read'";
    let event = desk.app().query(event).concat();
    assert_eq!(event.len(), 1, "{event:?}");
    assert!(
        event[0].contains("\"files\":2") && event[0].contains("\"folders\":1"),
        "{event:?}"
    );

    // Nobody is sent any of it with the next message.
    desk.talk("Thanks.", json!([says("Sure.")]));
    let next = desk.requests().pop().expect("a request").to_string();
    for it in [&inside, &name, &hidden, &secret] {
        assert!(!it.is_in(next.as_bytes()), "{next}");
    }

    desk.app().value("message.purge", message.clone());
    assert_eq!(files_with(&desk.scene.engine, &[&inside, &name]), [""; 0]);
    let files = desk.app().value("message.files_read", message);
    assert_eq!(files, json!({"purged": true, "read": []}));
    // That something was read is still known, and how much.
    let session = desk.session.clone();
    let page = desk.app().page(&session);
    assert_eq!(page["messages"][1]["reading"], said[1]["reading"]);

    // What the agent writes itself is its message, also when it is from a file.
    let quote = format!("It says {}.", inside.0);
    let said = desk.talk("Look.", json!([asks(&[read(&path)]), says(&quote)]));
    assert!(!files_with(&desk.scene.engine, &[&inside]).is_empty());
    desk.app()
        .value("message.purge", json!({"id": said[1]["id"]}));
    assert_eq!(files_with(&desk.scene.engine, &[&inside]), [""; 0]);

    // Git repeats what it can't read, and that stays with it.
    let broken = format!("[core]\n\tfilemode = {}\n", says_git.0);
    projws::write(&desk.top.join(".git/config"), &broken);
    let given = desk.file("src/main.txt");
    assert!(
        given.contains("can't tell which files git ignores"),
        "{given}"
    );
    assert!(!says_git.is_in(given.as_bytes()));
    assert_eq!(files_with(&desk.scene.engine, &[&says_git]), [""; 0]);
    assert_eq!(desk.app().call("test.rebuild", json!({})), true);
}

/// AC12. What an agent has read stays with the reply that it read it for: no
/// thread, no recap and no handoff begins with it.
#[test]
fn fork_merge_handoff_carry_nothing() {
    let mut desk = all_logged();
    let [inside, name] = [(); 2].map(|()| Canary::new());
    let path = format!("src/{}.txt", name.0);
    desk.write(&path, &inside.0);
    let look = asks_after("Let me look.", &[read(&path)]);
    let said = desk.talk("Look.", json!([look, says("It has one line.")]));
    let session = desk.session.clone();
    let sent = desk.requests().len();

    let thread = desk.app().fork(&session, None, &id(&said[1]));
    // An agent reads something in the thread as well.
    let app = desk.app();
    let again = json!([asks(&[read(&path)]), says("Still one line.")]);
    app.script("openai", again);
    app.say_in(&session, &thread, "Look again.");
    app.until("burst.finished");
    let first = app.requests("openai")[sent].to_string();
    assert!(first.contains("It has one line.") && !first.contains("Let me look."));
    assert!(!inside.is_in(first.as_bytes()) && !name.is_in(first.as_bytes()));

    for kind in ["recap", "handoff"] {
        app.script("openai", json!([says("One line.")]));
        let draft = json!({"id": thread, "kind": kind, "shown_micro_usd": u64::MAX});
        app.value("thread.merge.draft", draft);
        let draft = app.requests("openai").pop().expect("a request");
        assert!(reading::tools(&draft).is_empty(), "{kind}: it only writes");
        assert_eq!(answers(&draft).len(), 0);
        let draft = draft.to_string();
        assert!(draft.contains("Still one line."), "{kind}: {draft}");
        assert!(
            !inside.is_in(draft.as_bytes()) && !name.is_in(draft.as_bytes()),
            "{kind}"
        );
    }
    app.merge(&thread, json!({"mode": "full"})).expect("merges");
    let page = app.page(&session);
    let last = page["messages"].as_array().expect("a list").last().cloned();
    assert_eq!(last.expect("a message")["after_reading"], true);
    desk.talk("And now?", json!([says("Nothing new.")]));
    let next = desk.requests().pop().expect("a request").to_string();
    assert!(next.contains("Still one line."));
    assert!(!inside.is_in(next.as_bytes()) && !name.is_in(next.as_bytes()));
    assert_eq!(files_with(&desk.scene.engine, &[&inside]), [""; 0]);
}

/// A no counts from the moment it is said: what the agent asks for after that is
/// not even looked at. The engine would write down that git told it nothing.
#[test]
fn no_file_is_opened_after_a_no() {
    let mut desk = all_logged();
    desk.app().call("test.limits", json!({"output": 40}));
    let has_looked = |desk: &Desk| desk.scene.engine.log().contains("an agent got nothing");

    let app = &mut desk.scene.app;
    app.script("openai", json!([{"text": ["Let me"], "open": true}]));
    app.say(&desk.session, "Read it.");
    app.until_text("Let me");
    desk.may_read(false);
    let app = &mut desk.scene.app;
    app.more("openai", json!({"asks": [read("src/main.txt")]}));
    app.until("burst.finished");
    let page = app.page(&desk.session);
    let end = chat::line(&page["messages"][1]);
    assert_eq!(end, "agent: - (interrupted: reading_off)");
    assert!(!has_looked(&desk));

    desk.may_read(true);
    desk.file("src/main.txt");
    assert!(has_looked(&desk), "or this test proves nothing");
}

/// Whatever is asked for, no event, no refusal and no line of the log repeats
/// it.
#[test]
fn requests_are_not_repeated() {
    let mut desk = all_logged();
    let canary = Canary::new();
    let word = canary.0.as_str();
    let mut called = BTreeSet::new();
    let mut failures = Vec::new();
    let (project, sage) = (desk.project.clone(), desk.agents[0].clone());
    let said = desk.talk(
        "Hello.",
        json!([asks(&[read(word), read("src/main.txt")]), says("Hi.")]),
    );
    let message = id(&said[1]);
    let mut ask = |method: &str, params: Value| {
        called.insert(method.to_owned());
        let answer = desk.app().ask(method, params);
        if answer["error"].is_object() {
            failures.push(answer["error"].to_string());
        }
    };
    for (method, known) in [
        ("agent.file_access", &sage),
        ("agent.try_files_again", &sage),
        ("message.files_read", &message),
        ("project.agent_reading", &project),
    ] {
        ask(method, json!({ "id": known }));
        ask(method, json!({ "id": word }));
        ask(method, json!({"id": known, word: word}));
        ask(method, json!(word));
    }
    for (id, on) in [
        (word, json!(true)),
        (&*project, json!(word)),
        (&*project, json!(true)),
    ] {
        ask("project.set_agent_reading", json!({"id": id, "on": on}));
    }
    for question in [json!(1), json!(word)] {
        let params = json!({"id": word, "question": question});
        ask("burst.answer_now", params);
    }
    ask("fake.reading", json!({ "live": word }));

    let described = describe_protocol();
    let all = described["methods"].as_array().expect("methods").iter();
    let all = all.map(|it| it["name"].as_str().expect("a name").to_owned());
    let all: BTreeSet<_> = all.filter(|it| is_of_the_reading(it)).collect();
    assert_eq!(called, all, "none was forgotten");
    assert_eq!(failures.len(), 17, "{failures:#?}");
    for failure in &failures {
        assert!(!canary.is_in(failure.as_bytes()), "{failure}");
        assert!(!failure.contains("\"internal\""), "{failure}");
    }
    assert_eq!(files_with(&desk.scene.engine, &[&canary]), [""; 0]);
}
