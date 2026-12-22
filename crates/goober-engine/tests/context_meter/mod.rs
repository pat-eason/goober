//! What the tests of the context meter do all the time.
#![allow(dead_code)] // Not every test binary uses all of it.

use serde_json::{Value, json};

use crate::chat::Talk;
use crate::delivery::Follower;
use crate::workspace::App;

/// A model that can read 200,000 tokens, which is the least of all that Goober
/// knows. Nobody knows this of `chat::MODEL`.
pub const SMALL: &str = "claude-haiku-4-5";

pub const PARTS: [&str; 5] = ["instructions", "profile", "conversation", "threads", "plan"];

pub fn number(value: &Value) -> u64 {
    value
        .as_u64()
        .unwrap_or_else(|| panic!("{value} is no number"))
}

/// The readings of all agents in a line, in their order.
pub fn meter(app: &mut Follower, session: &str, thread: Option<&str>) -> Vec<Value> {
    let params = json!({"session_id": session, "thread_id": thread});
    let read = app.value("context.meter", params);
    let agents = read["agents"].as_array().expect("a list").clone();
    for agent in &agents {
        let parts = PARTS.iter().map(|part| number(&agent["parts"][part]));
        assert_eq!(parts.sum::<u64>(), number(&agent["tokens"]), "{agent}");
        assert_eq!(
            agent["parts"].as_object().expect("parts").len(),
            PARTS.len()
        );
        if agent["basis"] == "counted" {
            assert_eq!(agent["count"]["tokens"], agent["tokens"], "{agent}");
        }
    }
    agents
}

/// The reading of one agent in the main line.
pub fn reading(app: &mut Follower, session: &str, agent: &str) -> Value {
    let all = meter(app, session, None).into_iter();
    let mut its = all.filter(|it| it["agent_id"] == agent);
    its.next().expect("the agent takes part")
}

/// Say something, and wait until these replies are there. They are what
/// `fake.script` takes.
pub fn exchange(app: &mut Follower, session: &str, text: &str, replies: Value) {
    app.script("openai", replies);
    app.say(session, text);
    app.until("burst.finished");
}

/// A reply whose prompt had this many tokens, some of them from a cache.
pub fn counted(text: &str, tokens: u64) -> Value {
    let cached = tokens / 3;
    let usage = json!({
        "input": tokens - cached, "cache_read": cached, "cache_write": 0, "output": 10,
    });
    json!({"text": [text], "usage": usage})
}

/// A reply of a provider that does not say how long its prompt was.
pub fn uncounted(text: &str) -> Value {
    json!({"text": [text], "usage": {}})
}

/// The last request that a provider got, as the texts in it.
pub fn last_request(app: &mut Follower) -> (Vec<String>, Vec<String>) {
    let request = app.requests("openai").pop().expect("a request");
    let text = |value: &Value| value.as_str().expect("a text").to_owned();
    let system = request["system"].as_array().expect("a list").iter();
    let blocks = request["blocks"].as_array().expect("a list").iter();
    (
        system.map(text).collect(),
        blocks.map(|block| text(&block["text"])).collect(),
    )
}
