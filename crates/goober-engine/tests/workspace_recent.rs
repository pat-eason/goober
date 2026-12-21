//! The sessions that somebody can go on with, for the home screen, and what one
//! without a title is known by.

mod chat;
mod common;
mod delivery;
mod workspace;

use chat::{Talk, start};
use delivery::Follower;
use serde_json::{Value, json};
use workspace::{App, Canary, id};

/// The ids and what goes on, as `session.recent` has them.
fn recent(app: &mut Follower) -> Vec<(String, Value)> {
    let sessions = app.value("session.recent", json!({}));
    let sessions = sessions.as_array().expect("a list").iter();
    sessions.map(|it| (id(it), it["doing"].clone())).collect()
}

/// How a session began, for the app: the same in the list and by itself.
fn first_words(app: &mut Follower, session: &str) -> Value {
    let one = app.value("session.get", json!({"id": session}));
    let all = app.call("session.list", json!({}));
    let mut all = all["items"].as_array().expect("a list").iter();
    assert_eq!(all.find(|it| id(it) == session), Some(&one));
    one["first_words"].clone()
}

#[test]
fn recent_sessions() {
    let engine = start();
    let mut app = Follower::enter(&engine);
    let room = app.room(&["ana"]);
    app.no_limits();
    let first = room.session.clone();
    let second = app.session(&room.project);
    let titled = id(&app.value(
        "session.create",
        json!({"project_id": room.project, "title": "Dig it"}),
    ));
    let quiet = json!("quiet");

    // Nothing was said yet, so the newest comes first.
    let expected: Vec<_> = [&titled, &second, &first]
        .map(|it| (it.clone(), quiet.clone()))
        .to_vec();
    assert_eq!(recent(&mut app), expected);

    // Whoever is talked to moves up.
    app.subscribe(0);
    app.script("openai", json!([{"text": ["Because"], "open": true}]));
    app.say(&first, "Why is the pond green?");
    app.until_text("Because");
    assert_eq!(recent(&mut app)[0], (first.clone(), json!("writing")));
    app.more("openai", json!({"text": [" of algae."]}));
    app.until("burst.finished");
    assert_eq!(recent(&mut app)[0], (first.clone(), quiet.clone()));

    // What is said in a thread counts as well.
    app.replies(&["Yes."]);
    app.say(&titled, "Is that so?");
    app.until("burst.finished");
    assert_eq!(recent(&mut app)[0], (titled.clone(), quiet));
    app.replies(&["No.", "Never."]);
    let base = app.say(&second, "Are there fish?");
    app.until("burst.finished");
    app.replies(&["None."]);
    app.say(&titled, "And here?");
    app.until("burst.finished");
    let thread = app.fork(&second, None, &base);
    app.replies(&["Not one."]);
    app.say_in(&second, &thread, "Really?");
    app.until("burst.finished");
    let order: Vec<_> = recent(&mut app).into_iter().map(|it| it.0).collect();
    assert_eq!(order, [&second, &titled, &first].map(Clone::clone));

    // The time is that of the last message.
    let all = app.value("session.recent", json!({}));
    let at = |it: usize| all[it]["last_at"].as_i64().expect("a time");
    assert!(at(0) >= at(1) && at(1) >= at(2) && at(2) > 0);
    let one = app.value("session.recent", json!({"limit": 1}));
    assert_eq!(one.as_array().map(Vec::len), Some(1));

    // The question before something expensive waits for the user.
    app.limits(json!(1), json!("off"));
    app.say(&first, "And the frogs?");
    app.until("burst.waiting");
    assert_eq!(recent(&mut app)[0], (first.clone(), json!("asking")));

    // A closed one is not to go on with, and neither is one that is hidden.
    app.value("session.close", json!({"id": second}));
    let left: Vec<_> = recent(&mut app).into_iter().map(|it| it.0).collect();
    assert_eq!(left, [&first, &titled].map(Clone::clone));
    let project = app.value("project.get", json!({"id": room.project}));
    app.value("channel.archive", json!({"id": project["channel_id"]}));
    assert_eq!(recent(&mut app), []);
    app.value("channel.restore", json!({"id": project["channel_id"]}));
    assert_eq!(recent(&mut app).len(), 2);
}

#[test]
fn a_session_without_a_title_is_known_by_how_it_began() {
    let engine = start();
    let mut app = Follower::enter(&engine);
    let room = app.room(&["ana", "ben"]);
    let session = room.session.clone();
    app.no_limits();
    app.subscribe(0);
    assert_eq!(first_words(&mut app, &session), Value::Null);

    // From the moment it is stored, whatever comes after it, waits behind it or
    // is said in a thread.
    app.script("openai", json!([{"text": ["Because"], "open": true}]));
    let asked = app.say(&session, "Why is\n  the pond green?");
    let words = json!("Why is the pond green?");
    assert_eq!(first_words(&mut app, &session), words);
    app.until_text("Because");
    app.say(&session, "And the frogs?");
    assert_eq!(first_words(&mut app, &session), words);
    app.replies(&["They like it.", "Not one."]);
    app.more("openai", json!({"text": [" of algae."]}));
    app.until("burst.finished");
    app.until("burst.finished");
    let thread = app.fork(&session, None, &asked);
    app.say_in(&session, &thread, "Really?");
    app.until("burst.finished");
    assert_eq!(first_words(&mut app, &session), words);

    // A title is enough, and every answer about it says what it is known by.
    let mut said = |method: &str, params: Value| {
        let value = app.value(method, params);
        (value["title"].clone(), value["first_words"].clone())
    };
    let by_title = (json!({"text": "Pond"}), Value::Null);
    let by_words = (Value::Null, words);
    let title = |title: &str| json!({"id": session, "title": title});
    assert_eq!(said("session.rename", title("Pond")), by_title);
    assert_eq!(said("session.rename", title("")), by_words);
    for method in ["session.close", "session.archive", "session.reopen"] {
        assert_eq!(said(method, json!({"id": session})), by_words, "{method}");
    }
    let cho = app.agent("cho");
    let joined = app.value(
        "session.add_agent",
        json!({"session_id": session, "agent_id": cho}),
    );
    assert_eq!(joined["session"]["first_words"], by_words.1);
}

/// They are read from the message each time, so nothing of them is left behind.
#[test]
fn first_words_are_gone_with_their_message() {
    let engine = start();
    let mut app = Follower::enter(&engine);
    let room = app.room(&["ana"]);
    app.no_limits();
    app.subscribe(0);
    app.replies(&["Yes.", "No."]);
    let word = Canary::new().0;
    let asked = app.say(&room.session, &word);
    app.until("burst.finished");
    app.say(&room.session, "And the frogs?");
    app.until("burst.finished");
    assert_eq!(first_words(&mut app, &room.session), json!(word));
    let events = app.query("SELECT kind || payload FROM events");
    assert!(!events.concat().iter().any(|event| event.contains(&word)));

    // Then what is left of the conversation begins with something else.
    app.value("message.purge", json!({"id": asked}));
    assert_eq!(
        first_words(&mut app, &room.session),
        json!("And the frogs?")
    );
    app.value("session.purge", json!({"id": room.session}));
    assert_eq!(first_words(&mut app, &room.session), Value::Null);
    assert!(!engine.log().contains(&word));
}

/// An outside tool can ask for a preview, which has sessions in it. Titles are
/// what it gets of them.
#[test]
fn a_preview_has_no_first_words() {
    let engine = start();
    let mut app = Follower::enter(&engine);
    let room = app.room(&["ana"]);
    app.no_limits();
    app.subscribe(0);
    app.replies(&["Yes.", "No."]);
    let word = Canary::new().0;
    let asked = app.say(&room.session, &word);
    app.until("burst.finished");
    assert_eq!(first_words(&mut app, &room.session), json!(word));
    let thread = app.fork(&room.session, None, &asked);
    for (kind, id) in [
        ("session", &room.session),
        ("message", &asked),
        ("thread", &thread),
        ("project", &room.project),
    ] {
        let shown = app.value("search.preview", json!({"kind": kind, "id": id}));
        let sessions = json!([shown["session"], shown["sessions"]]).to_string();
        assert!(sessions.contains(&room.session), "{kind}: {sessions}");
        assert!(!sessions.contains(&word), "{kind}: {sessions}");
    }
}
