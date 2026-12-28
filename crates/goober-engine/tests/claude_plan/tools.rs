//! What the program prints when its agent has tools of Goober's: how it asks what there
//! is, how its model asks for something, and how it says that it has got that. In the
//! order in which the real one did it with a stand-in for its company.

use serde_json::{Value, json};

use super::says::{READ, begins, ends, event, init_with, piece};

pub const FOR_FILES: [&str; 3] = ["list_files", "read_file", "search_files"];

pub const FOR_DOCUMENTS: [&str; 4] = [
    "list_documents",
    "read_document",
    "create_document",
    "edit_document",
];

/// One call of the model's.
#[derive(Clone)]
pub struct Call {
    id: String,
    name: &'static str,
    arguments: Value,
}

pub fn call(id: &str, name: &'static str, arguments: Value) -> Call {
    let id = id.to_owned();
    Call {
        id,
        name,
        arguments,
    }
}

pub fn reads(id: &str, path: &str) -> Call {
    call(id, "read_file", json!({"path": path}))
}

/// It asks Goober for something, or tells it something.
fn asks_goober(id: &str, message: Value) -> Value {
    let request = json!({"subtype": "mcp_message", "server_name": "goober", "message": message});
    json!({"type": "control_request", "request_id": id, "request": request})
}

/// Everything before its first answer, when its agent has these tools. It has read the
/// conversation at the end, and says only after that how it is set up.
pub fn sets_up(tools: &[&str]) -> Vec<Value> {
    let tools = tools.iter().map(|it| format!("mcp__goober__{it}"));
    let mut set_up = init_with("tools", tools.collect());
    set_up["mcp_servers"] = json!([{"name": "goober", "status": "connected", "source": "sdk"}]);
    let client = json!({"name": "the-program", "version": "2.1.358"});
    let hello = json!({"protocolVersion": "2025-11-25", "capabilities": {}, "clientInfo": client});
    let rpc = |method: &str| json!({"jsonrpc": "2.0", "method": method});
    let (mut initialize, mut list) = (rpc("initialize"), rpc("tools/list"));
    initialize["id"] = json!(0);
    initialize["params"] = hello;
    list["id"] = json!(1);
    vec![
        json!(READ),
        asks_goober("q0", initialize),
        json!(READ),
        json!({"type": "system", "subtype": "ui_invalidate"}),
        asks_goober("q1", rpc("notifications/initialized")),
        json!(READ),
        asks_goober("q2", list),
        json!(READ),
        json!({"type": "control_response", "response": {
            "subtype": "success", "request_id": "init", "response": {"commands": []},
        }}),
        // The conversation.
        json!(READ),
        set_up,
        json!({"type": "system", "subtype": "status", "status": "requesting"}),
    ]
}

/// The model writes a call.
fn writes(index: usize, call: &Call) -> Vec<Value> {
    let name = format!("mcp__goober__{}", call.name);
    let block = json!({"type": "tool_use", "id": call.id, "name": name, "input": {}});
    let delta = json!({"type": "input_json_delta", "partial_json": call.arguments.to_string()});
    let mut whole = block.clone();
    whole["input"] = call.arguments.clone();
    vec![
        event(json!({"type": "content_block_start", "index": index, "content_block": block})),
        event(json!({"type": "content_block_delta", "index": index, "delta": delta})),
        json!({
            "type": "assistant", "parent_tool_use_id": null,
            "message": {"model": "claude-opus-5-6", "content": [whole]},
        }),
        event(json!({"type": "content_block_stop", "index": index})),
    ]
}

/// The program wants what has come of a call.
fn fetches(call: &Call) -> Value {
    let params = json!({
        "name": call.name, "arguments": call.arguments,
        "_meta": {"claudecode/toolUseId": call.id},
    });
    let message = json!({"jsonrpc": "2.0", "id": 2, "method": "tools/call", "params": params});
    asks_goober(&format!("c-{}", call.id), message)
}

/// It has got something for this one.
fn has_got(call: &Call) -> Value {
    let block = json!({"type": "tool_result", "tool_use_id": call.id, "content": "-"});
    let message = json!({"role": "user", "content": [block]});
    json!({"type": "user", "parent_tool_use_id": null, "message": message})
}

/// One answer of the model's that asks for all of these. The program wants the first of
/// them while the model still writes, and waits after that.
pub fn asks(text: &str, calls: &[Call]) -> Vec<Value> {
    let mut all = vec![begins()];
    if !text.is_empty() {
        all.push(piece(text));
    }
    for (at, call) in calls.iter().enumerate() {
        all.extend(writes(at + 1, call));
        if at == 0 {
            all.push(fetches(call));
        }
    }
    let delta = json!({"stop_reason": "tool_use"});
    all.extend([
        event(json!({"type": "message_delta", "delta": delta, "usage": {"output_tokens": 4}})),
        event(json!({"type": "message_stop"})),
    ]);
    all
}

/// It takes what has come of them, one after the other.
pub fn takes(calls: &[Call]) -> Vec<Value> {
    let mut all = Vec::new();
    for (at, call) in calls.iter().enumerate() {
        if at > 0 {
            all.push(fetches(call));
        }
        all.extend([json!(READ), has_got(call)]);
    }
    all
}

/// A whole round.
pub fn round(text: &str, calls: &[Call]) -> Vec<Value> {
    let mut all = asks(text, calls);
    all.extend(takes(calls));
    all
}

/// The last answer, up to the result.
pub fn answers(text: &str) -> Vec<Value> {
    let mut all = vec![begins(), piece(text)];
    all.extend(ends(text));
    all
}

/// A good reply of an agent that has all tools and uses none.
pub fn good(text: &str) -> Vec<Value> {
    good_with(text, [])
}

/// The same with this after its first piece of text.
pub fn good_with(text: &str, more: impl IntoIterator<Item = Value>) -> Vec<Value> {
    let mut all = sets_up(&[&FOR_FILES[..], &FOR_DOCUMENTS].concat());
    all.extend([begins(), piece(text)]);
    all.extend(more);
    all.extend(ends(text));
    all
}

/// What it says every half a minute about a call that it waits for.
pub fn still_waits(call: &Call) -> Value {
    json!({
        "type": "tool_progress", "tool_use_id": format!("{}-heartbeat-0", call.id),
        "tool_name": format!("mcp__goober__{}", call.name), "parent_tool_use_id": call.id,
        "elapsed_time_seconds": 30, "heartbeat": true,
    })
}
