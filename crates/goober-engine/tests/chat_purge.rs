//! What a crash leaves of a reply, and that a purge gets all of it.

mod chat;
mod common;
mod delivery;
mod workspace;

use chat::{Talk, blocks, crash_and_restart, start};
use delivery::Follower;
use serde_json::{Value, json};
use workspace::{App, Canary, files_with, id};

#[test]
fn chat_crash_midstream() {
    let engine = start();
    let mut app = Follower::enter(&engine);
    let room = app.room(&["ana", "ben"]);
    app.no_limits();
    app.script("openai", json!([{"text": ["One two "], "open": true}]));
    app.subscribe(0);
    let asked = app.say(&room.session, "@ana @ben count");
    // Saved without being told to, and then again only what is new.
    app.until("message.part_saved");
    app.more("openai", json!({"text": ["three "], "open": true}));
    app.until("message.part_saved");
    let saved = app.query(
        "SELECT c.body FROM content AS c JOIN events AS e ON e.seq = c.created_seq
         WHERE e.kind = 'message.part_saved' ORDER BY e.seq",
    );
    assert_eq!(saved, [["One two "], ["three "]]);
    let waiting = app.say(&room.session, "@ben and then?");

    let engine = crash_and_restart(engine);
    let mut app = Follower::enter(&engine);
    let page = app.page(&room.session);
    assert_eq!(
        app.lines(&room.session),
        [
            "user: @ana @ben count",
            "agent: One two three  (interrupted: engine_stopped)",
            "user: @ben and then? (queued)",
        ]
    );
    assert_eq!(page["burst"], Value::Null);
    let burst = page["messages"][0]["burst_id"].clone();
    let burst = app.value("burst.get", json!({"id": burst}));
    assert_eq!(burst["state"], "interrupted");
    assert_eq!(burst["message_id"], *asked);

    // Nothing is sent because the engine starts. Once the user says so, the
    // message that waited is first, and the agent sees what there was.
    app.call(
        "secrets.set",
        json!({"provider": "openai", "key": "fake-key"}),
    );
    assert_eq!(app.requests("openai").len(), 0);
    app.replies(&["Four."]);
    let seq = page["seq"].as_u64().expect("a number");
    app.subscribe(seq);
    app.call("session.send_waiting", json!({"id": room.session}));
    app.until("burst.finished");
    let lines = app.lines(&room.session);
    assert_eq!(lines[2..], ["user: @ben and then?", "agent: Four."]);
    assert_eq!(app.page(&room.session)["messages"][2]["id"], *waiting);
    assert_eq!(
        blocks(&app.requests("openai")[0])[1],
        "user: [@ana]: One two three"
    );
    assert_eq!(app.call("test.rebuild", json!({})), true);

    // A second crash changes nothing more.
    let engine = crash_and_restart(engine);
    let mut app = Follower::enter(&engine);
    assert_eq!(app.lines(&room.session), lines);
}

/// Asked to stop, the engine stores all of it and not only the last part.
#[test]
fn chat_engine_stops_midstream() {
    let engine = start();
    let mut app = Follower::enter(&engine);
    let room = app.room(&["ana"]);
    app.no_limits();
    app.script("openai", json!([{"text": ["All of this"], "open": true}]));
    app.subscribe(0);
    app.say(&room.session, "Go");
    app.until_text("All of this");
    engine.signal(nix::sys::signal::Signal::SIGTERM);
    let (status, dir) = engine.wait();
    assert!(status.success());
    let engine = chat::start_in(dir);
    let mut app = Follower::enter(&engine);
    assert_eq!(
        app.lines(&room.session),
        [
            "user: Go",
            "agent: All of this (interrupted: engine_stopped)"
        ]
    );
}

#[test]
fn purge_render() {
    let engine = start();
    let mut app = Follower::enter(&engine);
    let room = app.room(&["ana", "ben"]);
    app.no_limits();
    let (question, answer) = (Canary::new(), Canary::new());
    app.subscribe(0);
    // Long enough in the making that a part of it is stored by itself.
    app.script("openai", json!([{"text": [answer.0], "open": true}]));
    let asked = app.say(&room.session, &format!("@ana {}", question.0));
    let refused = |app: &mut Follower| {
        for (method, id) in [("message.purge", &asked), ("session.purge", &room.session)] {
            assert_eq!(app.code(method, json!({"id": id})), "session_busy");
        }
    };
    app.until("message.part_saved");
    refused(&mut app);
    app.more("openai", json!({"text": [" done"]}));
    app.until("burst.finished");
    let replied = id(&app.page(&room.session)["messages"][1]);
    // Two places: the part and the whole.
    let sql = format!(
        "SELECT count(*) FROM content WHERE body LIKE '{}%'",
        answer.0
    );
    assert_eq!(app.number(&sql), 2);
    let indexed =
        format!("SELECT count(*) FROM search_doc WHERE ref_id IN ('{asked}', '{replied}')");
    assert_eq!(app.number(&indexed), 2);

    // While a question is open there is a burst too.
    app.limits(json!(0), json!("off"));
    app.say(&room.session, "@ben your turn");
    app.until("burst.waiting");
    refused(&mut app);
    let burst = app.page(&room.session)["burst"]["id"].clone();
    app.value("burst.stop", json!({"id": burst}));
    app.no_limits();

    for message in [&asked, &replied] {
        let purged = app.value("message.purge", json!({"id": message}));
        assert_eq!(
            purged,
            json!({
                "finished": true, "blocked_by": null, "copies": [],
                "tasks": {"suggestions": 0, "kept": 0, "left_without_plan": 0},
                "decisions": {"dropped": 0, "kept": 0, "left_without_plan": 0},
            })
        );
    }
    assert_eq!(
        files_with(&engine.data_dir(), &[&question, &answer]),
        [""; 0]
    );
    assert_eq!(app.number(&indexed), 0);
    assert_eq!(
        app.lines(&room.session)[..2],
        ["user: purged", "agent: purged"]
    );

    // Every agent sees the same placeholder, in its own place.
    app.replies(&["1", "2"]);
    app.say(&room.session, "@ana @ben what was it?");
    app.until("burst.finished");
    let gone = "(This message was deleted.)";
    let requests = app.requests("openai");
    assert_eq!(
        blocks(&requests[1])[..2],
        [
            format!("user: [@user]: {gone}"),
            format!("assistant: {gone}")
        ]
    );
    assert_eq!(
        blocks(&requests[2])[..2],
        [
            format!("user: [@user]: {gone}"),
            format!("user: [@ana]: {gone}")
        ]
    );

    // Again is fine, and changes nothing.
    let seq = app.page(&room.session)["seq"].clone();
    let again = app.call("message.purge", json!({"id": asked}));
    assert_eq!(
        (&again["seq"], &again["value"]["finished"]),
        (&seq, &json!(true))
    );
    assert_eq!(app.call("test.rebuild", json!({})), true);
}

/// A message that still waits is taken back by purging it: nobody is asked.
#[test]
fn purge_of_a_waiting_message() {
    let engine = start();
    let mut app = Follower::enter(&engine);
    let room = app.room(&["ana"]);
    app.no_limits();
    app.subscribe(0);
    app.script("openai", json!([{"text": ["Hm"], "open": true}]));
    app.say(&room.session, "First");
    app.until_text("Hm");
    let text = Canary::new();
    let second = app.say(&room.session, &text.0);
    let engine = crash_and_restart(engine);
    let mut app = Follower::enter(&engine);
    assert_eq!(app.lines(&room.session).len(), 3);
    app.value("message.purge", json!({"id": second}));
    assert_eq!(app.lines(&room.session).len(), 2);
    assert_eq!(files_with(&engine.data_dir(), &[&text]), [""; 0]);
    app.call(
        "secrets.set",
        json!({"provider": "openai", "key": "fake-key"}),
    );
    app.replies(&["Third"]);
    let seq = app.page(&room.session)["seq"].as_u64().expect("a number");
    app.subscribe(seq);
    app.say(&room.session, "Second try");
    app.until("burst.finished");
    assert_eq!(app.requests("openai").len(), 1);
    assert_eq!(
        app.lines(&room.session)[2..],
        ["user: Second try", "agent: Third"]
    );
}

#[test]
fn purge_session() {
    let engine = start();
    let mut app = Follower::enter(&engine);
    let about = Canary::new();
    app.value("profile.update", json!({"about": "Old"}));
    let room = app.room(&["ana"]);
    app.no_limits();
    app.subscribe(0);
    let all = [(); 5].map(|()| Canary::new());
    let [title, earlier, said, reply, thread] = &all;
    for name in [earlier, title] {
        let params = json!({"id": room.session, "title": name.0});
        app.value("session.rename", params);
    }
    app.value("profile.update", json!({"about": about.0}));
    app.replies(&[&reply.0, "Kept"]);
    let from = app.say(&room.session, &said.0);
    app.until("burst.finished");
    let other = app.session(&room.project);
    app.say(&other, "Stays");
    app.until("burst.finished");
    let branch = app.call(
        "test.branch",
        json!({
            "session": room.session, "from": from, "text": thread.0, "recap": "A recap",
            "note_in": other, "brief": "Build it",
        }),
    );

    let purged = app.value("session.purge", json!({"id": room.session}));
    assert_eq!(purged["finished"], true);
    // What was made from it and is somewhere else. The recap was in it.
    assert_eq!(
        purged["copies"],
        json!([
            {"kind": "handoff", "id": branch["note"], "session_id": other},
            {"kind": "brief", "id": branch["run"], "session_id": room.session},
        ])
    );
    let gone: Vec<_> = all.iter().collect();
    assert_eq!(files_with(&engine.data_dir(), &gone), [""; 0]);
    assert_eq!(
        app.number("SELECT count(*) FROM content WHERE body = 'A recap'"),
        0
    );
    // The profile's text is not the session's, and the next session is.
    let page = app.page(&room.session);
    let shown: Vec<_> = page["messages"]
        .as_array()
        .expect("a list")
        .iter()
        .collect();
    assert_eq!(shown[0]["body"], "purged");
    assert_eq!(shown[1]["note"], "profile");
    assert_eq!(shown[1]["body"], json!({"text": about.0}));
    assert_eq!(
        app.value("session.get", json!({"id": room.session}))["title"],
        "purged"
    );
    assert_eq!(app.lines(&other)[..2], ["user: Stays", "agent: Kept"]);
    assert_eq!(
        app.code("session.purge", json!({"id": "x"})),
        "session_not_found"
    );
    assert_eq!(app.call("test.rebuild", json!({})), true);
}

/// Recaps and notes from every thread that had the message in it, and from no
/// other.
#[test]
fn purge_lists_copies() {
    let engine = start();
    let mut app = Follower::enter(&engine);
    let room = app.room(&["ana"]);
    app.no_limits();
    app.subscribe(0);
    app.replies(&["1", "2"]);
    let first = app.say(&room.session, "First");
    app.until("burst.finished");
    let second = app.say(&room.session, "Second");
    app.until("burst.finished");
    let mut branch = |parent: &Value, from: &str| {
        let params = json!({
            "session": room.session, "parent": parent, "from": from, "text": "Aside",
            "recap": "A recap",
        });
        app.call("test.branch", params)
    };
    let early = branch(&Value::Null, &first);
    let late = branch(&Value::Null, &second);
    let aside = late["message"].as_str().expect("an id").to_owned();
    let nested = branch(&late["thread"], &aside);
    let mut copies = |message: &str| {
        let purged = app.value("message.purge", json!({"id": message}));
        let copies = purged["copies"].as_array().expect("a list").clone();
        let mut ids: Vec<_> = copies.iter().map(|copy| copy["id"].clone()).collect();
        ids.sort_by_key(Value::to_string);
        ids
    };
    let sorted = |branches: &[&Value]| {
        let mut ids: Vec<_> = branches.iter().map(|it| it["recap"].clone()).collect();
        ids.sort_by_key(Value::to_string);
        ids
    };
    // Of the thread's own message: its recap, and the one of the thread in it.
    assert_eq!(copies(&aside), sorted(&[&late, &nested]));
    assert_eq!(copies(&second), sorted(&[&late, &nested]));
    assert_eq!(copies(&first), sorted(&[&early, &late, &nested]));
    // Once a copy is gone as well it is not listed any more.
    copies(early["recap"].as_str().expect("an id"));
    assert_eq!(copies(&first), sorted(&[&late, &nested]));
}

/// Another program that reads the database keeps the purge from finishing, and
/// the user is told so.
#[test]
fn purge_not_finished() {
    let engine = start();
    let mut app = Follower::enter(&engine);
    let room = app.room(&["ana"]);
    app.no_limits();
    app.subscribe(0);
    app.replies(&["Ok"]);
    let said = app.say(&room.session, "Forget this");
    app.until("burst.finished");

    let reader = rusqlite::Connection::open(engine.data_dir().join("goober.db")).expect("opens");
    reader.execute_batch("BEGIN").expect("begins");
    let count: i64 = reader
        .query_row("SELECT count(*) FROM content", [], |row| row.get(0))
        .expect("reads");
    assert!(count > 0);
    let purged = app.value("message.purge", json!({"id": said}));
    assert_eq!(purged["finished"], false);
    assert_eq!(purged["blocked_by"], "database_in_use");
    assert_eq!(app.lines(&room.session)[0], "user: purged");
    reader.execute_batch("COMMIT").expect("ends");
    let again = app.value("message.purge", json!({"id": said}));
    assert_eq!(again["finished"], true);
}

/// What is being written in one session neither keeps the purge of another from
/// finishing nor is harmed by it.
#[test]
fn purge_beside_a_reply() {
    let engine = start();
    let mut app = Follower::enter(&engine);
    let room = app.room(&["ana", "ben@fireworks"]);
    let other = app.session(&room.project);
    app.no_limits();
    app.subscribe(0);
    let text = Canary::new();
    app.script("openai", json!([{"text": [text.0]}]));
    app.say(&other, "@ana hello");
    app.until("burst.finished");
    app.script("openai", json!([{"text": ["One @ben"], "open": true}]));
    app.script("fireworks", json!([{"text": ["Two"]}]));
    app.say(&room.session, "@ana go");
    app.until_text("@ben");
    for _ in 0..10 {
        let purged = app.value("session.purge", json!({"id": other}));
        assert_eq!(purged["finished"], true);
    }
    app.more("openai", json!({}));
    app.until("burst.finished");
    assert_eq!(
        app.lines(&room.session),
        ["user: @ana go", "agent: One @ben", "agent: Two"]
    );
    assert_eq!(files_with(&engine.data_dir(), &[&text]), [""; 0]);
}

/// A draft is being made from the text, so the text cannot go meanwhile.
#[test]
fn purge_waits_for_a_draft() {
    let engine = start();
    let mut app = Follower::enter(&engine);
    let mut other = Follower::enter(&engine);
    let room = app.room(&["ana"]);
    app.no_limits();
    app.subscribe(0);
    app.script(
        "openai",
        json!([{"text": ["Ok"]}, {"text": ["A recap"], "open": true}]),
    );
    let said = app.say(&room.session, "Hello");
    app.until("burst.finished");
    let draft = other.send(
        "test.draft",
        json!({"session": room.session, "purpose": "recap"}),
    );
    app.until("call.started");
    assert_eq!(
        app.code("message.purge", json!({"id": said})),
        "session_busy"
    );
    app.more("openai", json!({}));
    assert_eq!(other.answer(draft)["result"]["text"], "A recap");
    let purged = app.value("message.purge", json!({"id": said}));
    assert_eq!(purged["finished"], true);
}
