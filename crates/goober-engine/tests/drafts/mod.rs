//! Asking an agent for a brief, the way the app does it: first what it can cost, and
//! then for that price.
#![allow(dead_code)] // Not every test binary uses all of it.

use serde_json::{Value, json};

use crate::chat::{MODEL, Talk};
use crate::common::wait_for;
use crate::delivery::Follower;
use crate::workspace::App;

/// What the last block of a request begins with, and no other one.
pub const ASKED: &str = "user: [Goober]: The user is about to hand this work to a coding tool";

/// The conversation that a brief is made from.
pub fn from(session: &str, thread: Option<&str>) -> Value {
    json!({"session_id": session, "thread_id": thread})
}

/// What the app is told before the click. `agent` is null for nobody in particular.
pub fn look_for(app: &mut Follower, from: &Value, agent: Value) -> Value {
    let mut params = from.clone();
    params["agent_id"] = agent;
    app.value("handoff.draft_price", params)
}

pub fn look(app: &mut Follower, from: &Value) -> Value {
    look_for(app, from, Value::Null)
}

/// And the offer in it. There has to be one.
pub fn offer(app: &mut Follower, from: &Value) -> Value {
    let offer = look(app, from)["offer"].clone();
    assert!(offer.is_object(), "{offer}");
    offer
}

/// The click on this offer. One that a test has made up has the usual model, if it says
/// nothing else.
pub fn click(from: &Value, offer: &Value) -> Value {
    let mut params = from.clone();
    params["agent_id"] = offer["agent_id"].clone();
    params["shown_provider"] = json!(offer["provider"].as_str().unwrap_or("openai"));
    params["shown_model"] = json!(offer["model"].as_str().unwrap_or(MODEL));
    params["shown_micro_usd"] = offer["micro_usd"].clone();
    params["shown_on_plan"] = offer["on_plan"].clone();
    params["shown_credits"] = offer["credits"].clone();
    params
}

/// Look and click. The provider answers with what the test has told it to.
pub fn ask(app: &mut Follower, from: &Value) -> Value {
    let offer = offer(app, from);
    app.value("handoff.draft", click(from, &offer))
}

/// The same, and this is what the agent writes.
pub fn draft(app: &mut Follower, from: &Value, text: &str) -> Value {
    app.replies(&[text]);
    let done = ask(app, from);
    assert_eq!(done["outcome"], "draft", "{done}");
    done
}

/// The next one that begins, as every window is told of it.
pub fn begun(app: &mut Follower) -> Value {
    loop {
        let running = app.until("handoff.drafting")["payload"]["running"].take();
        if running.is_object() {
            return running;
        }
    }
}

/// Stop the one that was told of like this.
pub fn stop(app: &mut Follower, running: &Value) {
    assert!(running["id"].is_string(), "{running}");
    let stop = json!({"draft_id": running["id"]});
    assert_eq!(app.call("handoff.draft_stop", stop), json!({}));
}

/// Wait until this provider has more requests than these. An event tells of each one
/// before it leaves, and one that is stopped by then takes no answer of the script's.
pub fn until_asked(app: &mut Follower, provider: &str, before: usize) {
    wait_for("the request", || {
        (app.requests(provider).len() > before).then_some(())
    });
}

/// The last request that this provider got.
pub fn last_request(app: &mut Follower) -> Value {
    app.requests("openai").pop().expect("a request")
}
