//! When the context meter says that a number was counted, when that it is an
//! estimate, and that it changes with what an agent has to read.

mod chat;
mod common;
mod context_meter;
mod delivery;
mod workspace;

use chat::{MODEL, Talk, crash_and_restart, start};
use context_meter::{SMALL, counted, exchange, meter, number, reading, uncounted};
use delivery::Follower;
use serde_json::{Value, json};
use workspace::{App, id};

/// What a reading goes by: `counted`, `from a count` or `estimate`, and whether
/// the provider counted the last reply.
fn basis(reading: &Value) -> (&'static str, Option<bool>) {
    let basis = match (reading["basis"].as_str(), &reading["count"]) {
        (Some("counted"), Value::Object(_)) => "counted",
        (Some("estimate"), Value::Object(_)) => "from a count",
        (Some("estimate"), Value::Null) => "estimate",
        _ => panic!("{reading}"),
    };
    (basis, reading["last_reply"]["counted"].as_bool())
}

#[test]
fn context_updates() {
    let engine = start();
    let mut app = Follower::enter(&engine);
    let room = app.room(&["ana", "ben"]);
    let session = room.session.as_str();
    let [ana, ben] = room.agents.clone().try_into().expect("two");
    app.no_limits();
    let made = json!({"project_id": room.project, "agents": [ana]});
    let alone = id(&app.value("session.create", made));
    app.subscribe(0);
    let before = number(&reading(&mut app, &alone, &ana)["tokens"]);

    // A message, its reply, and an agent who joins: each is told as an event
    // first, and is in the next answer.
    app.script("openai", json!([{"text": ["Well"], "open": true}]));
    let words = "What should I plant? ".repeat(30);
    app.say(&alone, &words);
    let started = app.until("turn.started");
    assert_eq!(started["data"]["session_id"], json!(alone));
    let asked = number(&reading(&mut app, &alone, &ana)["tokens"]);
    assert!(asked >= before + words.len() as u64 / 3);
    app.more("openai", json!({"text": ["."], "usage": {}}));
    app.until("burst.finished");
    let replied = number(&reading(&mut app, &alone, &ana)["tokens"]);
    assert!(replied > asked, "the reply is there to be read as well");

    let join = json!({"session_id": alone, "agent_id": ben});
    app.value("session.add_agent", join);
    app.until("session.agent_added");
    let both = meter(&mut app, &alone, None);
    assert_eq!(both.len(), 2);
    assert_eq!(both[1]["agent_id"], json!(ben));
    assert_eq!(basis(&both[1]), ("estimate", None));
    // Ben reads all of what was said before.
    let said = |reading: &Value| number(&reading["parts"]["conversation"]);
    assert!(said(&both[1]).abs_diff(said(&both[0])) <= 4);

    // Whoever is archived reads nothing any more, and neither does another
    // session change.
    app.value("agent.archive", json!({"id": ben}));
    app.until("agent.archived");
    assert_eq!(meter(&mut app, &alone, None).len(), 1);
    let untouched = number(&reading(&mut app, session, &ana)["tokens"]);
    assert_eq!(untouched, before);
}

/// One long story. After each step it says whose number it is.
#[test]
fn context_counted_or_estimate() {
    let engine = start();
    let mut app = Follower::enter(&engine);
    let room = app.room(&["ana", "ben"]);
    let session = room.session.as_str();
    let [ana, ben] = room.agents.clone().try_into().expect("two");
    app.no_limits();
    app.subscribe(0);
    // More than ten times as long as what an agent is told before it.
    let long = "Beans need sun, and the wall takes it. ".repeat(800);
    assert_eq!(basis(&reading(&mut app, session, &ana)), ("estimate", None));

    // The provider counts the prompt, and that is the number.
    exchange(&mut app, session, &long, json!([counted("Beans.", 2_500)]));
    let read = reading(&mut app, session, &ana);
    assert_eq!(basis(&read), ("counted", Some(true)));
    assert_eq!(read["tokens"], 2_500);
    let page = app.page(session);
    assert_eq!(read["count"]["at"], page["messages"][1]["created_at"]);
    assert_eq!(read["last_reply"]["at"], page["messages"][1]["created_at"]);
    // It says nothing about what the other one reads.
    assert_eq!(basis(&reading(&mut app, session, &ben)), ("estimate", None));

    // Somebody else speaks: it goes on from the count.
    exchange(
        &mut app,
        session,
        "@ben and you?",
        json!([counted("Peas.", 2_600)]),
    );
    let read = reading(&mut app, session, &ana);
    assert_eq!(basis(&read), ("from a count", Some(true)));
    assert!((2_501..2_540).contains(&number(&read["tokens"])), "{read}");
    assert_eq!(read["count"]["tokens"], 2_500);
    assert_eq!(
        basis(&reading(&mut app, session, &ben)),
        ("counted", Some(true))
    );

    // The other one gets another persona, and the number is no count any more.
    // With a conversation this long it is still about right.
    app.value(
        "agent.update",
        json!({"id": ben, "persona": "You like peas."}),
    );
    let read = reading(&mut app, session, &ben);
    assert_eq!(basis(&read), ("from a count", Some(true)));
    assert!((2_600..2_640).contains(&number(&read["tokens"])), "{read}");

    // A model of another name counts in another way, so nothing is left. Back
    // at the first one the text is what it was.
    app.value("agent.update", json!({"id": ana, "model": SMALL}));
    let read = reading(&mut app, session, &ana);
    assert_eq!(basis(&read), ("estimate", Some(true)));
    assert_eq!(read["model"], SMALL);
    app.value("agent.update", json!({"id": ana, "model": MODEL}));
    assert_eq!(
        basis(&reading(&mut app, session, &ana)),
        ("from a count", Some(true))
    );
    // A model of the same name from somebody else is another model.
    app.value("agent.update", json!({"id": ana, "provider": "anthropic"}));
    assert_eq!(
        basis(&reading(&mut app, session, &ana)),
        ("estimate", Some(true))
    );
    app.value("agent.update", json!({"id": ana, "provider": "openai"}));

    // The provider says nothing about the next one, and then refuses one.
    exchange(
        &mut app,
        session,
        "Which first?",
        json!([uncounted("Beans.")]),
    );
    let read = reading(&mut app, session, &ana);
    assert_eq!(basis(&read), ("from a count", Some(false)));
    exchange(
        &mut app,
        session,
        "Again?",
        json!([{"error": {"code": "auth"}}]),
    );
    let read = reading(&mut app, session, &ana);
    assert_eq!(
        basis(&read),
        ("from a count", Some(false)),
        "it took on none"
    );

    // It breaks off, after the prompt was counted.
    let mut broken = counted("Bea", 2_700);
    broken["error"] = json!({"code": "interrupted"});
    exchange(&mut app, session, "And now?", json!([broken]));
    let read = reading(&mut app, session, &ana);
    assert_eq!(basis(&read), ("counted", Some(true)));
    assert_eq!(read["tokens"], 2_700);

    // A thread begins with the same text, and what comes back is new.
    let page = app.page(session);
    let last = page["messages"].as_array().expect("a list").last();
    let last = id(last.expect("a message"));
    let thread = app.fork(session, None, &last);
    let there = &meter(&mut app, session, Some(&thread))[0];
    assert_eq!(basis(there), ("counted", Some(true)));
    assert_eq!(there["tokens"], 2_700);
    app.script("openai", json!([counted("Yes.", 2_800)]));
    app.say_in(session, &thread, "Only beans?");
    app.until("burst.finished");
    let there = &meter(&mut app, session, Some(&thread))[0];
    assert_eq!(
        (basis(there).0, &there["tokens"]),
        ("counted", &json!(2_800))
    );
    let here = reading(&mut app, session, &ana);
    assert_eq!(
        (basis(&here).0, &here["tokens"]),
        ("counted", &json!(2_700))
    );
    app.merge(&thread, json!({"mode": "recap", "text": "Only beans."}))
        .expect("merges");
    let read = reading(&mut app, session, &ana);
    assert_eq!(basis(&read), ("from a count", Some(true)));
    assert!(number(&read["parts"]["threads"]) > 0);

    // Deleted text was in that count.
    let first = page["messages"][0]["id"].clone();
    app.value("message.purge", json!({"id": first}));
    let read = reading(&mut app, session, &ana);
    assert_eq!(basis(&read), ("estimate", Some(true)));
    assert!(number(&read["tokens"]) < 1_000, "{read}");

    // The next reply is counted like any other.
    exchange(&mut app, session, "Well?", json!([counted("Good.", 650)]));
    let read = reading(&mut app, session, &ana);
    assert_eq!((basis(&read).0, &read["tokens"]), ("counted", &json!(650)));
}

/// Fingerprints of prompts are not kept, so after a restart nobody can say that
/// a count is of this very text. It is a good guess all the same, and both the
/// meter and the next request go by it.
#[test]
fn context_after_a_restart() {
    let engine = start();
    let mut app = Follower::enter(&engine);
    let room = app.room(&["ana@anthropic"]);
    let (session, ana) = (room.session.as_str(), room.agents[0].as_str());
    app.value("agent.update", json!({"id": ana, "model": SMALL}));
    app.no_limits();
    app.subscribe(0);
    // About 217,000 tokens by the length of the text, and 170,000 of 200,000 by
    // the provider.
    let long = "Beans need sun. ".repeat(6_200);
    for tokens in [30_000, 55_000, 80_000, 105_000, 130_000, 150_000, 170_000] {
        app.script("anthropic", json!([counted("Yes.", tokens)]));
        app.say(session, &long);
        app.until("burst.finished");
    }
    let before = reading(&mut app, session, ana);
    assert_eq!(
        (basis(&before).0, &before["tokens"]),
        ("counted", &json!(170_000))
    );

    let engine = crash_and_restart(engine);
    let mut app = Follower::enter(&engine);
    let after = reading(&mut app, session, ana);
    assert_eq!(basis(&after), ("from a count", Some(true)));
    assert_eq!(after["count"], before["count"]);
    assert!(
        (170_000..170_010).contains(&number(&after["tokens"])),
        "{after}"
    );

    // By the length of the text alone there would be no room for this one.
    let key = json!({"provider": "anthropic", "key": "fake-key"});
    app.call("secrets.set", key);
    let seq = app.page(session)["seq"].clone();
    app.subscribe(number(&seq));
    app.script("anthropic", json!([counted("Still here.", 170_020)]));
    app.say(session, "Is there room?");
    let started = app.until("turn.started");
    let tokens = number(&started["data"]["context_tokens"]);
    assert!((170_000..170_020).contains(&tokens), "{started}");
    assert_eq!(started["data"]["context_window"], 200_000);
    app.until("burst.finished");
    let lines = app.lines(session);
    assert_eq!(lines.last().expect("a line"), "agent: Still here.");
    let read = reading(&mut app, session, ana);
    assert_eq!(
        (basis(&read).0, &read["tokens"]),
        ("counted", &json!(170_020))
    );
}

/// What is set aside for a request is the most it can cost. A count from the
/// books may be of a text that has changed, so it has no say in that.
#[test]
fn context_restart_sets_as_much_aside() {
    let engine = start();
    let mut app = Follower::enter(&engine);
    let room = app.room(&["ana"]);
    let session = room.session.as_str();
    app.no_limits();
    app.subscribe(0);
    let long = "Beans need sun. ".repeat(1_000);
    exchange(&mut app, session, &long, json!([counted("Yes.", 4_000)]));
    let engine = crash_and_restart(engine);
    let mut app = Follower::enter(&engine);
    let read = reading(&mut app, session, &room.agents[0]);
    assert!((4_000..4_010).contains(&number(&read["tokens"])));

    app.call(
        "secrets.set",
        json!({"provider": "openai", "key": "fake-key"}),
    );
    // One token is one millionth of a dollar, and none is shorter than a byte.
    app.limits(json!(long.len()), json!("off"));
    app.script("openai", json!([{"text": ["No."]}]));
    let seq = app.page(session)["seq"].clone();
    app.subscribe(number(&seq));
    app.say(session, "Again?");
    let asked = app.until("burst.waiting");
    assert_eq!(asked["data"]["code"], "ask_to_continue", "{asked}");
}
