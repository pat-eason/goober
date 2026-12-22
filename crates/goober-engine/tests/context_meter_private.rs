//! That the context meter gives numbers, ids and names of models, and no word of
//! what an agent reads.

mod chat;
mod common;
mod context_meter;
mod delivery;
mod workspace;

use std::collections::BTreeSet;

use chat::{MODEL, Talk, start, start_with};
use common::temp_dir;
use context_meter::{counted, exchange, meter};
use delivery::Follower;
use serde_json::{Value, json};
use workspace::{App, Canary, id};

/// Every field with its value, as `agents[].parts.plan`. A list is as good as
/// its entries.
fn fields(value: &Value, at: &str, all: &mut Vec<(String, Value)>) {
    match value {
        Value::Object(fields_of) => {
            for (name, value) in fields_of {
                fields(value, &format!("{at}.{name}"), all);
            }
        }
        Value::Array(values) => {
            for value in values {
                fields(value, &format!("{at}[]"), all);
            }
        }
        value => all.push((at.to_owned(), value.clone())),
    }
}

/// Another field has to be put in here by hand, after a look at what it says.
#[test]
fn context_read_has_numbers_only() {
    let engine = start_with(temp_dir(), |command| {
        command.env("GOOBER_LOG", "trace");
    });
    let mut app = Follower::enter(&engine);
    let canary = Canary::new();
    let word = canary.0.as_str();
    app.value("profile.update", json!({"name": word, "about": word}));
    let room = app.room(&["ana", "ben"]);
    let (session, ana) = (room.session.as_str(), room.agents[0].as_str());
    let changed = json!({"id": ana, "persona": word, "handle": word, "name": word});
    app.value("agent.update", changed);
    let suggest = json!({"id": room.project, "tasks_suggest": true});
    app.value("project.set_tasks_suggest", suggest);
    let title = json!({"id": session, "title": word});
    app.value("session.rename", title);
    app.no_limits();
    app.subscribe(0);
    exchange(&mut app, session, word, json!([counted(word, 700)]));
    let from = id(&app.page(session)["messages"][1]);
    let named = json!({"session_id": session, "at_message_id": from, "title": word});
    let thread = id(&app.value("thread.fork", named));
    app.script("openai", json!([counted(word, 800)]));
    app.say_in(session, &thread, word);
    app.until("burst.finished");
    app.merge(&thread, json!({"mode": "recap", "text": word}))
        .expect("merges");

    let written = app.number("SELECT max(seq) FROM events");
    let mut found = BTreeSet::new();
    for thread in [None, Some(thread.as_str())] {
        for reading in meter(&mut app, session, thread) {
            let said = reading.to_string();
            assert!(!canary.is_in(said.as_bytes()), "{said}");
            let mut all = Vec::new();
            fields(&reading, "", &mut all);
            for (name, value) in all {
                match name.as_str() {
                    ".agent_id" => assert!(room.agents.contains(&value.as_str().unwrap().into())),
                    ".provider" => assert_eq!(value, "openai"),
                    ".model" => assert_eq!(value, MODEL),
                    ".basis" => assert!(value == "counted" || value == "estimate"),
                    _ => assert!(!value.is_string(), "{name} is a text"),
                }
                found.insert(name);
            }
        }
    }
    let known = [
        ".agent_id",
        ".basis",
        ".count",
        ".count.at",
        ".count.tokens",
        ".last_reply",
        ".last_reply.at",
        ".last_reply.counted",
        ".model",
        ".nearly_full",
        ".parts.conversation",
        ".parts.instructions",
        ".parts.plan",
        ".parts.profile",
        ".parts.threads",
        ".provider",
        ".tokens",
        ".window",
    ];
    assert_eq!(found, known.map(str::to_owned).into());

    // It only looks: nothing is written down, sent, or put in the log.
    assert_eq!(app.number("SELECT max(seq) FROM events"), written);
    assert_eq!(app.requests("openai").len(), 2);
    let log = engine.log();
    assert!(log.contains("context.meter"));
    assert!(!canary.is_in(log.as_bytes()), "{log}");
}

#[test]
fn context_read_refusals() {
    let engine = start();
    let mut app = Follower::enter(&engine);
    let (room, said) = app.started(&["ana"]);
    let session = room.session.as_str();
    let other = app.session(&room.project);
    let thread = app.fork(session, None, &said[1]);
    let read =
        |session: &str, thread: Option<&str>| json!({"session_id": session, "thread_id": thread});
    assert_eq!(meter(&mut app, session, Some(&thread)).len(), 1);

    for (params, code) in [
        (read("x", None), "session_not_found"),
        (read(&thread, None), "session_not_found"),
        (read(session, Some("x")), "thread_not_found"),
        (read(session, Some(session)), "thread_not_found"),
        // A thread of another session is none of this one's.
        (read(&other, Some(&thread)), "thread_not_found"),
        (json!({"session_id": session, "text": true}), "bad_params"),
        (json!({}), "bad_params"),
    ] {
        assert_eq!(app.code("context.meter", params.clone()), code, "{params}");
    }
}
