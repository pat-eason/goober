//! How the writing of a brief ends when it does not end well, and what the other
//! windows hear of it.

mod chat;
mod common;
mod delivery;
mod drafts;
mod workspace;

use chat::{REPLY_COST, Room, Talk, start};
use delivery::Follower;
use drafts::{ask, begun, click, draft, from, look, offer, stop, until_asked};
use serde_json::{Value, json};
use workspace::App;

const BRIEF: &str = "Goal\nThe beans get water when nobody is there.";

fn drafting(from: &Value, running: Value) -> Value {
    json!({
        "session_id": from["session_id"], "thread_id": from["thread_id"], "running": running,
    })
}

/// Somebody stops it, in whatever window. What it had written is given to nobody,
/// and what it has cost is said.
#[test]
fn handoff_draft_stops() {
    let engine = start();
    let mut app = Follower::enter(&engine);
    let mut other = Follower::enter(&engine);
    let (
        Room {
            session, agents, ..
        },
        said,
    ) = app.started(&["ana"]);
    let thread = app.fork(&session, None, &said[1]);
    let (here, there) = (from(&session, None), from(&session, Some(&thread)));

    let shown = offer(&mut app, &here);
    app.script("openai", json!([{"text": ["Goal\nThe be"], "open": true}]));
    let asked = other.send("handoff.draft", click(&here, &shown));
    let told = app.until("handoff.drafting")["payload"].take();
    let running = json!({
        "id": told["running"]["id"], "agent_id": agents[0], "provider": "openai",
        "shown_micro_usd": shown["micro_usd"], "on_plan": false, "on_credits": false,
    });
    assert_eq!(told, drafting(&here, running.clone()));
    until_asked(&mut app, "openai", 1);
    let now = look(&mut app, &here);
    assert_eq!((&now["running"], &now["offer"]), (&running, &shown));
    // One at a time of a conversation, whoever asks. Another one is another one.
    assert_eq!(
        app.code("handoff.draft", click(&here, &shown)),
        "draft_running"
    );
    assert_eq!(look(&mut app, &there)["running"], Value::Null);
    draft(&mut app, &there, BRIEF);
    let its = app.until("handoff.drafting")["payload"].take();
    assert_eq!(its["thread_id"], thread);
    let over = app.until("handoff.drafting");
    assert_eq!(over["payload"], drafting(&there, Value::Null));
    // That one is over, and to stop it is no fault of anybody's.
    assert_ne!(its["running"]["id"], running["id"]);
    stop(&mut app, &its["running"]);
    assert_eq!(look(&mut app, &here)["running"], running);

    stop(&mut app, &running);
    let done = other.answer(asked)["result"]["value"].clone();
    assert_eq!(
        (&done["outcome"], &done["why"], &done["problem"]),
        (&json!("unfinished"), &json!("stopped"), &Value::Null)
    );
    assert!(!done.to_string().contains("The be"), "{done}");
    // The provider has not said how much it was, so it counts as the most that it can
    // have been.
    let most = json!({"micro_usd": shown["micro_usd"], "basis": "estimated"});
    assert_eq!(done["cost"], most);
    let books = app.query(
        "SELECT cost_micro_usd FROM usage_event WHERE purpose = 'brief' ORDER BY cost_micro_usd",
    );
    let costs = [REPLY_COST.to_string(), shown["micro_usd"].to_string()];
    assert_eq!(books.concat(), costs);
    let over = app.until("handoff.drafting");
    assert_eq!(over["payload"], drafting(&here, Value::Null));

    // And then it can be written again.
    assert_eq!(look(&mut app, &here)["running"], Value::Null);
    draft(&mut app, &here, BRIEF);
}

/// It can be stopped from the first moment on, also when nothing has been sent.
#[test]
fn handoff_draft_stops_at_once() {
    let engine = start();
    let mut app = Follower::enter(&engine);
    let mut other = Follower::enter(&engine);
    let (room, _) = app.started(&["ana"]);
    let here = from(&room.session, None);
    let shown = offer(&mut app, &here);
    for _ in 0..12 {
        let sent = app.requests("openai").len();
        app.script("openai", json!([{"text": ["Goal"], "open": true}]));
        let asked = other.send("handoff.draft", click(&here, &shown));
        let running = begun(&mut app);
        stop(&mut app, &running);
        let done = other.answer(asked)["result"]["value"].clone();
        assert_eq!(
            (&done["outcome"], &done["why"], &done["agent_id"]),
            (&json!("unfinished"), &json!("stopped"), &shown["agent_id"])
        );
        app.until("handoff.drafting");
        // Both happen. The reply that was meant for it is for the next one then.
        if app.requests("openai").len() == sent {
            assert_eq!(done["cost"], Value::Null, "it was free");
        }
    }
}

/// A stop can come too late: the draft that it is for is over, and another window has
/// begun the next one. That one is paid for as well, and it goes on.
#[test]
fn handoff_draft_stops_the_one_that_is_meant() {
    let engine = start();
    let mut app = Follower::enter(&engine);
    let mut other = Follower::enter(&engine);
    let (room, _) = app.started(&["ana"]);
    let here = from(&room.session, None);
    let shown = offer(&mut app, &here);
    draft(&mut app, &here, BRIEF);
    let first = begun(&mut app);
    app.script("openai", json!([{"text": ["Goal\n"], "open": true}]));
    let asked = other.send("handoff.draft", click(&here, &shown));
    let second = begun(&mut app);
    until_asked(&mut app, "openai", 2);
    for late in [&first, &json!({"id": ""}), &json!({"id": room.session})] {
        stop(&mut app, late);
        assert_eq!(look(&mut app, &here)["running"], second);
    }
    app.more("openai", json!({"text": ["Water."]}));
    let done = other.answer(asked)["result"]["value"].clone();
    assert_eq!(done["text"], "Goal\nWater.");
}

/// What the brief is for can't be built any more, so nobody goes on paying for it. It
/// ends as if somebody had stopped it.
#[test]
fn handoff_draft_ends_with_what_it_is_for() {
    let engine = start();
    let mut app = Follower::enter(&engine);
    let mut other = Follower::enter(&engine);
    let (room, said) = app.started(&["ana"]);
    let thread = app.fork(&room.session, None, &said[1]);
    let there = from(&room.session, Some(&thread));
    let shown = offer(&mut app, &there);
    for (closes, id, opens) in [
        ("thread.park", &thread, "thread.reopen"),
        ("session.close", &room.session, "session.reopen"),
        ("project.close", &room.project, "project.reopen"),
    ] {
        let sent = app.requests("openai").len();
        app.script("openai", json!([{"text": ["Goal"], "open": true}]));
        let asked = other.send("handoff.draft", click(&there, &shown));
        until_asked(&mut app, "openai", sent);
        // Something else that happens meanwhile is no reason.
        app.value("profile.update", json!({"about": closes}));
        assert!(look(&mut app, &there)["running"].is_object());
        app.value(closes, json!({"id": id}));
        let done = other.answer(asked)["result"]["value"].clone();
        assert_eq!(
            (&done["outcome"], &done["why"], &done["cost"]["basis"]),
            (&json!("unfinished"), &json!("stopped"), &json!("estimated")),
            "{closes}"
        );
        app.value(opens, json!({"id": id}));
        assert_eq!(look(&mut app, &there)["running"], Value::Null);
    }
}

/// Whatever else can happen to it. There is no half brief: what is missing could be
/// what must not be done.
#[test]
fn handoff_draft_unfinished() {
    let engine = start();
    let mut app = Follower::enter(&engine);
    let (room, _) = app.started(&["ana"]);
    let here = from(&room.session, None);
    let half = "Goal\nThe beans get";
    let failed = |code: &str| json!({"code": code, "status": 503});
    for (reply, why, problem) in [
        (
            json!({"text": [half], "stop": "max_tokens"}),
            "too_long",
            Value::Null,
        ),
        (
            json!({"text": [half], "stop": "context_window"}),
            "too_long",
            Value::Null,
        ),
        (
            json!({"text": [half], "stop": "refusal"}),
            "declined",
            Value::Null,
        ),
        (json!({"text": []}), "empty", Value::Null),
        (
            json!({"text": [half], "error": failed("interrupted")}),
            "failed",
            json!("interrupted"),
        ),
        (
            json!({"error": failed("overloaded")}),
            "failed",
            json!("overloaded"),
        ),
        (json!({"error": failed("auth")}), "failed", json!("auth")),
    ] {
        app.script("openai", json!([reply]));
        let done = ask(&mut app, &here);
        assert_eq!(done["outcome"], "unfinished", "{reply}");
        assert_eq!(done["why"], why, "{reply}");
        assert_eq!(done["problem"]["code"], problem, "{reply}");
        assert_eq!(done["agent_id"], *room.agents[0]);
        assert!(done.get("text").is_none() && !done.to_string().contains("beans"));
        // Only what the provider has refused was free.
        let refused = ["auth", "overloaded"]
            .map(|it| json!(it))
            .contains(&problem);
        assert_eq!(done["cost"]["micro_usd"].is_u64(), !refused, "{done}");
        assert_eq!(done["cost"].is_null(), refused, "{done}");
    }
    // Nobody hears of any of it in the conversation.
    assert_eq!(app.lines(&room.session).len(), 2);
    let done = draft(&mut app, &here, BRIEF);
    assert_eq!(done["cost"]["micro_usd"], REPLY_COST);
}

/// The window that has asked goes away. The next one is told that a brief is being
/// written, and can stop it.
#[test]
fn handoff_draft_of_a_window_that_is_gone() {
    let engine = start();
    let mut app = Follower::enter(&engine);
    let mut other = Follower::enter(&engine);
    let (room, _) = app.started(&["ana"]);
    let here = from(&room.session, None);
    let shown = offer(&mut app, &here);
    app.script("openai", json!([{"text": ["Goal"], "open": true}]));
    other.send("handoff.draft", click(&here, &shown));
    app.until("handoff.drafting");
    until_asked(&mut app, "openai", 1);
    drop(other);
    let mut next = Follower::enter(&engine);
    let running = look(&mut next, &here)["running"].clone();
    assert_eq!(running["agent_id"], shown["agent_id"]);
    stop(&mut next, &running);
    let over = app.until("handoff.drafting");
    assert_eq!(over["payload"], drafting(&here, Value::Null));
    assert_eq!(look(&mut app, &here)["running"], Value::Null);
    draft(&mut app, &here, BRIEF);
}

/// A text is not deleted while somebody writes from it, or it would be back. What is
/// said meanwhile is not in the brief, and does it no harm.
#[test]
fn handoff_draft_and_a_purge() {
    let engine = start();
    let mut app = Follower::enter(&engine);
    let mut other = Follower::enter(&engine);
    let (room, said) = app.started(&["ana"]);
    let here = from(&room.session, None);
    let shown = offer(&mut app, &here);
    app.script("openai", json!([{"text": ["Goal\n"], "open": true}]));
    let asked = other.send("handoff.draft", click(&here, &shown));
    until_asked(&mut app, "openai", 1);
    for (method, id) in [
        ("message.purge", &said[0]),
        ("session.purge", &room.session),
    ] {
        assert_eq!(app.code(method, json!({"id": id})), "session_busy");
    }
    app.script("openai", json!([{"text": ["Peas."]}]));
    app.say(&room.session, "Or peas?");
    app.until("burst.finished");
    app.more("openai", json!({"text": ["Water."]}));
    let done = other.answer(asked)["result"]["value"].clone();
    assert_eq!(
        (&done["text"], &done["messages"]),
        (&json!("Goal\nWater."), &json!(2))
    );
    app.value("message.purge", json!({"id": said[0]}));
    assert_eq!(offer(&mut app, &here)["messages"], 3);
}
