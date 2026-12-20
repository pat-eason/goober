//! A message that the app sends with an id of its own is stored once: when it is
//! sent twice, when the answer was lost, at the same moment on two connections,
//! across a crash, and while the engine stops. It is answered and paid for once.

mod chat;
mod common;
mod delivery;
mod workspace;

use chat::{REPLY_COST, Talk, crash_and_restart, start, start_in};
use delivery::Follower;
use serde_json::{Value, json};
use workspace::{App, id};

fn send(session: &str, text: &str, client: &str) -> Value {
    json!({"session_id": session, "text": text, "client_id": client})
}

/// How many messages of the user's the session has with this id.
fn stored(app: &mut Follower, session: &str, client: &str) -> u64 {
    app.number(&format!(
        "SELECT count(*) FROM message WHERE session_id = '{session}' AND client_id = '{client}'"
    ))
}

/// Follow the events that come after those there are, and not those of the
/// engine before.
fn from_now(app: &mut Follower) {
    let last = app.number("SELECT coalesce(max(seq), 0) FROM events");
    app.subscribe(last);
}

/// What the replies in a session cost, as the books have it.
fn spent(app: &mut Follower, session: &str) -> u64 {
    app.number(&format!(
        "SELECT coalesce(sum(cost_micro_usd), 0) FROM usage_event WHERE session_id = '{session}'"
    ))
}

#[test]
fn send_idempotent() {
    let engine = start();
    let mut app = Follower::enter(&engine);
    let room = app.room(&["ana"]);
    app.no_limits();
    app.subscribe(0);
    app.replies(&["Hello to you."]);
    let client = "3f1c2a9e-8b7d-4c6e-9a1b-0d2e3f4a5b6c";
    let first = app.value(
        "session.send_message",
        send(&room.session, "Hello.", client),
    );
    app.until("burst.finished");

    // Sent again: the same message as it is now, nothing new stored, nobody asked
    // again and nothing paid again.
    app.replies(&["This must not be said."]);
    let again = app.value(
        "session.send_message",
        send(&room.session, "Hello.", client),
    );
    assert_eq!(id(&again), id(&first));
    assert_eq!(again["state"], "complete");
    assert_eq!(
        again["place"],
        app.value("message.get", json!({"id": id(&first)}))["place"]
    );
    assert_eq!(stored(&mut app, &room.session, client), 1);
    assert_eq!(
        app.lines(&room.session),
        ["user: Hello.", "agent: Hello to you."]
    );
    assert_eq!(app.requests("openai").len(), 1);
    assert_eq!(spent(&mut app, &room.session), REPLY_COST);

    // Another text, or another line, with the same id is a mistake of the
    // client's, and nothing is stored for it.
    let other = send(&room.session, "Something else.", client);
    assert_eq!(app.code("session.send_message", other), "client_id_reused");
    let thread = app.fork(&room.session, None, &id(&first));
    let mut elsewhere = send(&room.session, "Hello.", client);
    elsewhere["thread_id"] = json!(thread);
    assert_eq!(
        app.code("session.send_message", elsewhere),
        "client_id_reused"
    );

    // An id names a message in one session. In another one it is another.
    let session = app.session(&room.project);
    app.replies(&["Hi."]);
    let there = app.value("session.send_message", send(&session, "Hello.", client));
    assert_ne!(id(&there), id(&first));
    app.until("burst.finished");

    // What is not an id is refused, and stores nothing.
    for wrong in [
        String::new(),
        "a b".to_owned(),
        "a_b".to_owned(),
        "é".to_owned(),
        "x".repeat(65),
        // Looks like the hash of a text, which the log takes from nobody.
        "0123456789abcdef".repeat(2),
    ] {
        let code = app.code("session.send_message", send(&room.session, "Hi.", &wrong));
        assert_eq!(code, "client_id_invalid", "{wrong:?}");
    }
    let longest = "x".repeat(64);
    app.replies(&["Yes."]);
    app.value(
        "session.send_message",
        send(&room.session, "Longest.", &longest),
    );
    app.until("burst.finished");

    // Without an id nothing changed: the same text twice is two messages.
    app.replies(&["One.", "Two."]);
    let plain = json!({"session_id": room.session, "text": "Twice."});
    let one = app.value("session.send_message", plain.clone());
    app.until("burst.finished");
    let two = app.value("session.send_message", plain);
    app.until("burst.finished");
    assert_ne!(id(&one), id(&two));
    let twice = "SELECT count(*) FROM message AS m JOIN content AS c ON c.id = m.body_content_id
                 WHERE c.body = 'Twice.' AND m.client_id IS NULL";
    assert_eq!(app.number(twice), 2);

    // A closed session still knows what it was sent.
    app.value("session.close", json!({"id": room.session}));
    let closed = app.value(
        "session.send_message",
        send(&room.session, "Hello.", client),
    );
    assert_eq!(id(&closed), id(&first));
    assert_eq!(
        app.code(
            "session.send_message",
            send(&room.session, "New.", "fresh-id")
        ),
        "session_closed"
    );

    // A message that was purged since is still the one for its id.
    app.value("session.reopen", json!({"id": room.session}));
    app.value("message.purge", json!({"id": id(&first)}));
    let purged = app.value(
        "session.send_message",
        send(&room.session, "Hello.", client),
    );
    assert_eq!(id(&purged), id(&first));
    assert_eq!(purged["body"], "purged");
    assert_eq!(stored(&mut app, &room.session, client), 1);

    // The ids come back from the log with everything else.
    assert_eq!(app.call("test.rebuild", json!({})), true);
    assert_eq!(stored(&mut app, &room.session, client), 1);
}

/// The answer never came: the connection was gone first. Sent again on a new
/// one, it is the message that was stored then.
#[test]
fn send_idempotent_after_a_lost_answer() {
    let engine = start();
    let mut app = Follower::enter(&engine);
    let room = app.room(&["ana"]);
    app.no_limits();
    app.subscribe(0);
    app.replies(&["Got it."]);
    let client = "lost-answer-1";
    {
        let mut gone = engine.enter();
        let request = json!({
            "id": 1, "method": "session.send_message",
            "params": send(&room.session, "Are you there?", client),
        });
        gone.send(&request);
        // Dropped here, before anything was read.
    }
    app.until("burst.finished");
    let again = app.value(
        "session.send_message",
        send(&room.session, "Are you there?", client),
    );
    assert_eq!(again["state"], "complete");
    assert_eq!(stored(&mut app, &room.session, client), 1);
    assert_eq!(
        app.lines(&room.session),
        ["user: Are you there?", "agent: Got it."]
    );
    assert_eq!(app.requests("openai").len(), 1);
    assert_eq!(spent(&mut app, &room.session), REPLY_COST);
}

/// Three connections send the same id at the same moment. All are told of the
/// same message, and one reply is written and paid for.
#[test]
fn send_idempotent_at_once() {
    let engine = start();
    let mut app = Follower::enter(&engine);
    let mut other = Follower::enter(&engine);
    let mut third = Follower::enter(&engine);
    let room = app.room(&["ana"]);
    app.no_limits();
    app.subscribe(0);
    let rounds = 12;
    for round in 0..rounds {
        app.replies(&["Once."]);
        let client = format!("at-once-{round}");
        let text = format!("Round {round}.");
        let params = send(&room.session, &text, &client);
        // All three are on their way before any is answered. Answers on one
        // connection can come in any order, so each has its own.
        let a = app.send("session.send_message", params.clone());
        let b = other.send("session.send_message", params.clone());
        let c = third.send("session.send_message", params);
        let answers = [app.answer(a), other.answer(b), third.answer(c)];
        let ids: Vec<_> = answers
            .iter()
            .map(|answer| id(&answer["result"]["value"]))
            .collect();
        assert!(ids.iter().all(|it| *it == ids[0]), "{answers:?}");
        app.until("burst.finished");
        assert_eq!(stored(&mut app, &room.session, &client), 1);
    }
    assert_eq!(app.requests("openai").len(), rounds);
    assert_eq!(spent(&mut app, &room.session), REPLY_COST * rounds as u64);
    let users = "SELECT count(*) FROM message WHERE author = 'user'";
    assert_eq!(app.number(users), rounds as u64);
}

/// A crash between the message and the answer, and a new engine. The message is
/// still the one, and nothing is asked or paid for again.
#[test]
fn send_idempotent_after_a_restart() {
    let engine = start();
    let mut app = Follower::enter(&engine);
    let room = app.room(&["ana"]);
    app.no_limits();
    app.subscribe(0);
    app.replies(&["Before the crash."]);
    let client = "before-the-crash";
    let first = app.value(
        "session.send_message",
        send(&room.session, "Hello.", client),
    );
    app.until("burst.finished");
    drop(app);

    let engine = crash_and_restart(engine);
    let mut app = Follower::enter(&engine);
    app.run(
        "secrets.set",
        json!({"provider": "openai", "key": "fake-key"}),
    );
    from_now(&mut app);
    let again = app.value(
        "session.send_message",
        send(&room.session, "Hello.", client),
    );
    assert_eq!(id(&again), id(&first));
    assert_eq!(stored(&mut app, &room.session, client), 1);
    assert_eq!(spent(&mut app, &room.session), REPLY_COST);
    // Had it started a turn, the next message would come after that one and
    // the first reply here would be for it.
    app.replies(&["After."]);
    app.say(&room.session, "And now?");
    app.until("burst.finished");
    assert_eq!(
        app.lines(&room.session),
        [
            "user: Hello.",
            "agent: Before the crash.",
            "user: And now?",
            "agent: After."
        ]
    );
    assert_eq!(app.requests("openai").len(), 1);
    assert_eq!(spent(&mut app, &room.session), 2 * REPLY_COST);
}

/// Sent while the engine stops, and the answer never comes. Whatever the engine
/// had stored is the message after the next start, and the engine sends nothing
/// on its own then: one that only waits goes when the user says so.
#[test]
fn send_idempotent_while_stopping() {
    let engine = start();
    let mut app = Follower::enter(&engine);
    let room = app.room(&["ana"]);
    app.no_limits();
    let client = "while-stopping";
    // The reply never ends, so the message is not done when the engine stops.
    app.script("openai", json!([{"text": ["Wait"], "open": true}]));
    app.send(
        "session.send_message",
        send(&room.session, "Stop now.", client),
    );
    engine.signal(nix::sys::signal::Signal::SIGTERM);
    drop(app);
    let (_, dir) = engine.wait();

    let engine = start_in(dir);
    let mut app = Follower::enter(&engine);
    // Keys of these engines are kept in memory, and went with the last one.
    app.run(
        "secrets.set",
        json!({"provider": "openai", "key": "fake-key"}),
    );
    from_now(&mut app);
    let had = app.number(&format!(
        "SELECT count(*) FROM message WHERE client_id = '{client}'"
    ));
    assert!(had <= 1);
    eprintln!("stored before the engine stopped: {had}");
    app.replies(&["After the start."]);
    let again = app.value(
        "session.send_message",
        send(&room.session, "Stop now.", client),
    );
    assert_eq!(stored(&mut app, &room.session, client), 1);
    match had {
        // It was stored, and is not sent again by the engine or by this.
        1 => {
            assert_ne!(again["state"], "streaming");
            assert_eq!(app.requests("openai").len(), 0);
            let replies = "SELECT count(*) FROM message WHERE author = 'agent'";
            assert!(app.number(replies) <= 1);
        }
        // It never was: now it is, once, and has its turn.
        _ => {
            app.until("burst.finished");
            assert_eq!(app.requests("openai").len(), 1);
        }
    }
    let once_more = app.value(
        "session.send_message",
        send(&room.session, "Stop now.", client),
    );
    assert_eq!(id(&once_more), id(&again));
    assert_eq!(stored(&mut app, &room.session, client), 1);
    // Every request that went out for it is in the books once.
    let calls = "SELECT count(*) FROM usage_event";
    assert!(app.number(calls) <= 1);
}

/// A message that waited behind a reply when the engine crashed waits after
/// the next start. Sent again, it is told of, and still waits for the user.
#[test]
fn send_idempotent_leaves_waiting_alone() {
    let engine = start();
    let mut app = Follower::enter(&engine);
    let room = app.room(&["ana"]);
    app.no_limits();
    app.subscribe(0);
    app.script("openai", json!([{"text": ["Still writing"], "open": true}]));
    app.say(&room.session, "First.");
    app.until_text("Still writing");
    let client = "behind-a-reply";
    let waiting = app.value(
        "session.send_message",
        send(&room.session, "Second.", client),
    );
    assert_eq!(waiting["state"], "queued");
    drop(app);

    let engine = crash_and_restart(engine);
    let mut app = Follower::enter(&engine);
    app.run(
        "secrets.set",
        json!({"provider": "openai", "key": "fake-key"}),
    );
    from_now(&mut app);
    app.replies(&["Must wait for the user."]);
    let again = app.value(
        "session.send_message",
        send(&room.session, "Second.", client),
    );
    assert_eq!(id(&again), id(&waiting));
    assert_eq!(again["state"], "queued");
    // A turn that it began would show by now. On a slow machine this can only
    // miss one, never see one that is not there.
    std::thread::sleep(std::time::Duration::from_millis(500));
    let page = app.page(&room.session);
    assert_eq!(page["waiting"][0]["id"], json!(id(&waiting)));
    assert_eq!(page["burst"], Value::Null);
    assert_eq!(app.requests("openai").len(), 0);

    // The user decides, and it has its turn once.
    app.run("session.send_waiting", json!({"id": room.session}));
    app.until("burst.finished");
    assert_eq!(app.requests("openai").len(), 1);
    assert_eq!(stored(&mut app, &room.session, client), 1);
}
