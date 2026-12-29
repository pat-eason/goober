//! Deleting a message reaches everything that was made from it, through however
//! many threads and sessions.

mod chat;
mod common;
mod delivery;
mod workspace;

use chat::{Room, Talk, start};
use delivery::Follower;
use serde_json::{Value, json};
use workspace::{App, Canary, files_with, id};

const GONE: &str = "(This message was deleted.)";

fn ids(copies: &Value) -> Vec<String> {
    copies.as_array().expect("a list").iter().map(id).collect()
}

/// One text and where it went: said in a thread that is two deep, which came
/// back as a whole, then again as a recap, then from a new thread as a note in
/// another session, and from a thread there as a recap once more.
struct Trail {
    room: Room,
    text: Canary,
    said: String,
    /// Every text that was made from it and repeats it, in order.
    copies: Vec<String>,
    threads: Vec<String>,
    other: String,
}

fn leave_a_trail(app: &mut Follower) -> Trail {
    let (room, said) = app.started(&["ana"]);
    let session = room.session.clone();
    let text = Canary::new();
    let one = app.fork(&session, None, &said[1]);
    let first = app.talk(&session, Some(&one), "One", &["Yes."]);
    let two = app.fork(&session, Some(&one), &first[1]);
    let gone = app.talk(&session, Some(&two), &text.0, &["Noted."]);
    let repeat = |mode: &str| json!({"mode": mode, "text": format!("It said {}.", text.0)});
    let mut copies = Vec::new();
    let mut end = |app: &mut Follower, thread: &str, how: Value| {
        let merged = app.merge(thread, how).expect("ends");
        let message = merged["message"].clone();
        if message["merge"]["mode"] != "full" {
            copies.push(id(&message));
        }
        message
    };
    end(app, &two, json!({"mode": "full"}));
    let recap = end(app, &one, repeat("recap"));
    let three = app.fork(&session, None, &id(&recap));
    app.talk(&session, Some(&three), "Three", &["Yes."]);
    let note = end(app, &three, repeat("handoff"));
    let other = note["session_id"].as_str().expect("an id").to_owned();
    let four = app.fork(&other, None, &id(&note));
    app.talk(&other, Some(&four), "Four", &["Yes."]);
    end(app, &four, repeat("recap"));
    Trail {
        room,
        text,
        said: gone[0].clone(),
        copies,
        threads: vec![one, two, three, four],
        other,
    }
}

/// The text is in the database as often as somebody wrote it.
fn times(app: &mut Follower, text: &Canary) -> u64 {
    app.number(&format!(
        "SELECT count(*) FROM content WHERE body LIKE '%{}%'",
        text.0
    ))
}

#[test]
fn merge_purge_lists_every_copy() {
    let engine = start();
    let mut app = Follower::enter(&engine);
    let trail = leave_a_trail(&mut app);
    let session = trail.room.session.as_str();
    assert_eq!(times(&mut app, &trail.text), 4);

    let purged = app.value("message.purge", json!({"id": trail.said}));
    assert_eq!(purged["finished"], true);
    assert_eq!(ids(&purged["copies"]), trail.copies);
    let kinds = purged["copies"].as_array().expect("a list").iter();
    let kinds: Vec<_> = kinds.map(|it| (&it["kind"], &it["session_id"])).collect();
    assert_eq!(
        json!(kinds),
        json!([
            ["merge", session],
            ["handoff", trail.other],
            ["merge", trail.other]
        ])
    );
    // Where the thread came back as a whole it is gone without being a copy.
    let seen = app.view(session, Some(&trail.threads[0])).concat();
    assert!(seen.contains(GONE) && !seen.contains(&trail.text.0));
    assert_eq!(times(&mut app, &trail.text), 3);

    // The list is as long as before when one in the middle is gone, except for
    // that one: what came after it can still repeat it.
    app.value("message.purge", json!({"id": trail.copies[1]}));
    let again = app.value("message.purge", json!({"id": trail.said}));
    assert_eq!(
        ids(&again["copies"]),
        [&*trail.copies[0], &*trail.copies[2]]
    );
    for copy in [&trail.copies[0], &trail.copies[2]] {
        app.value("message.purge", json!({"id": copy}));
    }
    let again = app.value("message.purge", json!({"id": trail.said}));
    assert_eq!(again["copies"], json!([]));
    assert_eq!(files_with(&engine.data_dir(), &[&trail.text]), [""; 0]);
    assert_eq!(app.call("test.rebuild", json!({})), true);
}

/// All at once, when the user says so.
#[test]
fn merge_purge_with_copies() {
    let engine = start();
    let mut app = Follower::enter(&engine);
    let trail = leave_a_trail(&mut app);
    let session = trail.room.session.as_str();
    let mine = trail.copies.iter().chain([&trail.said]);
    let mine = mine.map(|message| format!("'{message}'"));
    let indexed = format!(
        "SELECT count(*) FROM search_doc WHERE ref_id IN ({})",
        mine.collect::<Vec<_>>().join(", ")
    );
    assert_eq!(app.number(&indexed), trail.copies.len() as u64 + 1);
    // A thread that never had it, and what came of that.
    let hello = id(&app.page(session)["messages"][1]);
    let beside = app.fork(session, None, &hello);
    app.talk(session, Some(&beside), "Beside", &["Yes."]);
    let kept = json!({"mode": "recap", "text": "Nothing about it"});
    app.merge(&beside, kept).expect("merges");

    let purged = app.value("message.purge", json!({"id": trail.said, "copies": true}));
    assert_eq!(
        (&purged["finished"], &purged["copies"]),
        (&json!(true), &json!([]))
    );
    assert_eq!(files_with(&engine.data_dir(), &[&trail.text]), [""; 0]);
    assert_eq!(app.number(&indexed), 0);
    // Each of them says so to whoever follows its session.
    let mut told = Vec::new();
    while told.len() < 4 {
        let event = app.until("message.purged");
        told.push((
            event["entity_id"].clone(),
            event["data"]["session_id"].clone(),
        ));
    }
    let wanted = [
        (&trail.said, session),
        (&trail.copies[0], session),
        (&trail.copies[1], &trail.other),
        (&trail.copies[2], &trail.other),
    ];
    let wanted = wanted.map(|(message, session)| (json!(message), json!(session)));
    assert_eq!(told, wanted);
    assert_eq!(
        app.lines(session)[2..],
        ["system: purged", "system: Nothing about it"]
    );
    assert_eq!(app.lines(&trail.other), ["system: purged"; 2]);
    // With the header above nothing, as agents see it. Nobody is asked to write
    // about a conversation that says nothing, so it needs one more word.
    app.talk(&trail.other, None, "What now?", &["Yes."]);
    let seen = app.view(&trail.other, None);
    assert!(seen[0].contains("This session goes on from a side thread") && seen[0].contains(GONE));
    // Again is fine.
    let events = app.number("SELECT count(*) FROM events WHERE kind = 'message.purged'");
    app.value("message.purge", json!({"id": trail.said, "copies": true}));
    let after = app.number("SELECT count(*) FROM events WHERE kind = 'message.purged'");
    assert_eq!(after, events);
    assert_eq!(app.call("test.rebuild", json!({})), true);
}

#[test]
fn merge_purge_session_with_copies() {
    let engine = start();
    let mut app = Follower::enter(&engine);
    let trail = leave_a_trail(&mut app);
    let session = json!({"id": trail.room.session});
    let purged = app.value("session.purge", session);
    // What is in another session is listed, also what was made there since.
    assert_eq!(ids(&purged["copies"]), trail.copies[1..]);
    assert_eq!(times(&mut app, &trail.text), 2);
    let session = json!({"id": trail.room.session, "copies": true});
    let purged = app.value("session.purge", session);
    assert_eq!(purged["copies"], json!([]));
    assert_eq!(files_with(&engine.data_dir(), &[&trail.text]), [""; 0]);
    // The rest of the other session is not about it.
    let four = app.lines_in(&trail.other, &trail.threads[3]);
    assert_eq!(four, ["user: Four", "agent: Yes."]);
}

/// Nobody may be writing who is shown what goes: also where a thread came back
/// as a whole, and with the copies also where those are.
#[test]
fn merge_purge_beside_a_reply() {
    let engine = start();
    let mut app = Follower::enter(&engine);
    let (room, said) = app.started(&["ana"]);
    let session = room.session.as_str();
    let thread = app.fork(session, None, &said[1]);
    let aside = app.talk(session, Some(&thread), "Aside", &["Yes."]);
    let other = app.fork(session, None, &said[1]);
    app.talk(session, Some(&other), "Other", &["Yes."]);
    let later = app.fork(session, None, &said[1]);
    app.talk(session, Some(&later), "Later", &["Yes."]);
    let more = app.fork(session, Some(&thread), &aside[0]);
    app.talk(session, Some(&more), "More", &["Yes."]);
    app.merge(&thread, json!({"mode": "full"})).expect("merges");
    let recap = json!({"mode": "recap", "text": "A recap"});
    app.merge(&other, recap).expect("merges");
    let note = json!({"mode": "handoff", "text": "A note"});
    let note = app.merge(&more, note).expect("goes on")["message"].clone();
    let there = note["session_id"].as_str().expect("an id").to_owned();

    // In the main line, which shows the thread that came back.
    app.script("openai", json!([{"text": ["Well"], "open": true}]));
    app.say(session, "Go on");
    app.until_text("Well");
    let purge = |message: &str, copies| json!({"id": message, "copies": copies});
    for message in &aside {
        let code = app.code("message.purge", purge(message, false));
        assert_eq!(code, "session_busy");
    }
    // Not shown there: the other thread came back as a recap only.
    let shown = app.page_in(session, &other)["messages"][0].clone();
    app.value("message.purge", purge(&id(&shown), false));
    // But the recap is, so together they have to wait, and nothing has gone.
    let shown = app.page_in(session, &other)["messages"][1].clone();
    let code = app.code("message.purge", purge(&id(&shown), true));
    assert_eq!(code, "session_busy");
    assert_eq!(app.lines_in(session, &other)[1], "agent: Yes.");
    app.more("openai", json!({}));
    app.until("burst.finished");

    // In the session that the note went to.
    app.script("openai", json!([{"text": ["There"], "open": true}]));
    app.say(&there, "Go on");
    app.until_text("There");
    let code = app.code("message.purge", purge(&aside[0], true));
    assert_eq!(code, "session_busy");
    let code = app.code("session.purge", purge(session, true));
    assert_eq!(code, "session_busy");
    let left = app.value("message.purge", purge(&aside[0], false));
    assert_eq!(ids(&left["copies"]), [id(&note)]);
    app.more("openai", json!({}));
    app.until("burst.finished");
    let left = app.value("message.purge", purge(&aside[0], true));
    assert_eq!(left["copies"], json!([]));
    assert_eq!(app.lines(&there)[0], "system: purged");
}

/// Deleting what stands for a whole thread takes it out of the line it came
/// to. The thread has its messages, and the answer says so.
#[test]
fn merge_purge_of_a_whole_thread() {
    let engine = start();
    let mut app = Follower::enter(&engine);
    let (room, said) = app.started(&["ana"]);
    let session = room.session.as_str();
    let text = Canary::new();
    let thread = app.fork(session, None, &said[1]);
    let aside = app.talk(session, Some(&thread), &text.0, &["Yes."]);
    let merged = app.merge(&thread, json!({"mode": "full"})).expect("merges");
    let message = id(&merged["message"]);
    let later = app.fork(session, None, &message);
    let before = app.view(session, Some(&later));
    assert!(before.concat().contains(&text.0));

    let left = app.value("message.purge", json!({"id": message}));
    let is_left = json!([{"kind": "thread", "id": thread, "session_id": session}]);
    assert_eq!(left["copies"], is_left);
    for line in [None, Some(&*later)] {
        let seen = app.view(session, line);
        assert_eq!(seen.len(), before.len());
        assert_eq!(seen[..2], before[..2]);
        assert!(seen[2].contains(GONE) && !seen.concat().contains(&text.0));
    }
    assert_eq!(app.lines(session)[2], "system: purged");
    assert_eq!(
        app.lines_in(session, &thread)[0],
        format!("user: {}", text.0)
    );
    for message in &aside {
        app.value("message.purge", json!({"id": message}));
    }
    let left = app.value("message.purge", json!({"id": message}));
    assert_eq!(left["copies"], json!([]));
    assert_eq!(files_with(&engine.data_dir(), &[&text]), [""; 0]);
}

/// Instructions of a coding run that started from what came back.
#[test]
fn merge_purge_lists_briefs() {
    let engine = start();
    let mut app = Follower::enter(&engine);
    let trail = leave_a_trail(&mut app);
    let branch = json!({
        "session": trail.other, "from": trail.copies[1], "text": "Build", "brief": "Build it",
    });
    let run = app.call("test.branch", branch)["run"].clone();
    for copies in [false, true] {
        let params = json!({"id": trail.said, "copies": copies});
        let left = app.value("message.purge", params);
        let last = left["copies"].as_array().expect("a list").last();
        assert_eq!(
            last.expect("a copy"),
            &json!({"kind": "brief", "id": run, "session_id": trail.other})
        );
    }
}
