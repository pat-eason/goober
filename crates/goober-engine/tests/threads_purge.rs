//! Deleting a message reaches every thread that shows it, and waits for nobody
//! who does not see it.

mod chat;
mod common;
mod delivery;
mod workspace;

use chat::{Room, Talk, blocks, start};
use delivery::Follower;
use serde_json::{Value, json};
use workspace::{App, Canary, files_with, id};

const GONE: &str = "(This message was deleted.)";

/// What agent number `agent` is sent when it is asked something in a line.
fn seen(app: &mut Follower, room: &Room, thread: Option<&str>, agent: &str) -> Vec<String> {
    app.replies(&["Yes."]);
    let text = format!("@{agent} still there?");
    match thread {
        Some(thread) => app.say_in(&room.session, thread, &text),
        None => app.say(&room.session, &text),
    };
    app.until("burst.finished");
    blocks(&app.requests("openai").pop().expect("a request"))
}

fn busy(app: &mut Follower, message: &str) -> bool {
    let answer = app.ask("message.purge", json!({"id": message}));
    match answer["error"]["code"].as_str() {
        Some(code) => {
            assert_eq!(code, "session_busy");
            true
        }
        None => {
            assert_eq!(answer["result"]["value"]["finished"], true, "{answer}");
            false
        }
    }
}

/// Say something in a thread or the main line, let the agent answer, and return
/// the ids of both.
fn talk(app: &mut Follower, room: &Room, thread: Option<&str>, text: &str) -> [String; 2] {
    app.replies(&["Ok."]);
    let said = match thread {
        Some(thread) => app.say_in(&room.session, thread, text),
        None => app.say(&room.session, text),
    };
    app.until("burst.finished");
    let page = match thread {
        Some(thread) => app.page_in(&room.session, thread),
        None => app.page(&room.session),
    };
    let reply = page["messages"].as_array().expect("a list").last();
    [said, id(reply.expect("a reply"))]
}

#[test]
fn threads_purge_reach() {
    let engine = start();
    let mut app = Follower::enter(&engine);
    let room = app.room(&["ana", "ben"]);
    app.no_limits();
    app.subscribe(0);
    let text = Canary::new();
    let early = talk(&mut app, &room, None, "@ana First");
    let before = app.fork(&room.session, None, &early[1]);
    let gone = talk(&mut app, &room, None, &format!("@ana {}", text.0));
    let child = app.fork(&room.session, None, &gone[1]);
    let aside = talk(&mut app, &room, Some(&child), "@ana Aside");
    let grandchild = app.fork(&room.session, Some(&child), &aside[0]);
    let indexed = format!(
        "SELECT count(*) FROM search_doc WHERE ref_id = '{}'",
        gone[0]
    );
    assert_eq!(app.number(&indexed), 1);
    assert!(!files_with(&engine.data_dir(), &[&text]).is_empty());

    // What came out of threads: one that never had it, its child, and the
    // grandchild, as a recap in the session and as a merge in a thread.
    let made = |app: &mut Follower, source: &str, kind: &str, into: Option<&str>| {
        let params = json!({
            "session": room.session, "source": source, "kind": kind, "into": into,
        });
        let made = app.call("test.bring_back", params);
        made.as_str().expect("an id").to_owned()
    };
    made(&mut app, &before, "recap", None);
    let recap = made(&mut app, &child, "recap", None);
    let merge = made(&mut app, &grandchild, "merge", Some(&child));
    let note = made(&mut app, &grandchild, "handoff", None);

    let purged = app.value("message.purge", json!({"id": gone[0]}));
    assert_eq!(purged["finished"], true);
    let copy = |kind: &str, id: &str| json!({"kind": kind, "id": id, "session_id": room.session});
    let mut copies = purged["copies"].as_array().expect("a list").clone();
    copies.sort_by_key(Value::to_string);
    let mut wanted = [
        copy("recap", &recap),
        copy("merge", &merge),
        copy("handoff", &note),
    ];
    wanted.sort_by_key(Value::to_string);
    assert_eq!(copies, wanted);
    assert_eq!(
        app.until("message.purged")["data"]["thread_id"],
        Value::Null
    );

    // In none of the files, the write-ahead log among them, nor in the index.
    let files = std::fs::read_dir(engine.data_dir()).expect("lists");
    let names: Vec<_> = files
        .map(|file| {
            file.expect("a file")
                .file_name()
                .into_string()
                .expect("text")
        })
        .collect();
    for file in ["goober.db", "goober.db-wal"] {
        assert!(names.iter().any(|name| name == file), "{names:?}");
    }
    assert_eq!(files_with(&engine.data_dir(), &[&text]), [""; 0]);
    assert_eq!(app.number(&indexed), 0);

    // The same placeholder in the same place, for whoever looks.
    let placeholder = format!("user: [@user]: {GONE}");
    for thread in [None, Some(&*child), Some(&*grandchild)] {
        for agent in ["ana", "ben"] {
            let seen = seen(&mut app, &room, thread, agent);
            assert_eq!(seen[2], placeholder);
            assert_eq!(seen.iter().filter(|it| it.contains(GONE)).count(), 1);
        }
    }
    let seen = seen(&mut app, &room, Some(&before), "ana");
    assert!(!seen.concat().contains(GONE));
    assert_eq!(app.call("test.rebuild", json!({})), true);
}

/// A message cannot go while somebody is writing who sees it. That is its own
/// line and every thread that begins with it, and no other.
#[test]
fn threads_purge_beside_a_reply() {
    let engine = start();
    let mut app = Follower::enter(&engine);
    let room = app.room(&["ana"]);
    app.no_limits();
    app.subscribe(0);
    let first = talk(&mut app, &room, None, "First");
    let second = talk(&mut app, &room, None, "Second");
    let third = talk(&mut app, &room, None, "Third");
    let child = app.fork(&room.session, None, &second[0]);
    let aside = talk(&mut app, &room, Some(&child), "Aside");
    let grandchild = app.fork(&room.session, Some(&child), &aside[0]);
    let beside = app.fork(&room.session, None, &first[0]);
    let other = talk(&mut app, &room, Some(&beside), "Beside");

    // Somebody writes in the grandchild. It begins with the first two lines of
    // the session, and with the question in the child but not with the answer.
    app.script("openai", json!([{"text": ["Well"], "open": true}]));
    let asked = app.say_in(&room.session, &grandchild, "Below");
    app.until_text("Well");
    let reply = id(&app.page_in(&room.session, &grandchild)["messages"][1]);
    for message in [&first[0], &first[1], &second[0], &aside[0], &asked, &reply] {
        assert!(busy(&mut app, message));
    }
    for message in [&second[1], &third[0], &aside[1], &other[0]] {
        assert!(!busy(&mut app, message));
    }
    // Everything that was said in the session has to wait for all of it.
    let session = json!({"id": room.session});
    assert_eq!(app.code("session.purge", session.clone()), "session_busy");
    // The reply was not disturbed, and now that it is done the rest can go.
    app.more("openai", json!({"text": [", yes."]}));
    app.until("burst.finished");
    assert_eq!(
        app.lines_in(&room.session, &grandchild)[1],
        "agent: Well, yes."
    );
    for message in [&first[0], &asked, &reply] {
        assert!(!busy(&mut app, message));
    }

    // A thread does not see what is said in its parent after the branch, and
    // the main line does not see its threads.
    app.script("openai", json!([{"text": ["Main"], "open": true}]));
    app.say(&room.session, "Main line");
    app.until_text("Main");
    assert!(!busy(&mut app, &aside[0]));
    assert!(busy(&mut app, &third[1]));
    app.more("openai", json!({}));
    app.until("burst.finished");
    assert_eq!(app.value("session.purge", session)["finished"], true);
    let left = "SELECT count(*) FROM content WHERE kind = 'message'";
    assert_eq!(app.number(left), 0);
    assert_eq!(app.call("test.rebuild", json!({})), true);
}

/// Nobody is shown a message that waits for its turn, so it can be taken back
/// while the others are talking.
#[test]
fn threads_purge_of_a_waiting_message() {
    let engine = start();
    let mut app = Follower::enter(&engine);
    let room = app.room(&["ana"]);
    app.no_limits();
    app.subscribe(0);
    let first = talk(&mut app, &room, None, "First");
    let thread = app.fork(&room.session, None, &first[1]);
    let text = Canary::new();
    app.script("openai", json!([{"text": ["Well"], "open": true}]));
    app.say_in(&room.session, &thread, "Aside");
    app.until_text("Well");
    let waiting = app.say_in(&room.session, &thread, &text.0);
    app.say_in(&room.session, &thread, "Kept");
    assert!(!busy(&mut app, &waiting));
    assert_eq!(files_with(&engine.data_dir(), &[&text]), [""; 0]);
    app.replies(&["Good."]);
    app.more("openai", json!({}));
    app.until("burst.finished");
    app.until("burst.finished");
    assert_eq!(
        app.lines_in(&room.session, &thread),
        ["user: Aside", "agent: Well", "user: Kept", "agent: Good."]
    );
}

/// The same for a draft: it holds up the purge of what it is made from.
#[test]
fn threads_purge_beside_a_draft() {
    let engine = start();
    let mut app = Follower::enter(&engine);
    let mut other = Follower::enter(&engine);
    let room = app.room(&["ana"]);
    app.no_limits();
    app.subscribe(0);
    let first = talk(&mut app, &room, None, "First");
    let second = talk(&mut app, &room, None, "Second");
    let thread = app.fork(&room.session, None, &first[1]);
    let aside = talk(&mut app, &room, Some(&thread), "Aside");
    app.script("openai", json!([{"text": ["A recap"], "open": true}]));
    // The calls so far are in the log, and the next one is the draft's.
    let calls = app.number("SELECT count(*) FROM events WHERE kind = 'call.started'");
    let params = json!({"session": room.session, "thread": thread, "purpose": "recap"});
    let draft = other.send("test.draft", params);
    common::wait_for("the draft to begin", || {
        let now = app.number("SELECT count(*) FROM events WHERE kind = 'call.started'");
        (now > calls).then_some(())
    });
    assert!(busy(&mut app, &first[0]));
    assert!(busy(&mut app, &aside[1]));
    assert!(!busy(&mut app, &second[0]));
    app.more("openai", json!({}));
    assert_eq!(other.answer(draft)["result"]["text"], "A recap");
    assert!(!busy(&mut app, &aside[1]));
}
