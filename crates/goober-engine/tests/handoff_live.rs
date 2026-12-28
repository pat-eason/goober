//! Lets a real agent write a brief from a conversation that is made up here, and
//! prints it. Whether it is a good one is for a person to say.
//!
//! It asks the real program that the user has signed in to, so no automatic run
//! includes it. It uses one short request of the user's Claude plan, and no key:
//!
//! ```sh
//! GOOBER_LIVE_CLAUDE_PLAN=1 cargo test -p goober-engine --test handoff_live \
//!   -- --ignored --nocapture handoff_live
//! ```

mod chat;
mod claude_plan;
mod common;
mod delivery;
mod drafts;
mod workspace;

use std::path::PathBuf;

use chat::Talk;
use claude_plan::Stand;
use drafts::{click, from, look_for};
use serde_json::json;
use workspace::App;

/// What the user says, and what an agent answers that no model stands behind.
const TALK: [(&str, &str); 4] = [
    (
        "@ben People should be able to take their list of books out of this app. What would you \
         do?",
        "A CSV file with a line for each book. I would make it in the background and mail a link \
         to it.",
    ),
    (
        "@ben No mail, the app sends none and I don't want to start with it. The largest list has \
         4,000 books.",
        "Then a button on the profile page downloads it right away. Excel runs a cell that begins \
         with an equals sign, so those need a quote in front, or a word next to the button.",
    ),
    (
        "@ben I have to think about that one. Somebody asked me to delete the old books after an \
         export. I don't want that, an export changes nothing.",
        "Agreed, it only reads.",
    ),
    (
        "@ben Only the owner may have the file, and an admin may not. Leave the import page alone.",
        "Then the route checks who is signed in and not their role.",
    ),
];

#[test]
#[ignore = "starts the user's own program and uses their plan"]
fn handoff_live() {
    let is_wanted = std::env::var("GOOBER_LIVE_CLAUDE_PLAN").is_ok_and(|it| it == "1");
    assert!(is_wanted, "GOOBER_LIVE_CLAUDE_PLAN is not 1");
    let home = PathBuf::from(std::env::var_os("HOME").expect("a home"));
    let mut stand = Stand::new();
    stand.set_up(json!({
        "folders": [home.join(".local/bin"), "/opt/homebrew/bin", "/usr/local/bin"],
        "signed": true, "answer_ms": 20_000, "head_start_ms": 20_000, "silence_ms": 120_000,
        "whole_ms": 600_000, "ending_ms": 10_000, "linger_ms": 500, "grace_ms": 2_000,
    }));
    let room = stand.room(&["ana", "ben@openai"]);
    let ana = json!(room.agents[0]);
    let model = json!({"id": ana, "model": "sonnet"});
    stand.app.call("agent.update", model);
    stand.app.no_limits();
    for (said, answer) in TALK {
        stand.app.talk(&room.session, None, said, &[answer]);
    }
    assert_eq!(stand.counted(), 0, "nothing of the plan was used so far");

    let here = from(&room.session, None);
    let shown = look_for(&mut stand.app, &here, ana.clone())["offer"].clone();
    assert_eq!(
        (&shown["agent_id"], &shown["on_plan"]),
        (&ana, &json!(true))
    );
    let done = stand.app.value("handoff.draft", click(&here, &shown));
    let text = done["text"].as_str().unwrap_or_default();
    println!("=== {}, {}\n\n{text}\n", done["outcome"], done["cost"]);
    assert_eq!(done["outcome"], "draft", "{done}");
    assert_eq!(done["messages"], 8);
    assert!(text.split_whitespace().count() <= 700, "it is too long");
    // Goober puts those below it.
    for list in ["TASKS:", "DECISION:"] {
        assert!(!text.contains(list), "{list}");
    }
    assert_eq!(stand.counted(), 1);
}
