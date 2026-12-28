//! What the user is still writing is there after a crash, and nowhere else.

mod chat;
mod common;
mod delivery;
mod workspace;

use std::process::Command;

use chat::{Talk, crash_and_restart};
use common::{Engine, temp_dir};
use delivery::Follower;
use goober_protocol::unsent::UnsentLimits;
use serde_json::{Value, json};
use workspace::{App, Canary, files_with, start_with};

fn all_logged() -> Engine {
    start_with(temp_dir(), |command: &mut Command| {
        command.env("GOOBER_LOG", "trace");
    })
}

fn keep(app: &mut Follower, name: &str, text: impl Into<Value>) -> bool {
    let kept = app.call("unsent.keep", json!({"name": name, "text": text.into()}));
    kept["kept"].as_bool().expect("says whether")
}

fn all(app: &mut Follower) -> Vec<(String, String)> {
    let items = app.call("unsent.list", json!({}))["items"].clone();
    let items: Vec<Value> = serde_json::from_value(items).expect("a list");
    let text = |it: &Value| it.as_str().expect("a text").to_owned();
    items
        .iter()
        .map(|it| (text(&it["name"]), text(&it["text"])))
        .collect()
}

#[test]
fn unsent_survives_a_crash() {
    let engine = all_logged();
    let mut app = Follower::enter(&engine);
    let room = app.room(&["ana"]);
    let text = "Before you go on:\n\u{202e}\u{0}\"what\" about \u{1f331}?";
    let name = format!("goober.draft/{}", room.session);
    assert!(keep(&mut app, &name, "Before"));
    assert!(keep(&mut app, &name, text));
    let before = app.number("SELECT coalesce(max(seq), 0) FROM events");

    let engine = crash_and_restart(engine);
    let mut app = Follower::enter(&engine);
    assert_eq!(all(&mut app), [(name.clone(), text.to_owned())]);
    assert!(keep(&mut app, &name, Value::Null));
    assert_eq!(all(&mut app), []);
    // Doing it again is fine.
    assert!(keep(&mut app, &name, Value::Null));
    // No event tells of any of it.
    let told = format!("SELECT count(*) FROM events WHERE seq > {before} AND actor = 'user'");
    assert_eq!(app.number(&told), 0);
}

/// All of it has to go into one answer, whatever is in it.
#[test]
fn unsent_fits_into_one_answer() {
    let engine = all_logged();
    let mut app = Follower::enter(&engine);
    // Six bytes each, and what stands around them.
    let long = "\u{1}".repeat((UnsentLimits::TEXT - 50) / 6);
    assert!(keep(&mut app, "goober.draft/A", long.as_str()));
    assert!(keep(&mut app, "goober.draft/B", "Short"));
    // The old one goes too: the user would take it for all that they wrote.
    assert!(!keep(
        &mut app,
        "goober.draft/B",
        format!("{long}{}", "x".repeat(50))
    ));
    assert_eq!(all(&mut app).len(), 1);

    assert!(keep(&mut app, "goober.draft/C", long.as_str()));
    assert!(keep(&mut app, "goober.draft/D", long.as_str()));
    assert!(keep(&mut app, "goober.draft/E", "Short"));
    assert!(!keep(&mut app, "goober.draft/E", long.as_str()));
    let names: Vec<_> = all(&mut app).into_iter().map(|(name, _)| name).collect();
    let full = ["goober.draft/A", "goober.draft/C", "goober.draft/D"];
    assert_eq!(names, full);
    assert!(keep(&mut app, "goober.draft/D", Value::Null));

    let longest = "a".repeat(UnsentLimits::NAME);
    assert!(keep(&mut app, &longest, "x"));
    let too_long = format!("{longest}a");
    for bad in ["", "a b", "a_b", "a'", "\u{e4}", &too_long] {
        let refused = app.code("unsent.keep", json!({"name": bad, "text": "x"}));
        assert_eq!(refused, "bad_params", "{bad:?}");
    }
}

#[test]
fn unsent_is_in_no_log_and_goes_with_its_session() {
    let engine = all_logged();
    let mut app = Follower::enter(&engine);
    let room = app.room(&["ana"]);
    let (of_it, from_it) = (Canary::new(), Canary::new());
    app.no_limits();
    app.replies(&["Yes."]);
    app.subscribe(0);
    let said = app.say(&room.session, "Shall we?");
    app.until("burst.finished");
    keep(
        &mut app,
        &format!("goober.draft/{}", room.session),
        of_it.0.as_str(),
    );
    let brief = json!({"from": {"message": said}, "text": from_it.0}).to_string();
    keep(&mut app, "goober.brief/01ARZ3NDEKTSV4RRFFQ69G5FAV", brief);
    keep(
        &mut app,
        "goober.draft/01ARZ3NDEKTSV4RRFFQ69G5FAV",
        "Another one",
    );
    let bad = json!({"name": format!("{} ", of_it.0), "text": "x"});
    assert_eq!(app.code("unsent.keep", bad), "bad_params");
    for canary in [&of_it, &from_it] {
        assert!(!canary.is_in(engine.log().as_bytes()), "it is in the log");
        assert!(!files_with(&engine.data_dir(), &[canary]).is_empty());
    }

    // The text that was begun with a message goes with that one, and what was to be
    // said in the session goes with that.
    app.value("message.purge", json!({"id": said}));
    assert_eq!(all(&mut app).len(), 2);
    assert_eq!(files_with(&engine.data_dir(), &[&from_it]), [""; 0]);
    app.value("session.purge", json!({"id": room.session}));
    let left = all(&mut app);
    assert_eq!(left.len(), 1);
    assert_eq!(left[0].1, "Another one");
    assert_eq!(files_with(&engine.data_dir(), &[&of_it]), [""; 0]);
}
