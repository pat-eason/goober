//! A brief that is written by an agent on one of the user's plans that can look at the
//! files of the project in its replies. It can't for a brief: it is offered no tool, it
//! gets one request, and one that asks for a file all the same gets nothing.

mod chat;
mod chatgpt;
mod claude_plan;
mod common;
mod delivery;
mod drafts;
mod plan_tools;
mod workspace;

use chatgpt::{asks, says};
use claude_plan::lines;
use claude_plan::says::{READ, begins, good, init, piece, wants_a_tool};
use drafts::{ask, from};
use plan_tools::{Garden, one_look};
use serde_json::{Value, json};
use workspace::{App, Canary};

const BRIEF: &str = "Goal\nThe beans get water when nobody is there.";

/// The arguments of a program that has no tools.
const ARGUMENTS: &str = include_str!("golden/claude_plan_reply.txt");

/// It has read a file for its answer, and nothing of that file is in the brief.
fn is_good(done: &Value) {
    assert_eq!(
        (
            &done["outcome"],
            &done["text"],
            &done["marks"]["read_files"],
        ),
        (&json!("draft"), &json!(BRIEF), &json!(true)),
        "{done}"
    );
}

fn has_failed(done: &Value) {
    assert_eq!(
        (&done["outcome"], &done["why"]),
        (&json!("unfinished"), &json!("failed")),
        "{done}"
    );
}

/// The arguments of the last start, and what the program was told after it.
fn last_start(garden: &Garden) -> (String, String) {
    let stand = &garden.stand;
    let path = lines(&stand.says("system.path")).pop().expect("a path");
    let args = lines(&stand.says("args")).join("\n") + "\n";
    let inputs = lines(&stand.says("inputs"));
    (
        args.replace(&path, "<file>"),
        inputs.last().expect("one").clone(),
    )
}

#[test]
fn handoff_draft_has_no_tools_on_the_claude_plan() {
    let mut garden = Garden::new();
    let inside = Canary::new();
    garden.write("beans.md", &inside.0);
    let here = from(&garden.room.session, None);
    garden.reply(one_look("Sow them in May."));
    garden.talk("What about the beans?");
    let (args, _) = last_start(&garden);
    assert!(args.contains("[--mcp-config]"), "a reply has them: {args}");
    assert!(garden.given().concat().contains(&inside.0), "it was read");
    assert_eq!(garden.books(), ["reply plan", "reply_round plan"]);

    garden.stand.reply(good(BRIEF));
    is_good(&ask(&mut garden.stand.app, &here));
    let (args, told) = last_start(&garden);
    assert_eq!(args, ARGUMENTS);
    assert!(told.contains("hand this work to a coding tool"), "{told}");
    assert!(told.contains("Sow them in May.") && !told.contains(&inside.0));
    assert_eq!(garden.books()[2..], ["brief plan"]);

    // It wants to use one that nobody gave it.
    let before = garden.stand.answered();
    let given = garden.given().len();
    let tries = [init(), json!(READ), begins(), piece("Goal"), wants_a_tool()];
    garden.stand.reply(tries);
    has_failed(&ask(&mut garden.stand.app, &here));
    // Or it was set up with some, and asks Goober for a file.
    garden.reply(one_look(BRIEF));
    has_failed(&ask(&mut garden.stand.app, &here));
    assert_eq!(garden.stand.answered(), before + 2);
    assert_eq!(garden.given().len(), given);
    // Nobody knows who pays for a program that is set up in another way.
    let books = ["brief plan", "brief plan", "brief unknown"];
    assert_eq!(garden.books()[2..], books);
}

#[test]
fn handoff_draft_has_no_tools_on_the_chatgpt_plan() {
    let mut stand = chatgpt::Stand::signed_in();
    let room = stand.room(&["ana"]);
    stand.allow_all(&room);
    let inside = Canary::new();
    std::fs::write(room.top.join("beans.md"), &inside.0).expect("writes");
    let here = from(&room.session, None);
    let looks = || asks(&[("read_file", json!({"path": "beans.md"}))]);
    stand.openai.reply(looks());
    stand.openai.reply(says("Sow them in May."));
    stand.talk(&room.session, "What about the beans?");
    let seen = stand.openai.seen();
    assert_eq!(seen.len(), 2);
    assert!(!seen[0].tools().is_empty(), "a reply has them");
    assert!(
        seen[1].brought().concat().contains(&inside.0),
        "it was read"
    );

    stand.openai.reply(says(BRIEF));
    is_good(&ask(&mut stand.app, &here));
    // It asks for a file all the same.
    stand.openai.reply(looks());
    has_failed(&ask(&mut stand.app, &here));
    // One request each, without a tool and with nothing of the file.
    let asked = stand.openai.seen().split_off(2);
    assert_eq!(asked.len(), 2);
    for asked in asked {
        assert_eq!(asked.body.get("tools"), None);
        let whole = asked.body.to_string();
        assert!(whole.contains("hand this work to a coding tool"), "{whole}");
        assert!(!inside.is_in(whole.as_bytes()), "{whole}");
    }
    let purposes = "SELECT purpose FROM usage_event ORDER BY seq";
    let purposes = stand.app.query(purposes).concat();
    assert_eq!(purposes, ["reply", "reply_round", "brief", "brief"]);
}
