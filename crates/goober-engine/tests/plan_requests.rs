//! What a monthly plan of the user's pays for: counted in requests before each is
//! sent, held against limits of their own, and never told in dollars.

mod chat;
mod common;
mod delivery;
mod workspace;

use chat::{MODEL, PLAN, REPLY_COST, Talk, crash_and_restart, start};
use delivery::Follower;
use serde_json::{Value, json};
use workspace::App;

const DAY: i64 = 24 * 60 * 60 * 1_000;

/// The burst of this session with its question.
fn burst(app: &mut Follower, session: &str) -> Value {
    app.page(session)["burst"].clone()
}

fn question(app: &mut Follower, session: &str) -> Value {
    burst(app, session)["question"].clone()
}

/// Say yes to the question that is open.
fn go_on(app: &mut Follower, session: &str) {
    let burst = burst(app, session);
    let answer = json!({"id": burst["id"], "question": burst["question"]["id"]});
    app.call("burst.continue", answer);
}

fn sent(app: &mut Follower) -> usize {
    app.requests(PLAN).len()
}

fn counted_today(app: &mut Follower) -> u64 {
    let today = app.call("usage.today", json!({}));
    today["plan_requests"].as_u64().expect("a number")
}

/// Ask once for this purpose. The code when it was not sent.
fn once(app: &mut Follower, session: &str, purpose: &str) -> Result<(), String> {
    match purpose {
        "reply" => {
            let send = json!({"session_id": session, "text": "Go on."});
            app.try_run("session.send_message", send)?;
            loop {
                let pushed = app.push();
                match pushed["kind"].as_str() {
                    Some("burst.finished") => return Ok(()),
                    Some("burst.waiting") => {
                        let code = pushed["data"]["code"].as_str().expect("a code");
                        let id = burst(app, session)["id"].clone();
                        app.call("burst.stop", json!({"id": id}));
                        return Err(code.to_owned());
                    }
                    _ => {}
                }
            }
        }
        "test" => {
            let test = json!({"provider": PLAN, "model": MODEL});
            app.try_run("provider.test", test).map(drop)
        }
        purpose => {
            let draft = json!({"session": session, "purpose": purpose, "on_plan": true});
            app.try_run("test.draft", draft).map(drop)
        }
    }
}

const PURPOSES: [&str; 5] = ["reply", "recap", "handoff", "tasks", "test"];

/// Whatever a request is for, it is counted before it leaves, and none leaves
/// that is not.
#[test]
fn plan_replies_counted_first() {
    let engine = start();
    let mut app = Follower::enter(&engine);
    let room = app.room(&["ana@claude_plan"]);
    let unset = json!({"burst_ask": null, "daily_stop": null});
    assert_eq!(app.call("limits.get_plan", json!({})), unset);
    app.subscribe(0);
    // Those in dollars don't stand in for them, and one of the two isn't enough.
    app.no_limits();
    for _ in 0..2 {
        for purpose in PURPOSES {
            let refused = once(&mut app, &room.session, purpose);
            assert_eq!(refused, Err("plan_limits_not_set".to_owned()), "{purpose}");
        }
        app.call("limits.set_plan", json!({"burst_ask": "off"}));
    }
    assert_eq!(sent(&mut app), 0);
    assert_eq!(app.number("SELECT count(*) FROM message"), 0);

    for (at, purpose) in PURPOSES.into_iter().enumerate() {
        app.plan_limits(json!("off"), json!(at + 1));
        app.script(PLAN, json!([{"text": ["Yes."]}]));
        assert_eq!(once(&mut app, &room.session, purpose), Ok(()), "{purpose}");
        assert_eq!(counted_today(&mut app), at as u64 + 1, "{purpose}");
        for purpose in PURPOSES {
            let refused = once(&mut app, &room.session, purpose);
            assert_eq!(refused, Err("plan_daily_stop".to_owned()), "{purpose}");
        }
        assert_eq!(sent(&mut app), at + 1);
    }
    let purposes = app.query("SELECT purpose FROM usage_event ORDER BY seq");
    assert_eq!(purposes, PURPOSES.map(|it| [it.to_owned()]));
}

/// Of ten at the same moment three leave when there are three left.
#[test]
fn plan_replies_counted_first_at_once() {
    let engine = start();
    let mut app = Follower::enter(&engine);
    app.plan_limits(json!("off"), json!(3));
    app.script(
        PLAN,
        json!([{"text": ["x"]}, {"text": ["x"]}, {"text": ["x"]}]),
    );
    let test = json!({"provider": PLAN, "model": MODEL});
    let asked = [(); 10].map(|()| app.send("provider.test", test.clone()));
    let answers = app.answers(asked);
    let refused = answers
        .iter()
        .filter(|it| it["error"]["code"] == "plan_daily_stop");
    assert_eq!(refused.count(), 7, "{answers:?}");
    assert_eq!(sent(&mut app), 3);
    assert_eq!(counted_today(&mut app), 3);
}

/// Only a request that was clearly refused is taken back. One that nobody knows
/// the end of has counted, also for the next engine.
#[test]
fn plan_replies_counted_first_and_kept() {
    let engine = start();
    let mut app = Follower::enter(&engine);
    let room = app.room(&["ana@claude_plan"]);
    app.plan_limits(json!("off"), json!(3));
    app.subscribe(0);
    app.script(
        PLAN,
        json!([
            {"error": {"code": "auth"}},
            {"error": {"code": "plan_used_up"}},
            {"text": ["Half of"], "error": {"code": "plan_used_up"}},
            {"text": ["Half of"], "error": {"code": "interrupted"}},
            {"text": ["And then"], "open": true},
        ]),
    );
    let test = json!({"provider": PLAN, "model": MODEL});
    for counted in [0, 0, 1, 2] {
        app.call("provider.test", test.clone());
        assert_eq!(counted_today(&mut app), counted);
    }
    app.say(&room.session, "Hello");
    app.until_text("And then");
    assert_eq!(counted_today(&mut app), 3, "it is on its way");

    let engine = crash_and_restart(engine);
    let mut app = Follower::enter(&engine);
    assert_eq!(counted_today(&mut app), 3);
    assert_eq!(app.code("provider.test", test), "plan_daily_stop");
    assert_eq!(sent(&mut app), 0);
    // The next day begins with none.
    let day = app.number("SELECT max(day) FROM spend_day") + 1;
    app.call("fake.today", json!({"day": day}));
    app.script(PLAN, json!([{"text": ["x"]}]));
    assert_eq!(counted_today(&mut app), 0);
    let test = json!({"provider": PLAN, "model": MODEL});
    assert_eq!(app.call("provider.test", test)["problem"], Value::Null);
    assert_eq!(counted_today(&mut app), 1);
}

#[test]
fn plan_limits_are_kept() {
    let engine = start();
    let mut app = Follower::enter(&engine);
    app.no_limits();
    app.plan_limits(json!(20), json!(300));
    app.call("limits.set_plan", json!({"daily_stop": "off"}));
    let now = json!({"burst_ask": {"requests": 20}, "daily_stop": "off"});
    assert_eq!(app.call("limits.get_plan", json!({})), now);
    // Neither kind changes the other.
    let dollars = json!({"burst_ask": "off", "daily_stop": "off"});
    assert_eq!(app.call("limits.get", json!({})), dollars);
    let changes = app.query(
        "SELECT key, old_value, new_value, actor FROM setting_change
         WHERE key LIKE 'limits.plan.%' ORDER BY seq",
    );
    let [burst, daily] = ["limits.plan.burst_requests", "limits.plan.daily_requests"];
    assert_eq!(
        changes,
        [
            [burst, "null", "20", "user"],
            [daily, "null", "300", "user"],
            [daily, "300", "off", "user"],
        ]
    );
    let most = json!({"burst_ask": {"requests": 100_001}});
    assert_eq!(app.code("limits.set_plan", most), "number_too_large");
    let dollars = json!({"burst_ask": {"micro_usd": 1}});
    assert_eq!(app.code("limits.set_plan", dollars), "bad_params");
    // A plan has no price, and none can be made up for it.
    let price = json!({"provider": PLAN, "model": MODEL, "input": 1, "output": 1});
    assert_eq!(app.code("price.set", price), "paid_by_plan");
    assert_eq!(app.call("test.rebuild", json!({})), true);
}

/// The row of a request to a plan has no amount, and says why. That the plan has
/// paid is not known before its end.
#[test]
fn plan_basis_in_the_ledger() {
    let engine = start();
    let mut app = Follower::enter(&engine);
    let room = app.room(&["ana@claude_plan", "ben@openai"]);
    app.no_limits();
    app.plan_limits(json!("off"), json!("off"));
    app.subscribe(0);
    app.script(PLAN, json!([{"text": ["One"], "open": true}]));
    app.replies(&["Two"]);
    app.say(&room.session, "@ana @ben go");
    app.until_text("One");
    let rows = "SELECT provider, cost_micro_usd, cost_basis, output_tokens
                FROM usage_event ORDER BY seq";
    assert_eq!(app.query(rows), [[PLAN, "null", "unknown", "null"]]);
    // Until then nobody is told that it has a cost that nobody knows.
    let today = app.call("usage.today", json!({}));
    let counted = (&today["unpriced"], &today["plan_requests"]);
    assert_eq!(counted, (&json!(0), &json!(1)));
    app.more(PLAN, json!({}));
    app.until("burst.finished");
    assert_eq!(
        app.query(rows),
        [
            [PLAN, "null", "plan", "10"],
            ["openai", "110", "measured", "10"]
        ]
    );
    let messages = app.page(&room.session)["messages"].clone();
    let cost = json!({"micro_usd": null, "basis": "plan"});
    assert_eq!(messages[1]["cost"], cost);
    assert_eq!(messages[2]["cost"]["micro_usd"], REPLY_COST);

    // It is counted by itself, and not as something without a price.
    let today = app.call("usage.today", json!({}));
    assert_eq!(today["spent_micro_usd"], REPLY_COST);
    let session = app.call("usage.session", json!({"id": room.session}));
    assert_eq!(session["cost_micro_usd"], REPLY_COST);
    assert_eq!(session["output_tokens"], 20);
    for used in [&today, &session] {
        assert_eq!(
            (&used["unpriced"], &used["plan_requests"]),
            (&json!(0), &json!(1))
        );
    }
    assert_eq!(app.call("test.rebuild", json!({})), true);
}

/// Nobody who has only agents on a plan is asked about dollars.
#[test]
fn plan_only_needs_no_dollar_limits() {
    let engine = start();
    let mut app = Follower::enter(&engine);
    let alone = app.room(&["cat@claude_plan"]);
    app.plan_limits(json!("off"), json!("off"));
    app.subscribe(0);
    app.script(PLAN, json!([{"text": ["Yes."]}]));
    app.say(&alone.session, "Hello");
    app.until("burst.finished");
    assert_eq!(app.lines(&alone.session), ["user: Hello", "agent: Yes."]);
    let unset = json!({"burst_ask": null, "daily_stop": null});
    assert_eq!(app.call("limits.get", json!({})), unset);

    // An agent with a key needs the others, whoever asks it.
    let room = app.room(&["ana@claude_plan", "ben@openai"]);
    let to_ben = json!({"session_id": room.session, "text": "@ben go"});
    assert_eq!(app.code("session.send_message", to_ben), "limits_not_set");
    let to_both = json!({"session_id": room.session, "text": "@ana @ben go"});
    assert_eq!(app.code("session.send_message", to_both), "limits_not_set");
    app.script(PLAN, json!([{"text": ["@ben what do you say?"]}]));
    app.say(&room.session, "@ana go");
    let held = app.until("burst.waiting");
    assert_eq!(held["data"]["code"], "limits_not_set");
    assert_eq!(held["data"]["agent_id"], *room.agents[1]);
    assert_eq!(app.requests("openai").len(), 0);

    // With both kinds each request is held against its own.
    app.limits(json!(50), json!("off"));
    app.plan_limits(json!(1), json!("off"));
    app.replies(&["I say yes."]);
    go_on(&mut app, &room.session);
    app.until("burst.waiting");
    let dollars = question(&mut app, &room.session);
    assert_eq!(dollars["code"], "ask_to_continue");
    assert_eq!(
        (&dollars["limit_micro_usd"], &dollars["plan"]),
        (&json!(50), &Value::Null)
    );
    go_on(&mut app, &room.session);
    app.until("burst.finished");
    app.replies(&["@ana and you?"]);
    app.script(PLAN, json!([{"text": ["@ben hm"]}]));
    app.say(&room.session, "@ana again");
    app.until("burst.waiting");
    go_on(&mut app, &room.session);
    app.until("burst.waiting");
    let requests = question(&mut app, &room.session);
    assert_eq!(requests["code"], "plan_ask_to_continue");
    assert_eq!(requests["limit_micro_usd"], Value::Null);
}

/// The question is about requests. Nothing in it is an amount of money.
#[test]
fn burst_question_says_replies() {
    let engine = start();
    let mut app = Follower::enter(&engine);
    let room = app.room(&["ana@claude_plan", "ben@claude_plan"]);
    app.plan_limits(json!(2), json!(5));
    app.subscribe(0);
    app.script(
        PLAN,
        json!([
            {"text": ["@ben one"]}, {"text": ["@ana two"]},
            {"text": ["@ben three"]}, {"text": ["Four"]},
        ]),
    );
    app.say(&room.session, "@ana go");
    let waiting = app.until("burst.waiting");
    assert_eq!(waiting["data"]["code"], "plan_ask_to_continue");
    let asked = question(&mut app, &room.session);
    let expected = json!({
        "id": asked["id"], "code": "plan_ask_to_continue", "reason": null,
        "agent_id": room.agents[0],
        "reserve_micro_usd": null, "spent_micro_usd": null, "limit_micro_usd": null,
        "plan": {"used": 2, "limit": 2, "more": 2, "resets_at": null},
    });
    assert_eq!(asked, expected);

    // The inbox says the same, and what the day has had.
    let items = app.value("inbox.items", json!({}));
    let item = &items["items"][0];
    assert_eq!(item["kind"], "burst_asks");
    let shown = &item["detail"]["spending"];
    assert_eq!(shown["question"], asked);
    assert_eq!(shown["plan_today"], json!({"requests": 2, "limit": 5}));
    let words = [&item["title"], &item["waits"], &item["answers"]].map(Value::to_string);
    for money in ["$", "cost", "spend", "amount"] {
        assert!(!words.concat().contains(money), "{words:?}");
    }

    // The yes is for as many as it said, whoever sends them, and for no more.
    assert_eq!(sent(&mut app), 2);
    let answer = json!({"id": item["id"], "version": item["version"], "answer": "go_on"});
    app.call("inbox.answer", answer);
    app.until("burst.finished");
    assert_eq!(sent(&mut app), 4);

    // Never more than the day still has: there is one left, and then none.
    app.script(PLAN, json!([{"text": ["@ben five"]}]));
    app.plan_limits(json!(0), json!(5));
    app.say(&room.session, "@ana go");
    app.until("burst.waiting");
    assert_eq!(question(&mut app, &room.session)["plan"]["more"], 1);
    go_on(&mut app, &room.session);
    app.until("burst.waiting");
    let over = question(&mut app, &room.session);
    assert_eq!(over["code"], "plan_daily_stop");
    let plan = json!({"used": 5, "limit": 5, "more": null, "resets_at": null});
    assert_eq!(over["plan"], plan);
    let items = app.value("inbox.items", json!({}));
    assert_eq!(items["items"][0]["kind"], "burst_day_limit");
    assert_eq!(sent(&mut app), 5);
    // A yes does not lift the limit of the day.
    go_on(&mut app, &room.session);
    let still = app.until("burst.waiting");
    assert_eq!(still["data"]["code"], "plan_daily_stop");
    assert_eq!(sent(&mut app), 5);
    assert_eq!(app.call("test.rebuild", json!({})), true);
}

/// A plan that is used up holds the round. Nobody else is asked instead.
#[test]
fn plan_used_up_is_typed() {
    let engine = start();
    let mut app = Follower::enter(&engine);
    let room = app.room(&["ana@claude_plan", "ben@openai", "cat@anthropic"]);
    app.no_limits();
    app.plan_limits(json!("off"), json!("off"));
    app.subscribe(0);
    let up = |ahead: Value| json!([{"error": {"code": "plan_used_up", "resets_in_ms": ahead}}]);
    app.script(PLAN, up(json!(DAY)));
    app.say(&room.session, "@ana @ben @cat go");
    let waiting = app.until("burst.waiting");
    assert_eq!(waiting["data"]["code"], "plan_used_up");
    let asked = question(&mut app, &room.session);
    assert_eq!(asked["agent_id"], *room.agents[0]);
    assert_eq!(asked["limit_micro_usd"], Value::Null);
    let resets_at = asked["plan"]["resets_at"].as_i64().expect("a time");
    let reply = app.page(&room.session)["messages"][1].clone();
    assert_eq!(reply["end"]["code"], "plan_used_up");
    let retry_at = reply["end"]["retry_at"].as_i64().expect("a time");
    let about = |ahead: i64| (DAY - DAY / 24..=DAY + DAY / 24).contains(&ahead);
    let now = app.number("SELECT max(ts) FROM events") as i64;
    assert!(about(resets_at - now) && about(retry_at - now));
    let items = app.value("inbox.items", json!({}));
    let item = &items["items"][0];
    assert_eq!(
        (&item["kind"], &item["title"]),
        (&json!("plan_used_up"), &json!("Out of usage on your plan"))
    );
    assert_eq!(item["detail"]["spending"]["question"], asked);

    // A time that cannot be right is not told, and neither is one made up.
    for ahead in [json!(null), json!(-DAY), json!(60 * DAY)] {
        app.script(PLAN, up(ahead.clone()));
        go_on(&mut app, &room.session);
        app.until("burst.waiting");
        let asked = question(&mut app, &room.session);
        assert_eq!(asked["code"], "plan_used_up");
        assert_eq!(asked["plan"]["resets_at"], Value::Null, "{ahead}");
    }

    // One request for each yes, none that was billed, and nobody else was asked.
    assert_eq!(sent(&mut app), 4);
    assert_eq!(counted_today(&mut app), 0);
    assert_eq!(
        app.requests("openai").len() + app.requests("anthropic").len(),
        0
    );
    let providers = "SELECT provider FROM agent ORDER BY handle";
    assert_eq!(app.query(providers), [[PLAN], ["openai"], ["anthropic"]]);

    // Once there is usage again it goes on where it was.
    app.script(PLAN, json!([{"text": ["Here."]}]));
    app.replies(&["Me too."]);
    app.script("anthropic", json!([{"text": ["And me."]}]));
    go_on(&mut app, &room.session);
    app.until("burst.finished");
    let lines = app.lines(&room.session);
    assert_eq!(
        lines[5..],
        ["agent: Here.", "agent: Me too.", "agent: And me."]
    );
    assert_eq!(app.call("test.rebuild", json!({})), true);
}

/// Who agreed to use the plan has not agreed to pay, and the other way round.
#[test]
fn a_draft_is_paid_as_it_was_shown() {
    let engine = start();
    let mut app = Follower::enter(&engine);
    let room = app.room(&["ana@claude_plan"]);
    app.no_limits();
    app.plan_limits(json!("off"), json!("off"));
    app.subscribe(0);
    app.script(PLAN, json!([{"text": ["Yes."]}, {"text": ["Recap"]}]));
    app.say(&room.session, "Hello");
    app.until("burst.finished");
    let draft =
        |on_plan: bool| json!({"session": room.session, "purpose": "recap", "on_plan": on_plan});
    assert_eq!(app.code("test.draft", draft(false)), "price_changed");
    assert_eq!(app.call("test.draft", draft(true))["text"], "Recap");

    // The same agent with a key now, on a model that nobody has a price for.
    app.call(
        "secrets.set",
        json!({"provider": "openai", "key": "fake-key"}),
    );
    let moved = json!({"id": room.agents[0], "provider": "openai", "model": "no-price"});
    app.value("agent.update", moved);
    assert_eq!(app.code("test.draft", draft(true)), "price_changed");
    assert_eq!(app.requests("openai").len(), 0);
    assert_eq!(sent(&mut app), 2);
}
