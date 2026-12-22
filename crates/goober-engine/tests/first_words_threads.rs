//! A thread without a title is known by its first words. They are read from the
//! message that has them, each time, for the app and for nobody else. Who is told
//! and who is not is in `services/first_words_tests.rs`.

mod chat;
mod common;
mod delivery;
mod search;
mod workspace;

use std::path::Path;

use chat::Talk;
use delivery::Follower;
use search::{files_with_letters, index, index_bytes, start};
use serde_json::{Value, json};
use workspace::{App, id};

/// How a thread began, for the app: the same by itself and in both lists.
fn first_words(app: &mut Follower, session: &str, thread: &str) -> Value {
    let one = app.value("thread.get", json!({"id": thread}));
    for method in ["thread.list", "thread.list_open"] {
        let all = app.call(method, json!({"session_id": session}));
        let mut all = all["items"].as_array().expect("a list").iter();
        assert_eq!(all.find(|it| id(it) == thread), Some(&one), "{method}");
    }
    one["first_words"].clone()
}

#[test]
fn first_words_of_a_thread() {
    let engine = start();
    let mut app = Follower::enter(&engine);
    let room = app.room(&["ana", "ben"]);
    let session = room.session.clone();
    app.no_limits();
    app.subscribe(0);
    app.replies(&["Algae."]);
    let asked = app.say(&session, "Why is the pond green?");
    app.until("burst.finished");

    // What it begins with is not said in it.
    let thread = app.fork(&session, None, &asked);
    let other = app.fork(&session, None, &asked);
    assert_eq!(first_words(&mut app, &session, &thread), Value::Null);

    // From the moment it is stored, on one line and without the agent that it is
    // for, whatever comes after it or is said in another line.
    app.script("openai", json!([{"text": ["Because"], "open": true}]));
    app.say_in(&session, &thread, "@ana, what do\n  the frogs say to that?");
    let words = json!("what do the frogs say to that?");
    assert_eq!(first_words(&mut app, &session, &thread), words);
    app.until_text("Because");
    app.say_in(&session, &thread, "And the fish?");
    app.replies(&["They like it."]);
    app.more("openai", json!({"text": [" they can."]}));
    app.until("burst.finished");
    app.until("burst.finished");
    assert_eq!(first_words(&mut app, &session, &thread), words);
    assert_eq!(first_words(&mut app, &session, &other), Value::Null);

    // As short as the name of anything, and it ends with a word.
    app.replies(&["Yes."]);
    let long = "Please write down everything that lives in the pond and around it, also at night";
    app.say_in(&session, &other, long);
    app.until("burst.finished");
    let short = first_words(&mut app, &session, &other);
    let short = short.as_str().expect("words");
    assert_eq!(
        short,
        "Please write down everything that lives in the pond and\u{2026}"
    );
    assert!(short.chars().count() <= 60);

    // A title takes their place and gives it back, and every answer about the
    // thread says what it is known by, also when it is over.
    let by_title = (json!({"text": "Frogs"}), Value::Null);
    let by_words = (Value::Null, words);
    let said = |value: &Value| (value["title"].clone(), value["first_words"].clone());
    let title = |title: &str| json!({"id": thread, "title": title});
    assert_eq!(said(&app.value("thread.rename", title("Frogs"))), by_title);
    assert_eq!(said(&app.value("thread.rename", title(""))), by_words);
    for method in ["thread.park", "thread.reopen"] {
        let value = app.value(method, json!({"id": thread}));
        assert_eq!(said(&value), by_words, "{method}");
    }
    let first = id(&app.page_in(&session, &thread)["messages"][0]);
    let nested = app.fork(&session, Some(&thread), &first);
    let preview = app.value("thread.merge.preview", json!({"id": thread}));
    assert_eq!(said(&preview["thread"]), by_words);
    let of_nested = app.value("thread.merge.preview", json!({"id": nested}));
    assert_eq!(said(&of_nested["into"]), by_words);
    let shown = app.value("search.preview", json!({"kind": "thread", "id": thread}));
    assert_eq!(said(&shown["thread"]), by_words);
    let discarded = app.value("thread.discard", json!({"id": thread}));
    assert_eq!(said(&discarded), by_words);
    let restored = app.value("thread.restore", json!({"id": thread}));
    assert_eq!(said(&restored["thread"]), by_words);
}

/// What an earlier version of the app would have left beside the database.
fn back_up(dir: &Path) {
    let copy = dir.join("goober.db.bak");
    index::raw(dir)
        .execute("VACUUM INTO ?1", [copy.to_str().expect("UTF-8")])
        .expect("copies");
}

/// Nothing keeps a copy of them, so they are gone with their message.
#[test]
fn first_words_of_a_thread_are_kept_nowhere() {
    let engine = start();
    let mut app = Follower::enter(&engine);
    let room = app.room(&["ana"]);
    let session = room.session.clone();
    app.no_limits();
    app.subscribe(0);
    let dir = engine.data_dir();
    app.replies(&["Algae.", "Yes.", "No."]);
    let base = app.say(&session, "Why is the pond green?");
    app.until("burst.finished");
    let thread = app.fork(&session, None, &base);
    let canary = index::Canary::new();
    let asked = app.say_in(&session, &thread, &canary.text);
    app.until("burst.finished");
    app.say_in(&session, &thread, "And the frogs?");
    app.until("burst.finished");
    // Looked at while it is there, which must not leave anything either.
    let began = first_words(&mut app, &session, &thread);
    let began = began.as_str().expect("words");
    assert!(canary.text.starts_with(began.trim_end_matches('\u{2026}')));

    // One copy, which is the message. Events have no text, and what a
    // notification says comes from them.
    let word = &canary.text[..6];
    let copies = format!("SELECT count(*) FROM content WHERE instr(body, '{word}')");
    assert_eq!(app.number(&copies), 1);
    let events = app.query("SELECT kind || payload FROM events").concat();
    let has_some = |event: &String| canary.pieces_in(event.as_bytes()) > 0;
    assert!(!events.iter().any(has_some));
    let of_thread = format!("SELECT count(*) FROM search_doc WHERE ref_id = '{thread}'");
    assert_eq!(app.number(&of_thread), 0);

    back_up(&dir);
    assert!(files_with_letters(&dir, &canary).len() >= 2);
    let purged = app.value("message.purge", json!({"id": asked}));
    assert_eq!(purged["finished"], json!(true));
    assert_eq!(files_with_letters(&dir, &canary), [""; 0]);
    assert_eq!(canary.pieces_in(&index_bytes(&dir)), 0);
    // What is left of the thread begins with something else.
    let left = first_words(&mut app, &session, &thread);
    assert_eq!(left, json!("And the frogs?"));
    app.value("session.purge", json!({"id": session}));
    assert_eq!(first_words(&mut app, &session, &thread), Value::Null);
    assert_eq!(canary.pieces_in(engine.log().as_bytes()), 0);
}
