//! What is in the books about replies on a Claude plan: that the plan has paid only
//! where that is known, and that each of them counts for the limits.

mod chat;
mod claude_plan;
mod common;
mod delivery;
mod workspace;

use chat::{PLAN, Talk};
use claude_plan::Stand;
use claude_plan::says::{READ, begins, credits, cut, good, good_with, init, limit, piece};
use common::wait_for;
use serde_json::{Value, json};
use workspace::App;

/// Who has paid for each request, as the books say it.
fn bases(stand: &mut Stand) -> Vec<String> {
    let rows = "SELECT provider, cost_micro_usd, cost_basis FROM usage_event ORDER BY seq";
    let rows = stand.app.query(rows).into_iter();
    rows.map(|row| {
        assert_eq!(row[..2], [PLAN, "null"]);
        row[2].clone()
    })
    .collect()
}

/// What the last message in this session says about its cost.
fn cost(stand: &mut Stand, session: &str) -> Value {
    let messages = stand.app.page(session)["messages"].clone();
    let last = messages.as_array().expect("a list").last().cloned();
    last.expect("a message")["cost"].clone()
}

/// How many requests went to a plan, and how many have a cost that nobody knows. The
/// day, the session and its agent have to agree.
fn counted(stand: &mut Stand, session: &str, agent: &str) -> (u64, u64) {
    let today = stand.app.call("usage.today", json!({}));
    let here = stand.app.call("usage.session", json!({"id": session}));
    let agent = json!({"kind": "agent", "id": agent});
    let agent = stand.app.call("search.preview", agent)["value"]["today"].clone();
    let of = |it: &Value| (it["plan_requests"].clone(), it["unpriced"].clone());
    assert_eq!((of(&here), of(&agent)), (of(&today), of(&today)));
    for money in [
        &today["spent_micro_usd"],
        &here["cost_micro_usd"],
        &agent["cost_micro_usd"],
    ] {
        assert_eq!(money, 0);
    }
    let number = |name: &str| today[name].as_u64().expect("a number");
    (number("plan_requests"), number("unpriced"))
}

/// Usage credits cost money, and nobody says how much. So none of those is told as a
/// reply that the plan has paid for: not the first, which shows it, and none after
/// that until the plan pays again.
#[test]
fn on_credits_is_not_on_the_plan() {
    let mut stand = Stand::new();
    let room = stand.room(&["ana"]);
    let session = &room.session;
    let on_the_plan = || limit(json!({"status": "allowed", "isUsingOverage": false}));
    let unknown = json!({"micro_usd": null, "basis": "unknown"});
    let plan = json!({"micro_usd": null, "basis": "plan"});

    stand.reply(good("On the plan"));
    stand.talk(session, "Hello.");
    assert_eq!(cost(&mut stand, session), plan);
    stand.reply(good_with("On credits", [credits(Value::Null)]));
    stand.talk(session, "And now?");
    assert_eq!(cost(&mut stand, session), unknown);
    assert_eq!(stand.held(session, "More?"), "plan_usage_credits");
    // Whether it says so once more or nothing at all.
    stand.reply(good_with("Again", [credits(Value::Null)]));
    stand.go_on(session);
    stand.app.until("burst.finished");
    assert_eq!(cost(&mut stand, session), unknown);
    stand.reply(good("Silent"));
    stand.talk(session, "More?");
    assert_eq!(cost(&mut stand, session), unknown);
    stand.reply(good("A draft"));
    let draft = json!({"session": session, "purpose": "recap", "on_plan": true});
    assert_eq!(stand.app.call("test.draft", draft)["text"], "A draft");
    // Credits paid when this one began, and at its end they don't.
    stand.reply(good_with("Back", [on_the_plan()]));
    stand.talk(session, "And now?");
    assert_eq!(cost(&mut stand, session), unknown);
    stand.reply(good("On the plan again"));
    stand.talk(session, "And now?");
    assert_eq!(cost(&mut stand, session), plan);

    let expected = [
        "plan", "unknown", "unknown", "unknown", "unknown", "unknown", "plan",
    ];
    assert_eq!(bases(&mut stand), expected);
    assert_eq!(counted(&mut stand, session, &room.agents[0]), (7, 5));
}

/// The limits go by whose plan it is, and not by who has paid in the end. Otherwise
/// just those that cost something would be free of them after a new start.
#[test]
fn each_kind_counts_after_a_restart() {
    let mut stand = Stand::new();
    let room = stand.room(&["ana"]);
    let (session, agent) = (&room.session, &room.agents[0]);
    stand.app.plan_limits(json!("off"), json!(4));
    stand.reply(good("On the plan"));
    stand.talk(session, "Hello.");
    stand.reply(good_with("On credits", [credits(Value::Null)]));
    stand.talk(session, "Hello.");
    assert_eq!(counted(&mut stand, session, agent), (2, 1));

    // One that a key can have paid for: it had the conversation before it said so.
    let mut by_key = good("Canary");
    by_key.swap(0, 1);
    by_key[1]["apiKeySource"] = json!("ANTHROPIC_API_KEY");
    stand.reply(by_key);
    assert_eq!(stand.held(session, "Hello."), "plan_usage_credits");
    stand.go_on(session);
    assert_eq!(stand.until_held(), "plan_paid_by_key");
    stand.stop(session);
    assert_eq!(counted(&mut stand, session, agent), (3, 2));

    // And one that nobody knows the end of. Until then it has no cost that would
    // have to be told.
    stand.reply(good_with("Half", [json!("@wait for ever")]));
    stand.app.say(session, "Hello.");
    stand.app.until_text("Half");
    assert_eq!(counted(&mut stand, session, agent), (4, 2));
    let expected = ["plan", "unknown", "unknown", "unknown"];
    assert_eq!(bases(&mut stand), expected);

    let mut stand = stand.after_a_crash();
    assert_eq!(counted(&mut stand, session, agent), (4, 3));
    assert_eq!(bases(&mut stand), expected);
    let so_far = stand.app.number("SELECT max(seq) FROM events");
    stand.app.subscribe(so_far);
    let answered = stand.answered();
    assert_eq!(stand.held(session, "Hello."), "plan_daily_stop");
    assert_eq!(stand.answered(), answered);
    // A limit in dollars does not hold them, and nothing says that they cost none.
    assert_eq!(counted(&mut stand, session, agent), (4, 3));
}

/// After an answer that could be no longer the program asks its model once more by
/// itself. Goober ends it, and nobody knows whether that was in time. So it counts, in
/// the books too, but it is no reply and no message.
#[test]
fn a_cut_answer_counts_for_two() {
    let mut stand = Stand::new();
    let room = stand.room(&["ana"]);
    let (session, agent) = (&room.session, &room.agents[0]);
    stand.app.plan_limits(json!("off"), json!(2));
    let mut says = cut("Half", "Canary");
    says.push(json!("@wait for ever"));
    stand.reply(says);
    stand.talk(session, "Hello.");
    stand.wait_for_the_end_of_all();

    let messages = stand.app.page(session)["messages"].clone();
    let messages = messages.as_array().expect("a list");
    let shown = |it: &Value| (it["state"].clone(), it["end"]["code"].clone());
    let bodies: Vec<_> = messages.iter().map(|it| &it["body"]).collect();
    assert_eq!(messages.len(), 2, "{messages:?}");
    assert_eq!(bodies[1]["text"], "Half", "{messages:?}");
    assert_eq!(
        shown(&messages[1]),
        (json!("complete"), json!("max_tokens"))
    );
    let plan = json!({"micro_usd": null, "basis": "plan"});
    assert_eq!(cost(&mut stand, session), plan);
    assert_eq!(bases(&mut stand), ["plan", "plan"]);
    assert_eq!(counted(&mut stand, session, agent), (2, 0));
    let rows = "SELECT purpose, message_id IS NULL FROM usage_event ORDER BY seq";
    assert_eq!(
        stand.app.query(rows),
        [["reply", "0"], ["reply_round", "1"]]
    );
    let about = json!({"kind": "agent", "id": agent});
    let today = stand.app.call("search.preview", about)["value"]["today"].clone();
    assert_eq!(today["replies"], 1);

    // It has taken the last one that the limit allows, now and after a new start.
    assert_eq!(stand.held(session, "More?"), "plan_daily_stop");
    stand.stop(session);
    let mut stand = stand.after_a_crash();
    assert_eq!(counted(&mut stand, session, agent), (2, 0));
    let so_far = stand.app.number("SELECT max(seq) FROM events");
    stand.app.subscribe(so_far);
    assert_eq!(stand.held(session, "More?"), "plan_daily_stop");
    assert_eq!(stand.answered(), 1);
}

/// The plan has refused it, and the answer is there all the same.
#[test]
fn an_answer_after_a_refusal() {
    let mut stand = Stand::new();
    let room = stand.room(&["ana"]);
    let refused = limit(json!({"status": "rejected"}));
    stand.reply(good_with("Here ", [refused, piece("it is")]));
    stand.talk(&room.session, "Hello.");
    let lines = stand.app.lines(&room.session);
    assert_eq!(lines, ["user: Hello.", "agent: Here it is"]);
    assert_eq!(bases(&mut stand), ["unknown"]);
    assert_eq!(stand.state()["used_up"]["credits"], "asks");
    assert_eq!(stand.held(&room.session, "More?"), "plan_usage_credits");
    assert_eq!((stand.answered(), stand.counted()), (1, 1));
}

/// It does not have to be all of the answer: the model has begun, so something pays.
#[test]
fn half_an_answer_after_a_refusal() {
    let mut stand = Stand::new();
    let room = stand.room(&["ana"]);
    let refused = limit(json!({"status": "rejected"}));
    let half = [init(), json!(READ), refused, begins(), piece("Half")];
    stand.reply(half.into_iter().chain([json!("@wait for ever")]));
    stand.app.say(&room.session, "Hello.");
    stand.app.until_text("Half");
    stand.stop(&room.session);
    assert_eq!(bases(&mut stand), ["unknown"]);
    assert_eq!(stand.held(&room.session, "More?"), "plan_usage_credits");
    assert_eq!((stand.answered(), stand.counted()), (1, 1));
}

/// That a request is allowed does not say who pays for it. Once credits were seen
/// only the program's own word ends that, or the time that it has named.
#[test]
fn allowed_is_no_word_about_credits() {
    let mut stand = Stand::new();
    let room = stand.room(&["ana"]);
    let there = stand.app.session(&room.project);
    stand.reply(good_with("On credits", [credits(Value::Null)]));
    stand.talk(&room.session, "Hello.");
    assert_eq!(stand.held(&room.session, "More?"), "plan_usage_credits");
    for status in ["allowed", "allowed_warning"] {
        let allowed = limit(json!({"status": status, "utilization": 0.2}));
        stand.reply(good_with("Yes.", [allowed]));
    }
    stand.go_on(&room.session);
    stand.app.until("burst.finished");
    stand.talk(&room.session, "And now?");
    assert_eq!(stand.state()["used_up"]["credits"], "allowed");
    assert_eq!(stand.held(&there, "Hello."), "plan_usage_credits");
    assert_eq!(bases(&mut stand), ["unknown"; 3]);
    assert_eq!(stand.answered(), 3);
}

/// It had the conversation, and nobody knows how it was set up.
#[test]
fn stopped_before_the_first_message() {
    let mut stand = Stand::new();
    let room = stand.room(&["ana"]);
    stand.set_up(json!({"head_start_ms": 0}));
    stand.reply([json!(READ), json!("@wait for ever")]);
    stand.app.say(&room.session, "Hello.");
    wait_for("the conversation", || {
        stand.says("inputs").exists().then_some(())
    });
    stand.stop(&room.session);
    assert_eq!(bases(&mut stand), ["unknown"]);
    assert_eq!(counted(&mut stand, &room.session, &room.agents[0]), (1, 1));

    // With the first message it is known, however short the reply was.
    let half = [init(), json!(READ), begins(), piece("Half")];
    stand.reply(half.into_iter().chain([json!("@wait for ever")]));
    stand.app.say(&room.session, "Hello.");
    stand.app.until_text("Half");
    stand.stop(&room.session);
    assert_eq!(bases(&mut stand), ["unknown", "plan"]);
    let mut stand = stand.after_a_crash();
    assert_eq!(stand.counted(), 2);
}
