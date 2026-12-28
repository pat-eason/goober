//! What the program prints while it writes a reply. Written by hand from the names
//! in its documentation.
//!
//! A text in such a list is a line for the stand-in itself: see `stand-in.sh`.

use serde_json::{Value, json};

/// Takes the conversation, or whatever else comes in one line.
pub const READ: &str = "@read";

/// How it is set up. This is how Goober wants it.
pub fn init() -> Value {
    json!({
        "type": "system", "subtype": "init", "apiKeySource": "none", "tools": [],
        "mcp_servers": [], "plugins": [], "slash_commands": ["compact"],
        "agents": ["general-purpose"], "model": "claude-opus-5-6", "permissionMode": "dontAsk",
        "claude_code_version": "2.1.358", "cwd": "/somewhere", "session_id": "s",
    })
}

/// The same with one thing in it that is different.
pub fn init_with(name: &str, value: Value) -> Value {
    let mut said = init();
    said[name] = value;
    said
}

pub fn event(event: Value) -> Value {
    json!({"type": "stream_event", "event": event, "parent_tool_use_id": null, "session_id": "s"})
}

pub fn begins() -> Value {
    let usage = json!({"input_tokens": 9, "output_tokens": 1});
    event(json!({"type": "message_start", "message": {"id": "m", "usage": usage}}))
}

pub fn piece(text: &str) -> Value {
    let delta = json!({"type": "text_delta", "text": text});
    event(json!({"type": "content_block_delta", "index": 0, "delta": delta}))
}

/// It wants to use a tool.
pub fn wants_a_tool() -> Value {
    let block = json!({"type": "tool_use", "id": "t", "name": "Read", "input": {}});
    event(json!({"type": "content_block_start", "index": 1, "content_block": block}))
}

/// The rest of an answer, up to the result.
pub fn ends(text: &str) -> Vec<Value> {
    let mut all = stops(text, "end_turn");
    all.push(result());
    all
}

fn stops(text: &str, reason: &str) -> Vec<Value> {
    let content = json!([{"type": "text", "text": text}]);
    let stop = json!({"stop_reason": reason});
    vec![
        json!({
            "type": "assistant", "parent_tool_use_id": null,
            "message": {"model": "claude-opus-5-6", "content": content},
        }),
        event(json!({"type": "message_delta", "delta": stop, "usage": {"output_tokens": 4}})),
        event(json!({"type": "message_stop"})),
    ]
}

/// An answer that could be no longer. The program asks its model to go on, and says
/// this as well.
pub fn cut(text: &str, more: &str) -> Vec<Value> {
    let mut all = vec![init(), json!(READ), begins(), piece(text)];
    all.extend(stops(text, "max_tokens"));
    let resume = json!([{"type": "text", "text": "Output token limit hit. Resume directly."}]);
    all.push(json!({
        "type": "user", "parent_tool_use_id": null,
        "message": {"role": "user", "content": resume},
    }));
    all.extend([begins(), piece(more)]);
    all
}

/// Its dollar figure is worth nothing, and nobody may be shown it.
pub fn result() -> Value {
    json!({
        "type": "result", "subtype": "success", "is_error": false, "result": "-",
        "num_turns": 1, "total_cost_usd": 12.5, "session_id": "s",
    })
}

/// A reply that ends well.
pub fn good(text: &str) -> Vec<Value> {
    let mut all = vec![init(), json!(READ), begins(), piece(text)];
    all.extend(ends(text));
    all
}

/// The same with this after its first piece of text.
pub fn good_with(text: &str, more: impl IntoIterator<Item = Value>) -> Vec<Value> {
    let mut all = good(text);
    all.splice(4..4, more);
    all
}

/// How much is left of the plan.
pub fn limit(info: Value) -> Value {
    json!({"type": "rate_limit_event", "rate_limit_info": info})
}

/// The plan is used up, and usage credits pay from now on.
pub fn credits(resets_at: Value) -> Value {
    limit(json!({"status": "allowed", "isUsingOverage": true, "resetsAt": resets_at}))
}

/// Nothing is left, which the program says in words of its own.
pub fn used_up(resets_at: Value) -> Vec<Value> {
    let words = "You've hit your limit";
    let mut end = result();
    end["is_error"] = json!(true);
    end["result"] = json!(words);
    vec![
        init(),
        json!(READ),
        limit(json!({"status": "rejected", "resetsAt": resets_at})),
        json!({
            "type": "assistant", "parent_tool_use_id": null, "error": "rate_limit",
            "message": {"model": "<synthetic>", "content": [{"type": "text", "text": words}]},
        }),
        end,
    ]
}

/// Goes on for a minute whatever it is asked, and so does something that it has
/// started.
pub fn stubborn() -> Value {
    json!(
        "@sh trap '' TERM HUP INT; /bin/sleep 60 & echo $! >>\"$say/pids\"; \
         for i in 1 2 3 4 5 6; do /bin/sleep 10; done"
    )
}
