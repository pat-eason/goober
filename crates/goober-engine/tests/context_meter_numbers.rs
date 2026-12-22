//! That the context meter tells what an agent is really sent, and how close an
//! estimate comes to what a provider counts.

mod chat;
mod common;
mod context_meter;
mod delivery;
mod workspace;

use chat::{Talk, start};
use context_meter::{SMALL, exchange, last_request, meter, number, reading, uncounted};
use delivery::Follower;
use serde_json::{Value, json};
use workspace::App;

/// An agent with everything that a prompt can have. The next request to the
/// provider says what each part should be.
#[test]
fn context_parts_sum() {
    let engine = start();
    let mut app = Follower::enter(&engine);
    let about = "I have a small garden in the north.";
    app.value("profile.update", json!({"name": "Pat", "about": about}));
    let room = app.room(&["ana", "ben"]);
    let session = room.session.as_str();
    let [ana, ben] = room.agents.clone().try_into().expect("two");
    let persona = "You plan gardens and ask what the soil is like. ".repeat(20);
    app.value("agent.update", json!({"id": ana, "persona": persona}));
    let suggest = json!({"id": room.project, "tasks_suggest": true});
    app.value("project.set_tasks_suggest", suggest);
    app.no_limits();
    app.subscribe(0);

    // Nothing was said yet, and there is something to read all the same.
    let empty = reading(&mut app, session, &ana);
    assert_eq!(empty["parts"]["conversation"], 0);
    assert_eq!(empty["parts"]["threads"], 0);
    assert_eq!(empty["last_reply"], Value::Null);
    assert_eq!(empty["basis"], "estimate");

    exchange(
        &mut app,
        session,
        "What should I plant?",
        json!([uncounted("Beans.")]),
    );
    let from = app.page(session)["messages"][1]["id"].clone();
    let from = from.as_str().expect("an id");
    // Two threads: one comes back as a recap and one as a whole.
    let recap = json!({"mode": "recap", "text": "Runner beans, because of the wall."});
    for how in [recap, json!({"mode": "full"})] {
        let thread = app.fork(session, None, from);
        app.script("openai", json!([uncounted("In a thread.")]));
        app.say_in(session, &thread, "Which beans?");
        app.until("burst.finished");
        app.merge(&thread, how).expect("merges");
    }
    app.value(
        "profile.update",
        json!({"name": "Pat", "about": "I have a balcony."}),
    );
    app.script(
        "openai",
        json!([{"text": ["Then "], "open": true, "usage": {}}]),
    );
    app.say(session, "I moved to the city.");
    app.until_text("Then ");

    let (system, blocks) = last_request(&mut app);
    let mut bytes = json!({
        "instructions": 0, "profile": 0, "conversation": 0, "threads": 0, "plan": 0,
    });
    let mut put = |part: &str, text: &str| {
        bytes[part] = json!(number(&bytes[part]) + text.len() as u64);
    };
    for text in &system {
        let part = match text.as_str() {
            text if text.contains(about) => "profile",
            text if text.contains("TASKS:") || text.contains("DECISION:") => "plan",
            _ => "instructions",
        };
        put(part, text);
    }
    for text in &blocks {
        let part = match text.as_str() {
            text if text.contains("changed the text about themselves") => "profile",
            text if text.contains("A side thread has returned") => "threads",
            _ => "conversation",
        };
        put(part, text);
    }

    let read = reading(&mut app, session, &ana);
    let mut all = 0;
    for (part, bytes) in bytes.as_object().expect("parts") {
        let (bytes, tokens) = (number(bytes), number(&read["parts"][part]));
        assert!(bytes > 0, "{part} is in it");
        let estimated = [bytes / 3, bytes.div_ceil(3)];
        assert!(estimated.contains(&tokens), "{part}: {tokens} of {bytes}");
        all += bytes;
    }
    assert_eq!(number(&read["tokens"]), all.div_ceil(3));

    // The other agent has no persona, and one reading for each is all there is.
    let agents = meter(&mut app, session, None);
    let ids: Vec<_> = agents.iter().map(|it| it["agent_id"].clone()).collect();
    assert_eq!(ids, [json!(ana), json!(ben)]);
    let without = number(&agents[1]["parts"]["instructions"]);
    assert!(without < number(&agents[0]["parts"]["instructions"]));

    // A thread reads what it began with and what is its own.
    let thread = app.fork(session, None, from);
    let inherited = meter(&mut app, session, Some(&thread));
    assert_eq!(inherited.len(), 2);
    assert_eq!(inherited[0]["parts"]["threads"], 0);
    assert!(number(&inherited[0]["parts"]["conversation"]) > 0);
    assert!(number(&inherited[0]["tokens"]) < number(&read["tokens"]));
}

/// Words as people write them, in sentences.
fn prose(bytes: usize) -> String {
    let words = [
        "the",
        "beans",
        "need",
        "more",
        "light",
        "than",
        "that",
        "corner",
        "gives",
        "them",
        "because",
        "every",
        "afternoon",
        "wall",
        "keeps",
        "sun",
        "away",
        "from",
        "it",
        "and",
        "we",
        "could",
        "move",
        "tomatoes",
        "instead",
    ];
    let mut text = String::new();
    let mut at = 7;
    while text.len() < bytes {
        for _ in 0..12 {
            at = (at * 31 + 11) % 997;
            text.push_str(words[at % words.len()]);
            text.push(' ');
        }
        text.pop();
        text.push_str(". ");
    }
    text
}

/// Counts pieces of words, as tokenizers do: up to `longest` letters or digits
/// in a row, with the space before them, and every other character by itself.
fn count(texts: &[String], longest: usize) -> u64 {
    let mut tokens = 0;
    for text in texts {
        let mut run = 0;
        for letter in text.chars() {
            if letter.is_alphanumeric() {
                if run % longest == 0 {
                    tokens += 1;
                }
                run += 1;
            } else {
                run = 0;
                tokens += u64::from(letter != ' ');
            }
        }
    }
    tokens
}

/// Says this, and has the provider count the prompt when it gets it. Returns the
/// estimate from before, and the count.
fn ask(app: &mut Follower, session: &str, agent: &str, text: &str, longest: usize) -> [u64; 2] {
    app.script("openai", json!([{"text": ["Well"], "open": true}]));
    app.say(session, text);
    app.until_text("Well");
    let estimate = reading(app, session, agent);
    assert_eq!(estimate["basis"], "estimate");
    let (mut texts, blocks) = last_request(app);
    texts.extend(blocks);
    let counted = count(&texts, longest);
    let usage = json!({"input": counted, "cache_read": 0, "cache_write": 0, "output": 2});
    app.more("openai", json!({"text": [", yes."], "usage": usage}));
    app.until("burst.finished");
    let after = reading(app, session, agent);
    assert_eq!(after["basis"], "counted");
    assert_eq!(number(&after["tokens"]), counted);
    [number(&estimate["tokens"]), counted]
}

fn assert_close([estimate, counted]: [u64; 2]) {
    let off = estimate.abs_diff(counted) * 100;
    assert!(off <= counted * 15, "{estimate} for {counted}");
}

#[test]
fn context_estimate_vs_count() {
    let engine = start();
    let mut app = Follower::enter(&engine);
    let room = app.room(&["ana"]);
    let ana = room.agents[0].as_str();
    app.no_limits();
    app.subscribe(0);
    for bytes in [1_000, 20_000, 95_000] {
        // Nothing to go by but the text.
        let session = app.session(&room.project);
        assert_close(ask(&mut app, &session, ana, &prose(bytes), 3));
        // Its own count before the next one.
        assert_close(ask(&mut app, &session, ana, "And the lettuce?", 3));

        // A provider that finds far fewer tokens in the same words is met only
        // with its first count.
        let session = app.session(&room.project);
        let first = ask(&mut app, &session, ana, &prose(bytes), 9);
        assert!(first[0] > first[1]);
        assert_close(ask(&mut app, &session, ana, "And the lettuce?", 9));
    }
}

#[test]
fn context_window_unknown() {
    let engine = start();
    let mut app = Follower::enter(&engine);
    let room = app.room(&["ana"]);
    let (session, ana) = (room.session.as_str(), room.agents[0].as_str());
    app.no_limits();
    app.subscribe(0);
    let much = context_meter::counted("Beans.", 900_000);
    exchange(&mut app, session, "What should I plant?", json!([much]));
    let unknown = reading(&mut app, session, ana);
    assert_eq!(unknown["window"], Value::Null);
    assert_eq!(unknown["tokens"], 900_000);
    assert_eq!(unknown["nearly_full"], false);

    // The same conversation, for a model that the price list has.
    let known = json!({"id": ana, "provider": "anthropic", "model": SMALL});
    app.value("agent.update", known);
    let known = reading(&mut app, session, ana);
    assert_eq!(known["window"], 200_000);
    assert_eq!(known["model"], SMALL);
    assert_eq!(known["provider"], "anthropic");
}

/// The line that the bar goes by as well.
#[test]
fn context_nearly_full() {
    let engine = start();
    let mut app = Follower::enter(&engine);
    let room = app.room(&["ana@anthropic"]);
    let (session, ana) = (room.session.as_str(), room.agents[0].as_str());
    app.value("agent.update", json!({"id": ana, "model": SMALL}));
    app.no_limits();
    app.subscribe(0);
    for (tokens, nearly_full) in [(159_999, false), (160_000, true), (250_000, true)] {
        app.script("anthropic", json!([context_meter::counted("Yes.", tokens)]));
        app.say(session, "Is there room?");
        app.until("burst.finished");
        let read = reading(&mut app, session, ana);
        assert_eq!(read["tokens"], tokens);
        assert_eq!(read["nearly_full"], nearly_full, "{tokens}");
    }
}
