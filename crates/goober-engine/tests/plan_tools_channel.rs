//! An agent on the user's Claude plan reads files and works on plan documents, over what
//! its program prints and reads.
//!
//! When a new version of the program is tried, this is what it has to say, and what it
//! has to be told: see `docs/CLAUDE-PLAN.md`.

mod chat;
mod claude_plan;
mod common;
mod delivery;
mod plan_tools;
mod workspace;

use std::path::PathBuf;
use std::time::Duration;

use chat::Talk;
use claude_plan::lines;
use claude_plan::says::{begins, piece};
use claude_plan::tools::{answers, asks, call, reads, round, still_waits, takes};
use plan_tools::{BEANS, Garden, beans, one_look};
use serde_json::{Value, json};
use workspace::{App, Canary, files_with, id};

/// The arguments with the tools for files, and the last one for each other set.
const ARGUMENTS: &str = include_str!("golden/claude_plan_reply_tools.txt");

/// For a limit that has to pass. The first ones can be too short for a busy machine,
/// and then the next one is tried.
const SHORT: [u64; 5] = [200, 800, 3_200, 12_800, 51_200];

/// What an agent is given of a file, without what Goober says around it.
fn numbered(text: &str) -> String {
    let lines = text.lines().enumerate();
    let lines = lines.map(|(at, line)| format!("{}: {line}", at + 1));
    lines.collect::<Vec<_>>().join("\n")
}

/// A reply from its start to its end: a round with one call, one with two, and the
/// answer. One program is started for it, and each request is counted.
#[test]
fn a_reply_with_two_rounds() {
    let mut garden = Garden::new();
    garden.write("peas.md", "/help @ana\n");
    let mut says = one_look("");
    says.truncate(round("Let me look.", &[beans()]).len());
    let both = [
        call("toolu_2", "list_files", json!({})),
        reads("toolu_3", "none.md"),
    ];
    says.extend(round("", &both));
    says.extend(round("", &[reads("toolu_4", "peas.md")]));
    says.extend(answers("In May."));
    garden.reply(says);
    assert_eq!(garden.talk("When do I sow them?"), "agent: In May.");
    assert_eq!(garden.stand.answered(), 1);
    let expected = ["reply plan", "reply_round plan", "reply_round plan"];
    assert_eq!(garden.books(), [&expected[..], &expected[2..]].concat());
    assert_eq!(garden.stand.counted(), 4);

    // What it was given, and in which order. Nothing goes out before it has asked.
    let read = garden.read();
    let about = read.iter().map(|it| match it["type"].as_str() {
        Some("control_response") => it["response"]["request_id"].clone(),
        _ => it["type"].clone(),
    });
    let order = [
        "control_request",
        "q0",
        "q1",
        "q2",
        "user",
        "c-toolu_1",
        "c-toolu_2",
        "c-toolu_3",
        "c-toolu_4",
    ];
    assert_eq!(about.collect::<Vec<_>>(), order);
    let tools = &read[3]["response"]["response"]["mcp_response"]["result"]["tools"];
    let names = tools
        .as_array()
        .expect("a list")
        .iter()
        .map(|it| &it["name"]);
    let names: Vec<_> = names.collect();
    assert_eq!(names, ["list_files", "read_file", "search_files"]);

    // What stands in a file is a text for the model, with the numbers of its lines.
    let given = garden.given();
    assert!(given[0].ends_with(&numbered(BEANS)), "{}", given[0]);
    assert!(given[1].contains("beans.md") && given[1].contains("peas.md"));
    assert!(given[2].starts_with("This didn't work. "), "{}", given[2]);
    assert!(given[3].ends_with("1: /help @ana"), "{}", given[3]);

    // The user sees one reply, and what was read for it.
    let page = garden.stand.app.page(&garden.room.session);
    let reply = page["messages"].as_array().expect("a list").last();
    let reply = reply.expect("a message");
    let reading = json!({"rounds": 3, "files": 2, "folders": 1});
    assert_eq!(reply["reading"], reading);
    assert_eq!(reply["cost"], json!({"micro_usd": null, "basis": "plan"}));
    garden.nothing_is_left();
}

/// It gets the names of the tools that its agent has, and nothing else that it could
/// use. The one file is there for as long as it needs it.
#[test]
fn started_with_the_names_of_its_tools() {
    let mut garden = Garden::new();
    let parts: Vec<_> = ARGUMENTS.trim_end().split("\n\n").collect();
    let (all_but_one, files) = parts[0].rsplit_once('\n').expect("more than one");
    let name = |part: &str| part.lines().last().expect("a line").to_owned();
    let sets = [
        (true, false, files.to_owned()),
        (false, true, name(parts[1])),
        (true, true, name(parts[2])),
    ];
    for (may_read, may_write, names) in sets {
        garden.may_read(may_read);
        garden.may_write(may_write);
        garden.reply(answers("Hello."));
        assert_eq!(garden.talk("Hello."), "agent: Hello.");
        let path = lines(&garden.stand.says("system.path")).pop();
        let path = path.expect("a path");
        let said = lines(&garden.stand.says("args")).join("\n");
        let said = said.replace(&path, "<file>");
        assert_eq!(said, format!("{all_but_one}\n{names}"));
        garden.nothing_is_left();
        assert!(!PathBuf::from(path).exists());
    }
}

/// An agent writes a document and changes it, and the next reply finds it. A document
/// can say what it wants.
#[test]
fn it_works_on_documents() {
    let mut garden = Garden::new();
    garden.may_read(false);
    garden.may_write(true);
    let new = json!({"title": "The garden", "text": "Beans.\n"});
    let mut says = round("", &[call("toolu_1", "create_document", new)]);
    says.extend(answers("I began one."));
    garden.reply(says);
    assert_eq!(garden.talk("Begin a plan."), "agent: I began one.");
    let document = id(&garden.documents()[0]);

    let open = json!({"id": document});
    let edits = json!([{"old": "Beans.", "new": "Peas."}]);
    let change = json!({"id": document, "base_version": 1, "edits": edits});
    let mut says = round("", &[call("toolu_2", "read_document", open)]);
    says.extend(round("", &[call("toolu_3", "edit_document", change)]));
    says.extend(answers("Now peas."));
    garden.reply(says);
    assert_eq!(garden.talk("Peas, please."), "agent: Now peas.");
    let given = garden.given();
    assert!(given[1].contains("Beans."), "{}", given[1]);
    let text = json!({"id": document});
    let text = garden.stand.app.call("docs.get", text);
    assert!(text.to_string().contains("Peas."), "{text}");
}

/// A program can take some characters for the end of a line that JSON lets stand in a
/// text. None of them goes to it like that, wherever it comes from.
#[test]
fn one_line_is_one_message() {
    let mut garden = Garden::new();
    let breaks = "a\u{2028}b\u{2029}c\u{85}d";
    garden.write("beans.md", &format!("{breaks}\n"));
    garden.reply(one_look("Fine."));
    assert_eq!(garden.talk(&format!("What is {breaks}?")), "agent: Fine.");
    let inputs = std::fs::read_to_string(garden.stand.says("inputs")).expect("text");
    assert!(!inputs.contains(['\u{2028}', '\u{2029}', '\u{85}']));
    assert_eq!(inputs.lines().count(), garden.read().len());
    let conversation = &garden.read()[4]["message"]["content"];
    let conversation = conversation.as_str().expect("a text");
    assert!(conversation.contains("a\u{2028}b"), "{conversation:?}");
}

/// A question to the user can take longer than the program may be silent when it is its
/// turn. It says all the time that it still waits.
#[test]
fn a_long_question_is_no_silence() {
    for silence in SHORT {
        let mut garden = Garden::new();
        garden.stand.set_up(json!({"silence_ms": silence}));
        garden.stand.app.plan_limits(json!(1), json!("off"));
        let mut says = asks("Let me look.", &[beans()]);
        says.extend([
            json!("@wait on"),
            still_waits(&beans()),
            json!("@sh : >\"$say/told\""),
        ]);
        says.extend(takes(&[beans()]));
        says.extend(answers("In May."));
        garden.reply(says);
        garden.say("When do I sow them?");
        // It was too slow for this limit when it was its turn.
        let held = garden.stand.app.until("burst.waiting");
        if held["data"]["code"] != "plan_ask_to_continue" {
            continue;
        }
        std::thread::sleep(Duration::from_millis(silence * 2));
        garden.stand.say("on", "");
        common::wait_for("a sign of life", || {
            garden.stand.says("told").exists().then_some(())
        });
        garden.go_on();
        garden.stand.app.until("burst.finished");
        assert_eq!(garden.stand.answered(), 1, "it was ended while it waited");
        if garden.last() == "agent: In May." {
            return;
        }
    }
    panic!("never came so far");
}

/// What a file says goes to the model and is written down nowhere. Nor is what the
/// model asks for, or what did not work, however much is logged.
#[test]
fn nothing_of_it_is_written_down() {
    let mut garden = Garden::with(|command| {
        command.env("GOOBER_LOG", "trace");
    });
    let [inside, name, missing, query] = [(); 4].map(|()| Canary::new());
    let path = format!("{}.md", name.0);
    garden.write(&path, &format!("{}\n", inside.0));
    let calls = [
        reads("toolu_1", &path),
        reads("toolu_2", &missing.0),
        call("toolu_3", "search_files", json!({"query": query.0})),
    ];
    let mut says = round("Let me look.", &calls);
    // And one that nobody has allowed, with all of its words in it.
    says.extend([begins(), piece("Now this.")]);
    let mut strange = asks(
        "",
        &[call("toolu_4", "read_file", json!({"path": inside.0}))],
    );
    let at = strange
        .iter()
        .position(|it| it["type"] == "control_request");
    let ask = &mut strange[at.expect("it asks")]["request"]["message"];
    ask["method"] = json!(query.0);
    says.extend(strange.drain(1..));
    garden.reply(says);
    garden.say("Look at them.");
    assert_eq!(garden.stand.until_held(), "plan_tool_unfit");
    garden.stop();
    let end = garden.last();
    assert!(end.ends_with("(interrupted: plan_tool_unfit)"), "{end}");
    let given = garden.given();
    assert!(inside.is_in(given[0].as_bytes()), "it was there");
    garden.nothing_is_left();

    let data = garden.stand.engine.data_dir();
    let nowhere = [&inside, &missing, &query];
    assert_eq!(files_with(&data, &nowhere), [""; 0]);
    let log = garden.stand.engine.log();
    for it in [&inside, &name, &missing, &query] {
        assert!(!it.is_in(log.as_bytes()));
    }
    // Its name is a text of the message, and goes with that.
    let events = "SELECT kind || entity_id || payload FROM events";
    let events = garden.stand.app.query(events).concat().concat();
    assert!(!name.is_in(events.as_bytes()));
    assert!(!files_with(&data, &[&name]).is_empty());
    let page = garden.stand.app.page(&garden.room.session);
    let reply = json!({"id": page["messages"][1]["id"]});
    garden.stand.app.value("message.purge", reply);
    assert_eq!(files_with(&data, &[&name]), [""; 0]);
}

/// The next message begins with what was said, and with nothing of what was read.
#[test]
fn the_next_reply_knows_nothing_of_it() {
    let mut garden = Garden::new();
    garden.reply(one_look("In May."));
    garden.talk("When do I sow them?");
    let before = garden.read().len();
    garden.reply(answers("You are welcome."));
    assert_eq!(garden.talk("Thanks."), "agent: You are welcome.");
    let next = Value::from(garden.read().split_off(before)).to_string();
    assert!(next.contains("In May."));
    assert!(!next.contains("Sow them"), "{next}");
}
