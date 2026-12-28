//! What it says that an agent can cost who goes on with an answer, against what
//! is set aside for each request once it does.

mod chat;
mod common;
mod decisions;
mod delivery;
mod projws;
mod reading;
mod tasks;
mod workspace;

use chat::{MODEL, PLAN, Talk};
use decisions::{Decide, asking};
use reading::{Desk, asks, read, says};
use serde_json::{Value, json};
use workspace::{App, id};

/// As long as a question and an answer can be, in characters of four bytes.
fn longest(letter: char) -> String {
    letter.to_string().repeat(200)
}

/// An open question of the first agent, in these characters.
fn asked_in(desk: &mut Desk, letter: char) -> Value {
    let question = asking(&longest(letter), &[&longest('🌿'), "No"]);
    desk.talk("What now?", json!([says(&question)]));
    let project = desk.project.clone();
    desk.app().the_open_one(&project)
}

fn asked(desk: &mut Desk) -> Value {
    asked_in(desk, '🌱')
}

fn price(desk: &mut Desk, decision: &Value, agent: &str) -> Value {
    let params = json!({"decision_id": decision["id"], "agent_id": agent});
    desk.app().value("decisions.reply_price", params)
}

/// What was set aside for each request of the last reply.
fn reserves(desk: &mut Desk, after: usize) -> Vec<u64> {
    let rows = desk.app().query(
        "SELECT json_extract(payload, '$.data.reserve_micro_usd') FROM events
         WHERE kind = 'call.started' ORDER BY seq",
    );
    let all = rows.into_iter().flatten().skip(after);
    all.map(|it| it.parse().expect("a number")).collect()
}

/// AC15 and AC18: it is for the whole reply and not for one request, and never
/// less than what is set aside, whatever the answer is.
#[test]
fn reply_price_covers_the_whole_reply() {
    let mut desk = Desk::new(&["ana"]);
    let agent = desk.agents[0].clone();
    desk.write("src/large.txt", &"0123456789\n".repeat(600));
    for (letter, own) in [('🌱', false), ('🌵', true)] {
        let decision = asked_in(&mut desk, letter);
        let price = price(&mut desk, &decision, &agent);
        assert_eq!(price["on_plan"], false);
        assert_eq!(price["asks_at_micro_usd"], Value::Null);
        let most = price["most_micro_usd"].as_u64().expect("an amount");

        let before = reserves(&mut desk, 0).len();
        // Nine looks at a file, and then the reply.
        let look = asks(&[read("src/large.txt")]);
        let mut replies = vec![look; 9];
        replies.push(says("Then I plant them."));
        let provider = desk.provider.clone();
        desk.app().script(&provider, json!(replies));
        let mut answer = json!({
            "decision_id": decision["id"], "revision": decision["revision"],
            "go_on_with": agent,
        });
        match own {
            true => answer["own_text"] = json!(longest('🌳')),
            false => answer["position"] = json!(1),
        }
        desk.app().value("decisions.answer", answer);
        desk.app().until("burst.finished");
        let set_aside = reserves(&mut desk, before);
        assert_eq!(set_aside.len(), 10);
        let all: u64 = set_aside.iter().sum();
        assert!(all <= most, "{all} of {most}");
        assert!(set_aside[0] * 3 < most, "it is not for one request");
    }
}

/// AC18: with a limit it says when the user is asked again.
#[test]
fn reply_price_says_when_it_asks() {
    let mut desk = Desk::new(&["ana"]);
    let agent = desk.agents[0].clone();
    let decision = asked(&mut desk);
    let most = price(&mut desk, &decision, &agent)["most_micro_usd"].clone();
    let most = most.as_u64().expect("an amount");
    for (limit, asks_at) in [(most - 1, json!(most - 1)), (most, Value::Null)] {
        desk.app().limits(json!(limit), json!("off"));
        let price = price(&mut desk, &decision, &agent);
        assert_eq!(price["most_micro_usd"], most);
        assert_eq!(price["asks_at_micro_usd"], asks_at);
    }
}

/// Nobody makes an amount up, and nobody gets one for an agent that can't reply.
#[test]
fn reply_price_only_where_there_is_one() {
    let mut desk = Desk::new(&["ana", &format!("ben@{PLAN}")]);
    let [ana, ben] = desk.agents.clone().try_into().expect("two");
    let off = json!({"burst_ask": "off", "daily_stop": "off"});
    desk.app().call("limits.set_plan", off);
    let decision = asked(&mut desk);
    let plan = price(&mut desk, &decision, &ben);
    assert_eq!(
        plan,
        json!({"on_plan": true, "most_micro_usd": null, "asks_at_micro_usd": null})
    );

    let requests = desk.requests().len();
    let unknown = json!({"id": ana, "model": format!("{MODEL}-that-nobody-knows")});
    desk.app().value("agent.update", unknown);
    desk.app().limits(json!(5_000), json!("off"));
    let price_of = price(&mut desk, &decision, &ana);
    assert_eq!(price_of["most_micro_usd"], Value::Null);
    assert_eq!(price_of["asks_at_micro_usd"], 5_000);

    let session = desk.session.clone();
    let new = json!({
        "handle": "cleo", "name": "Cleo", "provider": "openai", "model": MODEL,
    });
    let elsewhere = id(&desk.app().value("agent.create", new)["agent"]);
    for nobody in [elsewhere.as_str(), session.as_str(), "nobody"] {
        let params = json!({"decision_id": decision["id"], "agent_id": nobody});
        let code = desk.app().code("decisions.reply_price", params);
        assert_eq!(code, "nobody_to_answer");
    }
    // Asking for a price asks nobody else, and changes nothing.
    assert_eq!(desk.requests().len(), requests);
    let now = desk.app().decision(&id(&decision));
    assert_eq!(now, decision);
}
