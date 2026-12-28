//! A brief that one of the user's plans pays for. It is one request and no amount, it
//! is held against the limits for plans and against no other, and who pays is a part
//! of what the user has seen before the click.

mod chat;
mod chatgpt;
mod claude_plan;
mod common;
mod delivery;
mod drafts;
mod workspace;

use chat::{MODEL, PLAN, Talk, start};
use chatgpt::{CHATGPT, Reply, Stand, USED_UP, created, delta, refuses, says};
use claude_plan::says::{credits, good, good_with};
use common::wait_for;
use delivery::Follower;
use drafts::{ask, begun, click, from, look, offer, stop, until_asked};
use serde_json::{Value, json};
use workspace::App;

const BRIEF: &str = "Goal\nThe beans get water when nobody is there.";

/// What the books and the limits have of today: requests of a plan, and dollars.
fn counted(app: &mut Follower) -> (Value, Value) {
    let today = app.call("usage.today", json!({}));
    (
        today["plan_requests"].clone(),
        today["spent_micro_usd"].clone(),
    )
}

#[test]
fn handoff_draft_on_the_claude_plan() {
    let engine = start();
    let mut app = Follower::enter(&engine);
    let mut other = Follower::enter(&engine);
    let room = app.room(&["ana@claude_plan"]);
    let here = from(&room.session, None);
    let sent = |app: &mut Follower| app.requests(PLAN).len();
    let refused =
        |app: &mut Follower, shown: &Value| app.code("handoff.draft", click(&here, shown));

    // Limits in dollars don't stand in for those of a plan.
    app.no_limits();
    let any = json!({
        "agent_id": room.agents[0], "provider": PLAN, "micro_usd": null, "on_plan": true,
    });
    assert_eq!(refused(&mut app, &any), "plan_limits_not_set");

    app.plan_limits(json!("off"), json!(3));
    app.subscribe(0);
    app.script(PLAN, json!([{"text": ["Beans."]}]));
    app.say(&room.session, "Beans or peas?");
    app.until("burst.finished");
    let shown = offer(&mut app, &here);
    assert_eq!(
        (&shown["micro_usd"], &shown["on_plan"]),
        (&Value::Null, &json!(true))
    );
    // Somebody who was shown an amount, or that it is not known, has not said yes to
    // the plan.
    for money in [json!(1_000_000), Value::Null] {
        for on_plan in [json!(false), Value::Null] {
            let mut shown = shown.clone();
            shown["micro_usd"] = money.clone();
            shown["on_plan"] = on_plan;
            assert_eq!(refused(&mut app, &shown), "price_changed");
        }
    }
    assert_eq!(sent(&mut app), 1);
    assert_eq!(counted(&mut app), (json!(1), json!(0)));

    // Every window is told who pays, also when nobody says how it went.
    app.script(PLAN, json!([{"text": ["Goal"], "open": true}]));
    let asked = other.send("handoff.draft", click(&here, &shown));
    until_asked(&mut app, PLAN, 1);
    let running = look(&mut app, &here)["running"].clone();
    let expected = json!({
        "id": running["id"], "agent_id": room.agents[0], "provider": PLAN,
        "shown_micro_usd": null, "on_plan": true, "on_credits": false,
    });
    assert_eq!(running, expected);
    // After those that were refused.
    while begun(&mut app) != running {}
    stop(&mut app, &running);
    let done = other.answer(asked)["result"]["value"].clone();
    assert_eq!(done["why"], "stopped");
    assert_eq!(done["cost"]["micro_usd"], Value::Null);
    assert_eq!(counted(&mut app), (json!(2), json!(0)), "it was sent");

    app.script(PLAN, json!([{"text": [BRIEF]}]));
    let done = ask(&mut app, &here);
    assert_eq!(
        (&done["outcome"], &done["text"]),
        (&json!("draft"), &json!(BRIEF))
    );
    assert_eq!(done["cost"], json!({"micro_usd": null, "basis": "plan"}));
    assert_eq!(counted(&mut app), (json!(3), json!(0)));
    let purposes = app.query("SELECT purpose FROM usage_event ORDER BY seq");
    assert_eq!(purposes.concat(), ["reply", "brief", "brief"]);

    // That was the last one of the day, whatever may be spent in dollars.
    assert_eq!(refused(&mut app, &shown), "plan_daily_stop");
    assert_eq!(sent(&mut app), 3);
}

/// The agent gets another way to pay between the look and the click. No key is used
/// for somebody who has said yes to the plan, and no plan instead of a key.
#[test]
fn handoff_draft_does_not_change_who_pays() {
    let engine = start();
    let mut app = Follower::enter(&engine);
    let (room, _) = app.started(&["ana"]);
    app.plan_limits(json!("off"), json!("off"));
    let here = from(&room.session, None);
    let moves = |app: &mut Follower, provider: &str| {
        let to = json!({"id": room.agents[0], "provider": provider, "model": MODEL});
        app.run("agent.update", to);
        offer(app, &here)
    };
    let by_key = offer(&mut app, &here);
    let on_plan = moves(&mut app, PLAN);
    assert_eq!(
        (&by_key["on_plan"], &on_plan["on_plan"]),
        (&json!(false), &json!(true))
    );
    let sent = |app: &mut Follower| ["openai", PLAN].map(|it| app.requests(it).len());
    let before = sent(&mut app);
    let code = app.code("handoff.draft", click(&here, &by_key));
    assert_eq!(code, "price_changed");
    moves(&mut app, "openai");
    let code = app.code("handoff.draft", click(&here, &on_plan));
    assert_eq!(code, "price_changed");
    assert_eq!(sent(&mut app), before);
}

/// The plan is used up, and usage credits pay, which cost money. The offer says so, and
/// somebody who was shown the plan has not said yes to that. A yes to credits in the
/// session is still needed as well.
#[test]
fn handoff_draft_on_usage_credits() {
    let mut stand = claude_plan::Stand::new();
    let room = stand.room(&["ana"]);
    let session = &room.session;
    let here = from(session, None);
    stand.reply(good("Beans."));
    stand.talk(session, "Beans or peas?");
    let on_plan = offer(&mut stand.app, &here);
    assert_eq!(on_plan["credits"], "no");

    stand.reply(good_with("Peas.", [credits(Value::Null)]));
    stand.talk(session, "And peas?");
    let asks = offer(&mut stand.app, &here);
    assert_eq!(
        (&asks["credits"], &asks["on_plan"], &asks["micro_usd"]),
        (&json!("asks"), &json!(true), &Value::Null)
    );
    for shown in [&on_plan, &asks] {
        let code = stand.app.code("handoff.draft", click(&here, shown));
        assert_eq!(code, "plan_usage_credits");
    }
    assert_eq!(stand.held(session, "More?"), "plan_usage_credits");
    stand.reply(good("No."));
    stand.go_on(session);
    stand.app.until("burst.finished");

    let allowed = offer(&mut stand.app, &here);
    assert_eq!(allowed["credits"], "allowed");
    let before = (stand.answered(), stand.counted());
    let mut silent = click(&here, &on_plan);
    let fields = silent.as_object_mut().expect("an object");
    fields.remove("shown_credits");
    for old in [click(&here, &on_plan), silent] {
        assert_eq!(stand.app.code("handoff.draft", old), "price_changed");
    }
    assert_eq!((stand.answered(), stand.counted()), before);
    // Whoever saw it before the yes has seen that credits pay.
    for shown in [&asks, &allowed] {
        stand.reply(good(BRIEF));
        let done = stand.app.value("handoff.draft", click(&here, shown));
        assert_eq!(done["text"], BRIEF);
        assert_eq!(done["cost"], json!({"micro_usd": null, "basis": "unknown"}));
        while begun(&mut stand.app)["on_credits"] != true {}
    }
    assert_eq!(stand.answered(), before.0 + 2);
}

/// Two programs write at once, and a draft has to wait for one of them. Its project is
/// closed meanwhile, so it is never sent.
#[test]
fn handoff_draft_that_waits_for_a_closed_project() {
    let mut stand = claude_plan::Stand::new();
    let room = stand.room(&["ana"]);
    let here = from(&room.session, None);
    stand.reply(good("Beans."));
    stand.talk(&room.session, "Beans or peas?");
    let shown = offer(&mut stand.app, &here);
    let elsewhere = stand.app.room(&[&format!("ben@{PLAN}")]);
    let busy = [
        elsewhere.session.clone(),
        stand.app.session(&elsewhere.project),
    ];
    for session in &busy {
        let waits = [json!("@wait both")];
        stand.reply(good_with("Done.", waits));
        stand.app.say(session, "Hello.");
    }
    wait_for("both programs", || (stand.answered() == 3).then_some(()));

    let mut other = Follower::enter(&stand.engine);
    let asked = other.send("handoff.draft", click(&here, &shown));
    begun(&mut stand.app);
    stand
        .app
        .value("project.close", json!({"id": room.project}));
    let done = other.answer(asked)["result"]["value"].clone();
    assert_eq!(
        (&done["why"], &done["cost"]),
        (&json!("stopped"), &Value::Null)
    );
    stand.say("both", "");
    for _ in &busy {
        stand.app.until("burst.finished");
    }
    assert_eq!((stand.answered(), stand.counted()), (3, 3));
}

/// OpenAI never says whether the plan or credits have paid, so neither does the draft.
#[test]
fn handoff_draft_on_the_chatgpt_plan() {
    let mut stand = Stand::signed_in();
    let room = stand.room(&["ana"]);
    let here = from(&room.session, None);
    stand.openai.reply(says("Beans."));
    stand.talk(&room.session, "Beans or peas?");
    let paid = json!({"micro_usd": null, "basis": "plan_or_credits"});

    let shown = offer(&mut stand.app, &here);
    assert_eq!(
        (&shown["micro_usd"], &shown["on_plan"]),
        (&Value::Null, &json!(true))
    );
    stand.openai.reply(says(BRIEF));
    let done = ask(&mut stand.app, &here);
    assert_eq!((&done["text"], &done["cost"]), (&json!(BRIEF), &paid));
    let asked = stand
        .openai
        .seen()
        .pop()
        .expect("a request")
        .body
        .to_string();
    assert!(asked.contains("hand this work to a coding tool"), "{asked}");

    // Stopped in the middle.
    let before = stand.openai.seen().len();
    let half = vec![created(), delta("Goal")];
    stand.openai.reply(Reply::Open(half));
    let mut other = Follower::enter(&stand.engine);
    let asked = other.send("handoff.draft", click(&here, &shown));
    // It is in the books before it leaves, so that says nothing about the answer.
    wait_for("the request", || {
        (stand.openai.seen().len() > before).then_some(())
    });
    let running = look(&mut stand.app, &here)["running"].clone();
    stop(&mut stand.app, &running);
    let done = other.answer(asked)["result"]["value"].clone();
    assert_eq!((&done["why"], &done["cost"]), (&json!("stopped"), &paid));

    // OpenAI turns it away, which is free, and no key is used instead.
    stand.openai.reply(refuses(429, USED_UP));
    let done = ask(&mut stand.app, &here);
    assert_eq!(
        (&done["why"], &done["problem"]["code"], &done["cost"]),
        (&json!("failed"), &json!("plan_used_up"), &Value::Null)
    );
    let providers = "SELECT DISTINCT provider FROM usage_event";
    assert_eq!(stand.app.query(providers).concat(), [CHATGPT]);
    assert_eq!(stand.counted(), (3, 0));
}
