//! Lets a real model look for something in a small project that is made up here,
//! with everything of the engine around it. Nothing else of this machine is sent.
//!
//! It asks a LiteLLM proxy on this machine, which has to run already: an engine
//! for tests contacts nobody else, whatever it is told. It costs what the model
//! behind the proxy costs for a few short requests, so no automatic run includes
//! it:
//!
//! ```sh
//! export GOOBER_LIVE_LITELLM_ADDRESS=http://localhost:4000
//! export GOOBER_LIVE_LITELLM_MODEL=the-name-of-a-model
//! read -rs GOOBER_LIVE_LITELLM_KEY && export GOOBER_LIVE_LITELLM_KEY
//! cargo test -p goober-engine -- --ignored --nocapture reading_live
//! ```

mod chat;
mod common;
mod delivery;
mod projws;
mod reading;
mod workspace;

use chat::{Talk, line};
use goober_chat::tools::ROUNDS_PER_REPLY;
use reading::Desk;
use serde_json::json;
use workspace::App;

const FILES: [(&str, &str); 5] = [
    (
        "README.md",
        "# Pond\n\nA small app with a window and a few keys.\n",
    ),
    (
        "src/window.ts",
        "export function open() {\n  return new Window();\n}\n",
    ),
    (
        "src/keys/copy.ts",
        "export const copy = { key: \"c\", with: \"Command\" };\n",
    ),
    (
        "src/keys/finder.ts",
        "// Opens and closes the box that finds a page.\nexport const toggle = {\n  key: \"k\",\n  \
         with: \"Command\",\n  run: () => box.toggle(),\n};\n",
    ),
    ("docs/keys.md", "Which keys there are is in the code.\n"),
];

#[test]
#[ignore = "needs a LiteLLM proxy on this machine, and can cost money"]
fn reading_live() {
    let var = |name: &str| std::env::var(format!("GOOBER_LIVE_LITELLM_{name}"));
    let address = var("ADDRESS").expect("GOOBER_LIVE_LITELLM_ADDRESS is not set");
    let model = var("MODEL").expect("GOOBER_LIVE_LITELLM_MODEL is not set");
    let mut desk = Desk::new(&["sage"]);
    for (path, text) in FILES {
        desk.write(path, text);
    }
    let sage = desk.agents[0].clone();
    let app = desk.app();
    let set = match var("KEY") {
        Ok(key) => json!({"address": address, "key": key}),
        Err(_) => json!({"address": address, "no_key": true}),
    };
    app.run("litellm.set", set);
    app.run("litellm.set_models", json!({"models": [model]}));
    let change = json!({"id": sage, "provider": "litellm", "model": model});
    app.value("agent.update", change);

    let session = desk.session.clone();
    let app = desk.app();
    app.say(
        &session,
        "In which file is the Command K toggle? Look for it.",
    );
    app.until("burst.finished");
    let page = app.page(&session);
    let reply = &page["messages"].as_array().expect("a list")[1];
    println!("=== {}\n", line(reply));
    println!("{} and {}", reply["reading"], reply["cost"]);
    let files = json!({"id": reply["id"]});
    println!("{}", app.value("message.files_read", files));
    println!("{}", app.value("agent.file_access", json!({"id": sage})));
    for row in app.query("SELECT payload FROM events WHERE kind = 'agent.read' ORDER BY seq") {
        println!("{}", row[0]);
    }
    assert_eq!(reply["state"], "complete", "{reply}");
    let rounds = reply["reading"]["rounds"].as_u64().expect("it has looked");
    assert!((1..=ROUNDS_PER_REPLY as u64).contains(&rounds));
    assert!(line(reply).contains("finder.ts"), "{reply}");
}
