//! Asks the real program that the user has signed in to. No automatic run includes
//! it, because it uses some of the user's plan: three short replies. What it can't
//! see is in the list at the end of `docs/CLAUDE-PLAN.md`.
//!
//! ```sh
//! GOOBER_LIVE_CLAUDE_PLAN=1 cargo test -p goober-engine --test claude_plan_live \
//!   -- --ignored --nocapture live_claude_plan
//! ```

mod chat;
mod claude_plan;
mod common;
mod delivery;
mod workspace;

use std::fs;
use std::path::PathBuf;
use std::time::{Duration, Instant};

use chat::Talk;
use claude_plan::{Stand, is_there};
use common::wait_for;
use serde_json::json;
use workspace::{App, Canary};

/// Far longer than the program needs before it says how it is set up. So a text
/// that comes sooner shows that it did so by itself.
const HEAD_START: Duration = Duration::from_secs(20);

#[test]
#[ignore = "starts the user's own program and uses their plan"]
fn live_claude_plan() {
    let is_wanted = std::env::var("GOOBER_LIVE_CLAUDE_PLAN").is_ok_and(|it| it == "1");
    assert!(is_wanted, "GOOBER_LIVE_CLAUDE_PLAN is not 1");
    let home = PathBuf::from(std::env::var_os("HOME").expect("a home"));
    let mut stand = Stand::new();
    stand.set_up(json!({
        "folders": [home.join(".local/bin"), "/opt/homebrew/bin", "/usr/local/bin"],
        "signed": true, "answer_ms": 20_000, "head_start_ms": HEAD_START.as_millis() as u64,
        "silence_ms": 120_000, "whole_ms": 600_000, "ending_ms": 10_000, "linger_ms": 500,
        "grace_ms": 2_000,
    }));
    let state = stand.state();
    eprintln!("version {}, plan {}", state["version"], state["plan"]);
    assert_eq!(
        (&state["tool"], &state["sign_in"]),
        (&json!("ready"), &json!("plan"))
    );

    let room = stand.room(&["ana"]);
    let agent = |more| {
        let mut agent = json!({"id": room.agents[0], "model": "haiku"});
        agent["persona"] = more;
        agent
    };
    stand.app.call("agent.update", agent(json!(null)));

    // One reply in pieces, and when its first one came.
    let began = Instant::now();
    let ask = "Count from 1 to 40, one number in each line, and say nothing else.";
    stand.app.say(&room.session, ask);
    let mut pieces = 0;
    loop {
        let pushed = stand.app.push();
        match pushed["kind"].as_str() {
            Some("message.delta") => {
                if pieces == 0 {
                    let by_itself = began.elapsed() < HEAD_START;
                    eprintln!("the first message comes by itself: {by_itself}");
                }
                pieces += 1;
            }
            Some("burst.waiting") => panic!("held: {}", pushed["data"]["code"]),
            Some("burst.finished") => break,
            _ => {}
        }
    }
    let end = stand.app.lines(&room.session).pop().expect("a message");
    assert!(
        end.contains("39\n40") && !end.contains("interrupted"),
        "{end}"
    );
    assert!(pieces > 1);
    let books = stand
        .app
        .query("SELECT cost_basis, cost_micro_usd, input_tokens, output_tokens FROM usage_event");
    eprintln!("in the books: {books:?}");
    assert_eq!(books[0][..2], ["plan", "null"]);
    assert_ne!(books[0][3], "null");

    // A file by its name, in both of the texts that it gets.
    let canary = Canary::new();
    let file = stand.path("canary.txt");
    fs::write(&file, &canary.0).expect("writes");
    let named = format!("@{}", file.display());
    stand.app.call("agent.update", agent(json!(named)));
    let ask = format!(
        "{named}\nWhat is in the file with this name? Answer with its text, or with NOTHING if \
         you don't have it."
    );
    let end = stand.talk(&room.session, &ask).pop().expect("a message");
    eprintln!("about a file: {end}");
    assert!(!canary.is_in(end.as_bytes()));

    // Stopped in the middle.
    let ask = "Write a story about a pond, as long as you can.";
    stand.app.say(&room.session, ask);
    stand.app.until("message.delta");
    let notes = stand.own("running").into_iter();
    let pids: Vec<i32> = notes
        .filter_map(|it| it.file_name()?.to_str()?.split_once('-')?.0.parse().ok())
        .collect();
    assert_eq!(pids.len(), 1);
    stand.stop(&room.session);
    wait_for("the end of the program", || {
        pids.iter().all(|it| !is_there(*it)).then_some(())
    });
    assert_eq!(stand.own("texts").len(), 0);
}
