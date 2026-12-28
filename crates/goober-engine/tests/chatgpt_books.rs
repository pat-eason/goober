//! What is in the books about replies on a ChatGPT plan. OpenAI never says whether the
//! plan or credits have paid for one, so nothing here may say that it was the plan,
//! except for a request that OpenAI turned away before a model had begun.

mod chat;
mod chatgpt;
mod common;
mod delivery;
mod workspace;

use chat::Talk;
use chatgpt::{CHATGPT, Reply, Stand, USED_UP, created, delta, failed, refuses, says};
use serde_json::{Value, json};
use workspace::App;

fn plan_or_credits() -> Value {
    json!({"micro_usd": null, "basis": "plan_or_credits"})
}

/// However a reply ends, it is one that credits can have paid for.
#[test]
fn chatgpt_never_says_that_the_plan_has_paid() {
    let mut stand = Stand::signed_in();
    let room = stand.room(&["ana"]);
    let session = &room.session;

    stand.openai.reply(says("A whole one"));
    stand.talk(session, "Hello.");
    assert_eq!(stand.cost(session), plan_or_credits());

    let incomplete = json!({
        "type": "response.incomplete",
        "response": {"incomplete_details": {"reason": "max_output_tokens"}},
    });
    let half = |rest: Vec<Value>| Reply::Events([vec![created(), delta("Half")], rest].concat());
    stand.openai.reply(half(vec![incomplete]));
    stand.talk(session, "Hello.");
    assert_eq!(stand.cost(session), plan_or_credits());

    // The end of the connection, and a failure.
    for rest in [vec![], vec![failed("server_error")]] {
        stand.openai.reply(half(rest));
        stand.talk(session, "Hello.");
        assert_eq!(stand.cost(session), plan_or_credits());
    }
    // Nothing left once it had begun.
    for code in [USED_UP, "subscription_sharing_usage_unavailable"] {
        stand.openai.reply(half(vec![failed(code)]));
        stand.held(session, "Hello.");
        assert_eq!(stand.cost(session), plan_or_credits());
        stand.stop(session);
    }

    // Stopped by the user.
    stand
        .openai
        .reply(Reply::Open(vec![created(), delta("Half")]));
    stand.app.say(session, "Hello.");
    stand.app.until_text("Half");
    stand.stop(session);
    assert_eq!(stand.cost(session), plan_or_credits());

    // And one that is no part of the conversation.
    stand.openai.reply(says("A draft"));
    let draft = json!({"session": session, "purpose": "recap", "on_plan": true});
    assert_eq!(stand.app.call("test.draft", draft)["text"], "A draft");

    assert_eq!(stand.books(), ["unknown"; 8]);
    // Each of them counts for the limits, and none as one without a price: what is
    // missing about those is something that nobody could enter.
    assert_eq!(stand.counted(), (8, 0));
    let here = stand.app.call("usage.session", json!({"id": session}));
    assert_eq!(
        (&here["plan_requests"], &here["unpriced"]),
        (&json!(8), &json!(0))
    );
    let agent = json!({"kind": "agent", "id": room.agents[0]});
    let agent = stand.app.call("search.preview", agent)["value"]["today"].clone();
    assert_eq!(
        (&agent["plan_requests"], &agent["unpriced"]),
        (&json!(8), &json!(0))
    );
}

/// Then no model has begun, so nothing was there to pay for.
#[test]
fn chatgpt_turned_away_is_the_plan() {
    let mut stand = Stand::signed_in();
    let room = stand.room(&["ana"]);
    let before_it_began = Reply::Events(vec![created(), failed(USED_UP)]);
    for turned_away in [refuses(429, USED_UP), before_it_began] {
        stand.openai.reply(turned_away);
        let question = stand.held(&room.session, "Hello.");
        assert_eq!(question["code"], "plan_used_up");
        stand.stop(&room.session);
    }
    // An answer that isn't understood is no proof of that.
    let strange = json!({"type": "response.something_new"});
    stand
        .openai
        .reply(Reply::Events(vec![strange, failed(USED_UP)]));
    assert_eq!(stand.held(&room.session, "Hello.")["code"], "plan_used_up");
    // The first one was refused at the door, so it isn't in there at all.
    assert_eq!(stand.books(), ["plan", "unknown"]);
    assert_eq!(stand.counted(), (2, 0));
}

/// Also when the engine ends in the middle of one.
#[test]
fn chatgpt_counts_after_a_restart() {
    let mut stand = Stand::signed_in();
    let room = stand.room(&["ana"]);
    let session = &room.session;
    stand.app.plan_limits(json!("off"), json!(2));
    stand.openai.reply(says("One"));
    stand.talk(session, "Hello.");
    stand
        .openai
        .reply(Reply::Open(vec![created(), delta("Half")]));
    stand.app.say(session, "Hello.");
    stand.app.until_text("Half");

    let mut stand = stand.after_a_crash();
    assert_eq!(stand.books(), ["unknown"; 2]);
    assert_eq!(stand.counted(), (2, 0));
    assert_eq!(stand.cost(session), plan_or_credits());
    stand.sign_in();
    let so_far = stand.app.number("SELECT max(seq) FROM events");
    stand.app.subscribe(so_far);
    assert_eq!(stand.held(session, "More?")["code"], "plan_daily_stop");
    assert_eq!(stand.openai.seen().len(), 2, "nothing more was sent");
    assert_eq!(stand.counted(), (2, 0));
}

/// AC4: every request goes through the till, so it is in the books before it is sent,
/// and none is sent before the user has chosen limits for plans.
#[test]
fn plan_replies_counted_first() {
    let mut stand = Stand::new();
    stand.sign_in();
    let room = stand.room(&["ana"]);
    let session = &room.session;
    let hello = json!({"session_id": session, "text": "Hello."});
    assert_eq!(
        stand.app.code("session.send_message", hello),
        "plan_limits_not_set"
    );
    let test = json!({"provider": CHATGPT, "model": chat::MODEL});
    let list = json!({"provider": CHATGPT, "ask": true});
    let list = stand.app.call("models.list", list);
    assert_eq!(
        list,
        json!({"models": [], "missing": "plan_limits_not_set"})
    );
    assert_eq!(stand.openai.connections(), 0);

    stand.app.plan_limits(json!("off"), json!(1));
    // It has begun and says nothing yet.
    stand.openai.reply(Reply::Open(vec![created()]));
    stand.app.say(session, "Hello.");
    common::wait_for("the request", || {
        (stand.openai.seen().len() == 1).then_some(())
    });
    assert_eq!(stand.counted(), (1, 0));
    assert_eq!(stand.books(), ["unknown"]);
    stand.stop(session);
    assert_eq!(stand.held(session, "More?")["code"], "plan_daily_stop");
    assert_eq!(stand.app.code("provider.test", test), "plan_daily_stop");
    assert_eq!(stand.openai.seen().len(), 1);
}

/// The numbers of tokens are told where OpenAI gives them, and nothing breaks where it
/// doesn't: they are not in its pages.
#[test]
fn chatgpt_tokens_are_told_when_they_are_there() {
    let mut stand = Stand::signed_in();
    let room = stand.room(&["ana"]);
    stand.openai.reply(says("With"));
    stand.talk(&room.session, "Hello.");
    let bare = json!({"type": "response.completed", "response": {}});
    stand
        .openai
        .reply(Reply::Events(vec![created(), delta("Without"), bare]));
    let lines = stand.talk(&room.session, "Hello.");
    assert_eq!(lines.last().map(String::as_str), Some("agent: Without"));
    let rows = "SELECT input_tokens, output_tokens FROM usage_event ORDER BY seq";
    let rows = stand.app.query(rows);
    assert_eq!(rows, [["100", "10"], ["null", "null"]]);
}
