//! The sessions that somebody can go on with, for the home screen.

mod chat;
mod common;
mod delivery;
mod workspace;

use chat::{Talk, start};
use delivery::Follower;
use serde_json::{Value, json};
use workspace::{App, Canary, id};

/// The ids, what goes on and the first words of `session.recent`.
fn recent(app: &mut Follower) -> Vec<(String, Value, Value)> {
    let sessions = app.value("session.recent", json!({}));
    let sessions = sessions.as_array().expect("a list").iter();
    sessions
        .map(|it| (id(it), it["doing"].clone(), it["first_words"].clone()))
        .collect()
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
    let (quiet, none) = (json!("quiet"), Value::Null);

    // Nothing was said yet, so the newest comes first.
    let expected: Vec<_> = [&titled, &second, &first]
        .map(|it| (it.clone(), quiet.clone(), none.clone()))
        .to_vec();
    assert_eq!(recent(&mut app), expected);

    // Whoever is talked to moves up, and is known by how that began.
    app.subscribe(0);
    app.script("openai", json!([{"text": ["Because"], "open": true}]));
    app.say(&first, "Why is\n  the pond green?");
    app.until_text("Because");
    let words = json!("Why is the pond green?");
    assert_eq!(
        recent(&mut app)[0],
        (first.clone(), json!("writing"), words.clone())
    );
    app.more("openai", json!({"text": [" of algae."]}));
    app.until("burst.finished");
    assert_eq!(
        recent(&mut app)[0],
        (first.clone(), quiet.clone(), words.clone())
    );

    // A title is enough, and what is said in a thread counts as well.
    app.replies(&["Yes."]);
    app.say(&titled, "Is that so?");
    app.until("burst.finished");
    assert_eq!(
        recent(&mut app)[0],
        (titled.clone(), quiet.clone(), none.clone())
    );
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
    assert_eq!(recent(&mut app)[0], (first.clone(), json!("asking"), words));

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

/// They are read from the message each time, so nothing of them is left behind.
#[test]
fn recent_words_are_gone_with_their_message() {
    let engine = start();
    let mut app = Follower::enter(&engine);
    let room = app.room(&["ana"]);
    app.no_limits();
    app.subscribe(0);
    app.replies(&["Yes."]);
    let word = Canary::new().0;
    let asked = app.say(&room.session, &word);
    app.until("burst.finished");
    assert_eq!(recent(&mut app)[0].2, json!(word));
    let events = app.query("SELECT kind || payload FROM events");
    assert!(!events.concat().iter().any(|event| event.contains(&word)));

    app.value("message.purge", json!({"id": asked}));
    assert_eq!(recent(&mut app)[0].2, Value::Null);
    assert!(!engine.log().contains(&word));
}
