//! Limits, prices and what is written down about each request.

mod chat;
mod common;
mod delivery;
mod workspace;

use std::collections::BTreeSet;
use std::path::Path;

use chat::{FULL_REPLY, MODEL, REPLY_COST, Talk, crash_and_restart, sqlite3, start, start_with};
use common::{temp_dir, wait_for};
use delivery::Follower;
use serde_json::{Value, json};
use workspace::App;

/// The amounts that were set aside, in the order of the requests.
fn reserves(app: &mut Follower) -> Vec<u64> {
    let rows = app.query(
        "SELECT json_extract(payload, '$.data.reserve_micro_usd') FROM events
         WHERE kind = 'call.started' ORDER BY seq",
    );
    let rows = rows.into_iter().flatten();
    rows.map(|it| it.parse().expect("a number")).collect()
}

fn today(app: &mut Follower) -> u64 {
    let usage = app.call("usage.today", json!({}));
    assert_eq!(usage["reserved_micro_usd"], 0);
    usage["spent_micro_usd"].as_u64().expect("a number")
}

/// Answer the question that is open in a session.
fn go_on(app: &mut Follower, session: &str) -> Value {
    let burst = app.page(session)["burst"].clone();
    let question = burst["question"]["id"].clone();
    app.ask(
        "burst.continue",
        json!({"id": burst["id"], "question": question}),
    )
}

#[test]
fn chat_usage() {
    let engine = start();
    let mut app = Follower::enter(&engine);
    let room = app.room(&["ana", "ben"]);
    app.no_limits();
    app.script(
        "openai",
        json!([
            {"text": ["One"], "usage": {"input": 7, "output": 5, "cache_read": 3, "cache_write": 2}},
            {"text": ["Two"]},
            {"error": {"code": "rate_limited"}},
        ]),
    );
    app.subscribe(0);
    app.say(&room.session, "@ana @ben go");
    app.until("burst.finished");
    app.say(&room.session, "@ana again");
    app.until("burst.finished");

    let sql = "select count(*), sum(input_tokens) from usage_event where source='chat'";
    assert_eq!(sqlite3(&engine.data_dir(), sql), "2|107");
    let rows = app.query(
        "SELECT m.agent_id, u.burst_id = m.burst_id, u.session_id, u.provider, u.model, u.purpose,
           u.cost_micro_usd, u.cost_basis, u.output_tokens, u.cache_read_tokens,
           u.cache_write_tokens
         FROM usage_event AS u JOIN message AS m ON m.id = u.message_id ORDER BY u.seq",
    );
    let row = |agent: usize, rest: [&'static str; 5]| {
        let mut row = vec![
            room.agents[agent].as_str(),
            "1",
            &room.session,
            "openai",
            MODEL,
        ];
        row.extend(["reply"]);
        row.extend(rest);
        row
    };
    assert_eq!(
        rows,
        [
            row(0, ["17", "measured", "5", "3", "2"]),
            row(1, ["110", "measured", "10", "0", "0"]),
        ]
    );
    let used = app.call("usage.session", json!({"id": room.session}));
    assert_eq!(
        used,
        json!({
            "cost_micro_usd": 127, "unpriced": 0, "input_tokens": 107, "output_tokens": 15,
            "cache_read_tokens": 3, "cache_write_tokens": 2, "plan_requests": 0,
        })
    );
    assert_eq!(today(&mut app), 127);
    assert_eq!(app.call("test.rebuild", json!({})), true);
}

#[test]
fn chat_usage_kinds() {
    let engine = start();
    let mut app = Follower::enter(&engine);
    let room = app.room(&["ana", "ben"]);
    app.no_limits();
    app.replies(&["Hi", "It was about this.", "Do that.", "x"]);
    app.subscribe(0);
    app.say(&room.session, "@ben hello");
    app.until("burst.finished");
    for purpose in ["recap", "handoff"] {
        let params = json!({"session": room.session, "purpose": purpose});
        let draft = app.call("test.draft", params);
        // By the agent that spoke last, not by the lead agent.
        assert_eq!(draft["agent"], *room.agents[1]);
        assert_eq!(draft["complete"], true);
    }
    let tested = app.call(
        "provider.test",
        json!({"provider": "openai", "model": MODEL}),
    );
    assert_eq!(tested["problem"], Value::Null);

    let kinds = app.query(
        "SELECT purpose, cost_micro_usd, session_id IS NULL, message_id IS NULL
         FROM usage_event WHERE source = 'chat' ORDER BY seq",
    );
    assert_eq!(
        kinds,
        [
            ["reply", "110", "0", "0"],
            ["recap", "110", "0", "1"],
            ["handoff", "110", "0", "1"],
            ["test", "110", "1", "1"],
        ]
    );
    assert_eq!(today(&mut app), 4 * REPLY_COST);

    // The draft goes on from what the agent was shown, and is stored nowhere.
    let requests = app.requests("openai");
    let (chat, recap) = (chat::blocks(&requests[0]), chat::blocks(&requests[1]));
    assert_eq!(requests[0]["system"], requests[1]["system"]);
    assert_eq!(recap[..1], chat[..]);
    assert_eq!(recap[2], "user: [Goober]: Sum up this conversation.");
    assert_eq!(app.number("SELECT count(*) FROM message"), 2);
    let sql = "SELECT count(*) FROM content WHERE body LIKE '%It was about%'";
    assert_eq!(app.number(sql), 0);
    // One token is all that a test pays for.
    assert_eq!(requests[3]["max_tokens"], 1);
    assert_eq!(reserves(&mut app)[3] / 1_000, 0);
}

#[test]
fn limits_not_set() {
    let engine = start();
    let mut app = Follower::enter(&engine);
    let room = app.room(&["ana"]);
    let nothing = json!({"burst_ask": null, "daily_stop": null});
    assert_eq!(app.call("limits.get", json!({})), nothing);
    let refused = |app: &mut Follower| {
        let send = json!({"session_id": room.session, "text": "Hello"});
        assert_eq!(app.code("session.send_message", send), "limits_not_set");
        for purpose in ["recap", "handoff"] {
            let draft = json!({"session": room.session, "purpose": purpose});
            assert_eq!(app.code("test.draft", draft), "limits_not_set");
        }
        let test = json!({"provider": "openai", "model": MODEL});
        assert_eq!(app.code("provider.test", test), "limits_not_set");
        assert_eq!(app.requests("openai").len(), 0);
        assert_eq!(app.number("SELECT count(*) FROM message"), 0);
        assert_eq!(app.number("SELECT count(*) FROM usage_event"), 0);
    };
    refused(&mut app);
    // One of the two is not enough.
    app.call("limits.set", json!({"burst_ask": "off"}));
    refused(&mut app);

    app.subscribe(0);
    let calls = |app: &mut Follower| {
        app.replies(&["Hi", "Recap", "Note", "x"]);
        app.say(&room.session, "Hello");
        app.until("burst.finished");
        for purpose in ["recap", "handoff"] {
            app.call(
                "test.draft",
                json!({"session": room.session, "purpose": purpose}),
            );
        }
        app.call(
            "provider.test",
            json!({"provider": "openai", "model": MODEL}),
        );
    };
    app.call(
        "limits.set",
        json!({"daily_stop": {"micro_usd": 1_000_000}}),
    );
    calls(&mut app);
    assert_eq!(app.requests("openai").len(), 4);
    app.no_limits();
    calls(&mut app);
    assert_eq!(app.requests("openai").len(), 8);
}

#[test]
fn limits_settings() {
    let engine = start();
    let mut app = Follower::enter(&engine);
    let room = app.room(&["ana"]);
    app.limits(json!(50), json!("off"));
    app.replies(&["Yes.", "Sure.", "Fine."]);
    app.subscribe(0);
    app.say(&room.session, "Go?");
    let waiting = app.until("burst.waiting");
    assert_eq!(waiting["data"]["code"], "ask_to_continue");
    let question = app.page(&room.session)["burst"]["question"].clone();
    assert_eq!(question["reason"], "limit");
    assert_eq!(question["limit_micro_usd"], 50);
    assert_eq!(question["spent_micro_usd"], 0);
    let reserve = question["reserve_micro_usd"].as_u64().expect("a number");
    assert!(
        reserve > FULL_REPLY && reserve < 2 * FULL_REPLY,
        "{reserve}"
    );
    assert_eq!(app.requests("openai").len(), 0);
    assert!(go_on(&mut app, &room.session)["error"].is_null());
    app.until("burst.finished");
    assert_eq!(app.requests("openai").len(), 1);

    // Off means off, from the next request on, and is what is stored.
    app.limits(json!("off"), json!("off"));
    app.say(&room.session, "Go?");
    app.until("burst.finished");
    assert_eq!(app.requests("openai").len(), 2);
    assert_eq!(
        app.call("limits.get", json!({})),
        json!({"burst_ask": "off", "daily_stop": "off"})
    );
    assert_eq!(
        app.query("SELECT key, value FROM setting ORDER BY key"),
        [["limits.burst_ask", "off"], ["limits.daily_stop", "off"]]
    );
    // Raised, it lets the same request through. Each change is remembered with
    // who made it.
    app.call("limits.set", json!({"burst_ask": {"micro_usd": 1_000_000}}));
    app.say(&room.session, "Go?");
    app.until("burst.finished");
    assert_eq!(app.requests("openai").len(), 3);
    let changes = app.query(
        "SELECT old_value, new_value, actor FROM setting_change
         WHERE key = 'limits.burst_ask' ORDER BY seq",
    );
    assert_eq!(
        changes,
        [
            ["null", "50", "user"],
            ["50", "off", "user"],
            ["off", "1000000", "user"]
        ]
    );
    let seq = app.page(&room.session)["seq"].clone();
    app.call("limits.set", json!({"daily_stop": "off"}));
    assert_eq!(app.page(&room.session)["seq"], seq, "nothing changed");
    let absurd = json!({"burst_ask": {"micro_usd": 1_000_000_000_001u64}});
    assert_eq!(app.code("limits.set", absurd), "amount_too_large");
    assert_eq!(app.call("test.rebuild", json!({})), true);
}

/// A yes is for one request, however many clients say it.
#[test]
fn limits_question_is_answered_once() {
    let engine = start();
    let mut app = Follower::enter(&engine);
    let mut other = Follower::enter(&engine);
    let room = app.room(&["ana", "ben"]);
    app.limits(json!(50), json!("off"));
    app.replies(&["One", "Two", "Three"]);
    app.subscribe(0);
    app.say(&room.session, "@ana @ben go");
    app.until("burst.waiting");
    let burst = app.page(&room.session)["burst"].clone();
    let answer = json!({"id": burst["id"], "question": burst["question"]["id"]});
    let both = [
        app.send("burst.continue", answer.clone()),
        other.send("burst.continue", answer.clone()),
    ];
    let answers = [app.answer(both[0]), other.answer(both[1])];
    let refused: Vec<_> = answers
        .iter()
        .filter_map(|it| it["error"]["code"].as_str())
        .collect();
    assert_eq!(refused, ["question_answered"]);

    // The next agent's request is a new question, which the old yes is not for.
    app.until("burst.waiting");
    assert_eq!(app.requests("openai").len(), 1);
    assert_eq!(app.code("burst.continue", answer), "question_answered");
    let next = app.page(&room.session)["burst"].clone();
    assert_eq!(next["question"]["agent_id"], *room.agents[1]);
    assert_eq!(next["question"]["spent_micro_usd"], REPLY_COST);
    // A no sends nothing. What was said stays.
    let stopped = app.value("burst.stop", json!({"id": next["id"]}));
    assert_eq!(stopped["state"], "stopped");
    assert_eq!(stopped["question"], Value::Null);
    assert_eq!(app.requests("openai").len(), 1);
    assert_eq!(
        app.lines(&room.session),
        ["user: @ana @ben go", "agent: One"]
    );
    let code = app.code("burst.continue", json!({"id": next["id"], "question": 1}));
    assert_eq!(code, "question_answered");
    assert_eq!(app.call("test.rebuild", json!({})), true);
}

#[test]
fn price_flow() {
    let engine = start();
    let mut app = Follower::enter(&engine);
    let room = app.room(&["ana"]);
    let model = json!({"provider": "openai", "model": "new-model"});
    app.value(
        "agent.update",
        json!({"id": room.agents[0], "model": "new-model"}),
    );
    let price = app.call("price.get", model.clone());
    assert_eq!(
        (&price["rates"], &price["entered"]),
        (&Value::Null, &json!(false))
    );
    let built_in = json!({"provider": "anthropic", "model": "claude-opus-5"});
    let built_in = app.call("price.get", built_in);
    assert!(built_in["rates"]["output"].as_u64() > Some(1_000_000));
    assert_eq!(built_in["entered"], false);

    // Either limit is enough to need a price.
    app.subscribe(0);
    app.replies(&["Hi.", "Free?"]);
    app.limits(json!("off"), json!(1_000_000));
    app.say(&room.session, "Hello");
    let waiting = app.until("burst.waiting");
    assert_eq!(waiting["data"]["code"], "price_unknown");
    assert_eq!(app.code("provider.test", model.clone()), "price_unknown");
    assert!(go_on(&mut app, &room.session)["error"].is_null());
    app.until("burst.waiting");
    assert_eq!(app.requests("openai").len(), 0);

    // With one, the same question can be answered.
    let mut set = model.clone();
    (set["input"], set["output"]) = (json!(2_000_000), json!(3_000_000));
    let price = app.call("price.set", set);
    assert_eq!(price["entered"], true);
    // The dearest cache price that this provider has, since none was given.
    let rates = json!({
        "input": 2_000_000, "output": 3_000_000, "cache_read": 2_000_000, "cache_write": 2_500_000,
    });
    assert_eq!(price["rates"], rates);
    go_on(&mut app, &room.session);
    app.until("burst.finished");
    let cost = |app: &mut Follower, message: usize| {
        app.page(&room.session)["messages"][message]["cost"].clone()
    };
    assert_eq!(
        cost(&mut app, 1),
        json!({"micro_usd": 230, "basis": "measured"})
    );

    // Without a limit nobody has to know.
    app.value(
        "agent.update",
        json!({"id": room.agents[0], "model": "newer-model"}),
    );
    app.no_limits();
    app.say(&room.session, "Hello");
    app.until("burst.finished");
    assert_eq!(
        cost(&mut app, 3),
        json!({"micro_usd": null, "basis": "unknown"})
    );
    let usage = app.call("usage.today", json!({}));
    assert_eq!(
        (&usage["spent_micro_usd"], &usage["unpriced"]),
        (&json!(230), &json!(1))
    );
    let used = app.call("usage.session", json!({"id": room.session}));
    assert_eq!(
        (&used["cost_micro_usd"], &used["unpriced"]),
        (&json!(230), &json!(1))
    );

    // A key pasted into the wrong field does not get into the log.
    for model in ["sk-ant-secret", "fw_secret", "two words", ""] {
        let params = json!({"provider": "openai", "model": model, "input": 1, "output": 1});
        assert_eq!(app.code("price.set", params), "model_invalid");
        let params = json!({"provider": "openai", "model": model});
        assert_eq!(app.code("provider.test", params), "model_invalid");
    }
    let params = json!({"provider": "acme", "model": "x"});
    assert_eq!(app.code("price.get", params), "provider_unknown");
    assert_eq!(app.call("test.rebuild", json!({})), true);
}

/// Trying out a key says what is wrong with it, and is not free when it works.
#[test]
fn price_of_a_provider_test() {
    let engine = start();
    let mut app = Follower::enter(&engine);
    app.no_limits();
    app.cheap("openai", MODEL);
    let model = json!({"provider": "openai", "model": MODEL});
    assert_eq!(app.code("provider.test", model.clone()), "no_key");
    app.call(
        "secrets.set",
        json!({"provider": "openai", "key": "fake-key"}),
    );
    app.script(
        "openai",
        json!([
            {"error": {"code": "auth"}},
            {"error": {"code": "rate_limited", "retry_after_ms": 1_500}},
            {"error": {"code": "rejected", "status": 422}},
            {"text": ["H"], "stop": "max_tokens"},
        ]),
    );
    let problem = |code: &str, status: Value, wait: Value| json!({"code": code, "status": status, "retry_after_ms": wait});
    for expected in [
        problem("auth", Value::Null, Value::Null),
        problem("rate_limited", Value::Null, json!(1_500)),
        problem("rejected", json!(422), Value::Null),
        Value::Null,
    ] {
        let tested = app.call("provider.test", model.clone());
        assert_eq!(tested["problem"], expected);
    }
    assert_eq!(app.number("SELECT count(*) FROM usage_event"), 1);
    assert_eq!(today(&mut app), REPLY_COST);
}

#[test]
fn daily_cap() {
    let engine = start();
    let mut app = Follower::enter(&engine);
    let mut other = Follower::enter(&engine);
    let room = app.room(&["ana"]);
    let second = app.session(&room.project);
    // Room for one full request, and not for two.
    app.limits(json!("off"), json!(FULL_REPLY * 2));
    app.script(
        "openai",
        json!([{"text": ["One"], "open": true}, {"text": ["Two"]}]),
    );
    app.subscribe(0);
    let both = [
        app.send(
            "session.send_message",
            json!({"session_id": room.session, "text": "Go"}),
        ),
        other.send(
            "session.send_message",
            json!({"session_id": second, "text": "Go"}),
        ),
    ];
    assert!(app.answer(both[0])["error"].is_null());
    assert!(other.answer(both[1])["error"].is_null());
    let waiting = app.until("burst.waiting");
    assert_eq!(waiting["data"]["code"], "daily_stop");
    // The other one may have been let through and not be sent yet.
    wait_for("the first request", || {
        (!app.requests("openai").is_empty()).then_some(())
    });
    assert_eq!(app.requests("openai").len(), 1);
    // While the first one is under way its whole reserve counts, also for
    // everything that is no chat.
    let usage = app.call("usage.today", json!({}));
    assert_eq!(usage["spent_micro_usd"], 0);
    assert!(usage["reserved_micro_usd"].as_u64() > Some(FULL_REPLY));
    for purpose in ["recap", "handoff"] {
        let params = json!({"session": room.session, "purpose": purpose});
        assert_eq!(app.code("test.draft", params), "daily_stop");
    }

    // Once it is settled there is room again.
    let session = waiting["data"]["session_id"]
        .as_str()
        .expect("an id")
        .to_owned();
    app.more("openai", json!({}));
    app.until("burst.finished");
    assert!(go_on(&mut app, &session)["error"].is_null());
    app.until("burst.finished");
    assert_eq!(today(&mut app), 2 * REPLY_COST);

    // A test of a key counts, and is held to the limit. So is everything, down
    // to a limit of nothing at all.
    app.replies(&["x"]);
    let test = json!({"provider": "openai", "model": MODEL});
    app.call("provider.test", test.clone());
    assert_eq!(today(&mut app), 3 * REPLY_COST);
    app.limits(json!("off"), json!(3 * REPLY_COST));
    assert_eq!(app.code("provider.test", test.clone()), "daily_stop");
    app.limits(json!("off"), json!(0));
    app.say(&room.session, "More");
    app.until("burst.waiting");
    let again = go_on(&mut app, &room.session);
    assert!(again["error"].is_null());
    app.until("burst.waiting");
    assert_eq!(app.requests("openai").len(), 3);
    let question = app.page(&room.session)["burst"]["question"].clone();
    assert_eq!(question["code"], "daily_stop");
    assert_eq!(question["limit_micro_usd"], 0);
    assert_eq!(question["spent_micro_usd"], 3 * REPLY_COST);
    // Raised, it goes on.
    app.limits(json!("off"), json!(1_000_000));
    app.replies(&["Four"]);
    go_on(&mut app, &room.session);
    app.until("burst.finished");
    assert_eq!(app.requests("openai").len(), 4);
}

/// The total survives the engine. A request that was under way when it died
/// counts with the most it can have cost.
#[test]
fn daily_cap_after_a_crash() {
    let engine = start();
    let mut app = Follower::enter(&engine);
    let room = app.room(&["ana"]);
    app.no_limits();
    app.script(
        "openai",
        json!([{"text": ["One"]}, {"text": ["Half"], "open": true}]),
    );
    app.subscribe(0);
    app.say(&room.session, "Go");
    app.until("burst.finished");
    app.say(&room.session, "Go on");
    app.until_text("Half");
    let reserve = reserves(&mut app)[1];
    assert!(reserve > FULL_REPLY);
    let engine = crash_and_restart(engine);
    let mut app = Follower::enter(&engine);
    assert_eq!(today(&mut app), REPLY_COST + reserve);
    // And is what the limit goes by.
    app.limits(json!("off"), json!(REPLY_COST + reserve + FULL_REPLY));
    app.call(
        "secrets.set",
        json!({"provider": "openai", "key": "fake-key"}),
    );
    app.subscribe(0);
    let other = app.session(&room.project);
    app.say(&other, "Go");
    let waiting = app.until("burst.waiting");
    assert_eq!(waiting["data"]["code"], "daily_stop");
    assert_eq!(app.requests("openai").len(), 0);
    let left = app.query("SELECT cost_basis FROM usage_event ORDER BY seq");
    assert_eq!(left, [["measured"], ["estimated"]]);
}

#[test]
fn followups_midnight() {
    let engine = start();
    let mut app = Follower::enter(&engine);
    let room = app.room(&["ana"]);
    app.no_limits();
    app.subscribe(0);
    let talk = |app: &mut Follower| {
        app.replies(&["Ok"]);
        app.say(&room.session, "Go");
        app.until("burst.finished");
    };
    let on = |app: &mut Follower, day: i64| {
        app.call("fake.today", json!({"day": day}));
    };
    on(&mut app, 20_000);
    talk(&mut app);
    talk(&mut app);
    assert_eq!(today(&mut app), 2 * REPLY_COST);
    // Enough for another request on a new day, and one millionth short of it on
    // this one.
    let reserve = reserves(&mut app)[1];
    app.limits(json!("off"), json!(reserve + 2 * REPLY_COST - 1));
    app.replies(&["A new day"]);
    app.say(&room.session, "Go");
    let refused = |app: &mut Follower| {
        assert_eq!(app.until("burst.waiting")["data"]["code"], "daily_stop");
        assert_eq!(app.requests("openai").len(), 2);
        assert_eq!(today(app), 2 * REPLY_COST);
    };
    refused(&mut app);
    // A clock that is set back, or a flight west, does not make a new day, and
    // neither does coming back.
    for day in [19_999, 19_998, 20_000] {
        on(&mut app, day);
        go_on(&mut app, &room.session);
        refused(&mut app);
    }
    on(&mut app, 20_001);
    assert_eq!(today(&mut app), 0);
    go_on(&mut app, &room.session);
    app.until("burst.finished");
    assert_eq!(today(&mut app), REPLY_COST);

    // A clock that was years ahead and is put right: the total stays, and the
    // next day still comes the next day.
    app.no_limits();
    on(&mut app, 30_000);
    talk(&mut app);
    talk(&mut app);
    on(&mut app, 20_001);
    assert_eq!(today(&mut app), 2 * REPLY_COST);
    talk(&mut app);
    assert_eq!(today(&mut app), 3 * REPLY_COST);
    // All of it holds after a restart too.
    let engine = crash_and_restart(engine);
    let mut app = Follower::enter(&engine);
    on(&mut app, 20_001);
    assert_eq!(today(&mut app), 3 * REPLY_COST);
    on(&mut app, 20_002);
    assert_eq!(today(&mut app), 0);
    let days = app.query("SELECT day FROM spend_day ORDER BY start_seq");
    assert_eq!(days, [["20000"], ["20001"], ["20001"]]);
    assert_eq!(app.call("test.rebuild", json!({})), true);
}

/// A request that is under way at midnight belongs to the day it began on.
#[test]
fn followups_over_midnight() {
    let engine = start();
    let mut app = Follower::enter(&engine);
    let room = app.room(&["ana"]);
    let other = app.session(&room.project);
    app.no_limits();
    app.subscribe(0);
    app.call("fake.today", json!({"day": 20_000}));
    app.script(
        "openai",
        json!([{"text": ["Late"], "open": true}, {"text": ["Early"]}]),
    );
    app.say(&room.session, "Go");
    app.until_text("Late");
    app.call("fake.today", json!({"day": 20_001}));
    app.say(&other, "Go");
    app.until("burst.finished");
    assert_eq!(today(&mut app), REPLY_COST);
    app.more("openai", json!({}));
    app.until("burst.finished");
    assert_eq!(today(&mut app), REPLY_COST);
}

#[test]
fn followups_estimated() {
    let engine = start();
    let mut app = Follower::enter(&engine);
    let room = app.room(&["ana"]);
    app.no_limits();
    app.subscribe(0);
    // The provider says how long the prompt is before it begins, and how long
    // the reply was only at the end.
    app.script(
        "openai",
        json!([
            {"text": ["Half"], "usage": {"input": 50, "cache_read": 0, "cache_write": 0}, "open": true},
            {"text": ["Half"], "open": true},
        ]),
    );
    for _ in 0..2 {
        app.say(&room.session, "Go");
        app.until_text("Half");
        // The usage comes after the text. Its turn is over once something that
        // was sent after it has arrived.
        app.more("openai", json!({"text": ["."], "open": true}));
        app.until_text(".");
        let burst = app.page(&room.session)["burst"]["id"].clone();
        app.value("burst.stop", json!({"id": burst}));
    }
    let rows = app.query("SELECT cost_basis, cost_micro_usd FROM usage_event ORDER BY seq");
    let reserves = reserves(&mut app);
    // With the prompt known, only the reply is taken to be as long as it could
    // be. Otherwise it is what was set aside.
    let most = (50 + FULL_REPLY).to_string();
    assert_eq!(rows[0], ["estimated", &most]);
    assert_eq!(rows[1], ["estimated", &reserves[1].to_string()]);
    assert_eq!(today(&mut app), 50 + FULL_REPLY + reserves[1]);
    let page = app.page(&room.session);
    assert_eq!(page["messages"][1]["cost"]["basis"], "estimated");
}

#[test]
fn followups_known_prefix() {
    let engine = start();
    let mut app = Follower::enter(&engine);
    let room = app.room(&["ana"]);
    app.no_limits();
    app.subscribe(0);
    app.replies(&["Ok", "Ok", "Ok"]);
    app.say(&room.session, &"long ".repeat(8_000));
    app.until("burst.finished");
    app.say(&room.session, "Go on");
    app.until("burst.finished");
    let seen = reserves(&mut app);
    // At first every byte could be a token. Then the provider has said that all
    // of it were 100, and only what is new is guessed.
    assert!(seen[0] > 40_000 + FULL_REPLY, "{seen:?}");
    assert!(seen[1] < 1_000 + FULL_REPLY, "{seen:?}");

    // It is gone with the engine, and the guess is a careful one again.
    let engine = crash_and_restart(engine);
    let mut app = Follower::enter(&engine);
    app.call(
        "secrets.set",
        json!({"provider": "openai", "key": "fake-key"}),
    );
    app.subscribe(0);
    app.replies(&["Ok"]);
    app.say(&room.session, "And on");
    // The log is followed from its start, so the third burst is the new one.
    for _ in 0..3 {
        app.until("burst.finished");
    }
    assert!(reserves(&mut app)[2] > 40_000 + FULL_REPLY);
}

#[test]
fn data_dir_only() {
    fn files(dir: &Path) -> BTreeSet<String> {
        let mut found = BTreeSet::new();
        for entry in std::fs::read_dir(dir).expect("lists") {
            let path = entry.expect("an entry").path();
            if path.is_dir() {
                found.extend(files(&path));
            }
            found.insert(path.display().to_string());
        }
        found
    }
    let dir = temp_dir();
    let around = temp_dir();
    let engine = start_with(dir, |command| {
        for name in ["HOME", "TMPDIR"] {
            let place = around.path().join(name);
            std::fs::create_dir(&place).expect("creates");
            command.env(name, place);
        }
        command.current_dir(around.path());
    });
    let mut app = Follower::enter(&engine);
    let room = app.room(&["ana"]);
    app.no_limits();
    let before = (files(around.path()), files(&engine.data_dir()));
    app.replies(&["Hi"]);
    app.subscribe(0);
    app.say(&room.session, "Hello");
    app.until("burst.finished");
    assert_eq!(app.number("SELECT count(*) FROM usage_event"), 1);
    assert_eq!((files(around.path()), files(&engine.data_dir())), before);
}
