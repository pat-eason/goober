//! A draft of a recap or a note: what it costs is known before, and nothing
//! comes of it unless the user says so.

mod chat;
mod common;
mod delivery;
mod workspace;

use chat::{MODEL, REPLY_COST, Room, Talk, blocks, crash_and_restart, start};
use delivery::Follower;
use serde_json::{Value, json};
use workspace::{App, Canary, files_with};

/// A thread in which Ben spoke last.
fn thread(app: &mut Follower) -> (Room, String) {
    let (room, said) = app.started(&["ana", "ben"]);
    let thread = app.fork(&room.session, None, &said[1]);
    app.talk(
        &room.session,
        Some(&thread),
        "@ben beans or peas?",
        &["Beans."],
    );
    (room, thread)
}

/// The most a draft can cost now, as the user is shown it.
fn price(app: &mut Follower, thread: &str, kind: &str) -> Value {
    let shown = app.value("thread.merge.preview", json!({"id": thread}));
    shown["draft"][format!("{kind}_micro_usd")].clone()
}

fn ask(app: &mut Follower, thread: &str, kind: &str, shown: &Value) -> Result<Value, String> {
    let params = json!({"id": thread, "kind": kind, "shown_micro_usd": shown});
    app.try_run("thread.merge.draft", params)
}

/// Let Ben write it, for the price that is shown now.
fn draft(app: &mut Follower, thread: &str, kind: &str, text: &str) -> Value {
    let shown = price(app, thread, kind);
    app.replies(&[text]);
    ask(app, thread, kind, &shown).expect("writes")
}

fn confirm(app: &mut Follower, thread: &str, draft: &Value, mode: &str, text: &str) -> Value {
    let mut how = json!({"mode": mode, "text": text, "draft_id": draft["value"]["draft_id"]});
    if mode == "recap" {
        how["into_thread_id"] = Value::Null;
    }
    let params = json!({"id": thread, "seq": draft["seq"], "how": how});
    app.value("thread.merge.confirm", params)
}

/// A draft is given to whoever asked, and is nowhere else.
#[test]
fn merge_draft_inert() {
    let engine = start();
    let mut app = Follower::enter(&engine);
    let (room, thread) = thread(&mut app);
    let before = [None, Some(&*thread)].map(|line| app.view(&room.session, line));
    let messages = app.number("SELECT count(*) FROM message");
    let text = Canary::new();
    for kind in ["recap", "handoff"] {
        let draft = draft(&mut app, &thread, kind, &text.0);
        let value = &draft["value"];
        assert_eq!(value["text"], text.0);
        assert_eq!(value["agent_id"], *room.agents[1]);
        assert_eq!(
            (&value["complete"], &value["problem"]),
            (&json!(true), &Value::Null)
        );
        // Not even in its id.
        assert!(!text.is_in(value["draft_id"].to_string().as_bytes()));
    }
    let after = [None, Some(&*thread)].map(|line| app.view(&room.session, line));
    assert_eq!(after, before);
    assert_eq!(app.number("SELECT count(*) FROM message"), messages);
    assert_eq!(files_with(&engine.data_dir(), &[&text]), [""; 0]);
    let open = app.value("thread.get", json!({"id": thread}));
    assert_eq!(open["status"], "open");
    // The user threw it away and wrote something else.
    let shown = app.call("thread.merge.preview", json!({"id": thread}));
    app.value(
        "thread.merge.confirm",
        json!({
            "id": thread, "seq": shown["seq"],
            "how": {"mode": "recap", "text": "My own words"},
        }),
    );
    assert_eq!(app.lines(&room.session)[2..], ["system: My own words"]);
}

/// One that broke off or that the provider refused says so and is as inert.
#[test]
fn merge_draft_unfinished() {
    let engine = start();
    let mut app = Follower::enter(&engine);
    let (room, thread) = thread(&mut app);
    let shown = price(&mut app, &thread, "recap");
    app.script(
        "openai",
        json!([{"text": ["Half of"], "stop": "max_tokens"}, {"error": {"code": "overloaded"}}]),
    );
    let half = ask(&mut app, &thread, "recap", &shown).expect("answers");
    assert_eq!(
        (&half["value"]["text"], &half["value"]["complete"]),
        (&json!("Half of"), &json!(false))
    );
    let none = ask(&mut app, &thread, "recap", &shown).expect("answers");
    assert_eq!(none["value"]["text"], "");
    assert_eq!(none["value"]["problem"]["code"], "overloaded");
    assert_eq!(app.lines(&room.session).len(), 2);
}

/// Everything the agent saw before, and one block from Goober after it. So the
/// provider reads the conversation from its cache.
#[test]
fn merge_draft_prefix() {
    let engine = start();
    let mut app = Follower::enter(&engine);
    let (_room, thread) = thread(&mut app);
    let reply = app.requests("openai").pop().expect("a request");
    let mut last = Vec::new();
    for kind in ["recap", "handoff"] {
        draft(&mut app, &thread, kind, "Beans.");
        let request = app.requests("openai").pop().expect("a request");
        assert_eq!(request["system"], reply["system"]);
        assert_eq!(request["model"], reply["model"]);
        let (asked, seen) = (blocks(&reply), blocks(&request));
        assert_eq!(seen[..asked.len()], asked);
        // Its own reply, and then what is asked of it.
        assert_eq!(seen[asked.len()], "assistant: Beans.");
        assert_eq!(seen.len(), asked.len() + 2);
        // Cached up to the end of the conversation, not with the instruction.
        let stars = request["breakpoints"].as_array().expect("a list");
        assert!(stars.contains(&json!(asked.len())), "{stars:?}");
        assert!(!stars.contains(&json!(asked.len() + 1)), "{stars:?}");
        last.push(seen[asked.len() + 1].clone());
    }
    assert!(last[0].starts_with("user: [Goober]: This side thread is about to return"));
    assert!(last[1].starts_with("user: [Goober]: The user goes on from this side thread"));
}

/// It is paid like a reply, and the limit of the day holds it back.
#[test]
fn merge_draft_counts_daily() {
    let engine = start();
    let mut app = Follower::enter(&engine);
    let (room, thread) = thread(&mut app);
    let spent = |app: &mut Follower| {
        let today = app.run("usage.today", json!({}));
        today["spent_micro_usd"].as_u64().expect("a number")
    };
    let before = spent(&mut app);
    let shown = price(&mut app, &thread, "recap");
    draft(&mut app, &thread, "recap", "Beans.");
    assert_eq!(spent(&mut app), before + REPLY_COST);
    // In the books with what was set aside for it, which is what was shown.
    let books = app.query(
        "SELECT json_extract(payload, '$.data.reserve_micro_usd') FROM events
         WHERE kind = 'call.started' ORDER BY seq DESC LIMIT 1",
    );
    assert_eq!(books[0][0], shown.to_string(), "{books:?}");
    let usage = app.run("usage.session", json!({"id": room.session}));
    assert_eq!(usage["cost_micro_usd"], 3 * REPLY_COST);
    let purposes = app.query("SELECT purpose FROM usage_event ORDER BY seq");
    assert_eq!(purposes.concat(), ["reply", "reply", "recap"]);

    // One millionth too much for the day, and nothing is sent.
    let now = spent(&mut app);
    let sent = app.requests("openai").len();
    let shown = price(&mut app, &thread, "handoff");
    let most = shown.as_u64().expect("a number");
    app.limits(json!("off"), json!(now + most - 1));
    assert_eq!(
        ask(&mut app, &thread, "handoff", &shown),
        Err("daily_stop".to_owned())
    );
    assert_eq!(app.requests("openai").len(), sent);
    assert_eq!(spent(&mut app), now);
    app.limits(json!("off"), json!(now + most));
    app.replies(&["Go on."]);
    ask(&mut app, &thread, "handoff", &shown).expect("writes");
    assert_eq!(app.requests("openai").len(), sent + 1);
}

/// What the user was shown is the most it can cost. If that is not so any more
/// it is not sent.
#[test]
fn merge_draft_price_shown() {
    let engine = start();
    let mut app = Follower::enter(&engine);
    let (room, thread) = thread(&mut app);
    let sent = app.requests("openai").len();
    let changed = Err("price_changed".to_owned());
    let shown = price(&mut app, &thread, "recap");
    let most = shown.as_u64().expect("a number");
    assert!(most > 0);
    assert_eq!(app.requests("openai").len(), sent);
    for less in [json!(0), json!(most - 1), Value::Null] {
        assert_eq!(ask(&mut app, &thread, "recap", &less), changed);
    }
    // Another thread came back to it, so it is longer now.
    let page = app.page_in(&room.session, &thread);
    let from = workspace::id(&page["messages"][1]);
    let inner = app.fork(&room.session, Some(&thread), &from);
    app.talk(&room.session, Some(&inner), &"word ".repeat(50), &["Ok."]);
    app.merge(&inner, json!({"mode": "full"})).expect("merges");
    assert_eq!(ask(&mut app, &thread, "recap", &shown), changed);
    let shown = price(&mut app, &thread, "recap");
    // The model got dearer.
    let dear = json!({
        "provider": "openai", "model": MODEL, "input": 2_000_000, "output": 2_000_000,
        "cache_read": 2_000_000, "cache_write": 2_000_000,
    });
    app.run("price.set", dear);
    assert_eq!(ask(&mut app, &thread, "recap", &shown), changed);
    // Cheaper is fine.
    let shown = price(&mut app, &thread, "recap");
    app.cheap("openai", MODEL);
    app.replies(&["Beans."]);
    ask(&mut app, &thread, "recap", &shown).expect("writes");
    // The one in the other thread and this one.
    assert_eq!(app.requests("openai").len(), sent + 2);

    // A model that nobody knows the price of: the user is told that.
    app.run(
        "agent.update",
        json!({"id": room.agents[0], "model": "no-such-model"}),
    );
    app.replies(&["Hm."]);
    app.say_in(&room.session, &thread, "@ana and you?");
    app.until("burst.finished");
    let shown = price(&mut app, &thread, "recap");
    assert_eq!(shown, Value::Null);
    assert_eq!(ask(&mut app, &thread, "recap", &json!(u64::MAX)), changed);
    app.replies(&["Beans."]);
    ask(&mut app, &thread, "recap", &shown).expect("writes");
    // With a limit on, nothing without a price is sent at all.
    app.limits(json!("off"), json!(1_000_000));
    assert_eq!(
        ask(&mut app, &thread, "recap", &shown),
        Err("price_unknown".to_owned())
    );
}

#[test]
fn merge_draft_edited() {
    let engine = start();
    let mut app = Follower::enter(&engine);
    let (room, said) = app.started(&["ana"]);
    let session = room.session.as_str();
    let last = |app: &mut Follower| {
        let rows = app.query(
            "SELECT json_extract(payload, '$.data.draft_edited') FROM events
             WHERE kind IN ('thread.merged', 'thread.handed_off') ORDER BY seq DESC LIMIT 1",
        );
        rows[0][0].clone()
    };
    for (mode, kind) in [("recap", "recap"), ("handoff", "handoff")] {
        for (text, edited) in [("Beans.", "0"), ("Beans!", "1"), ("Beans. ", "1")] {
            let thread = app.fork(session, None, &said[1]);
            app.talk(session, Some(&thread), "Beans or peas?", &["Beans."]);
            let draft = draft(&mut app, &thread, kind, "Beans.");
            confirm(&mut app, &thread, &draft, mode, text);
            assert_eq!(last(&mut app), edited);
        }
    }
    // The last one of several is what counts.
    let thread = app.fork(session, None, &said[1]);
    app.talk(session, Some(&thread), "Beans or peas?", &["Beans."]);
    draft(&mut app, &thread, "recap", "Beans.");
    let second = draft(&mut app, &thread, "recap", "Peas.");
    confirm(&mut app, &thread, &second, "recap", "Beans.");
    assert_eq!(last(&mut app), "1");

    // There was one, but the engine that knew it is gone.
    let thread = app.fork(session, None, &said[1]);
    app.talk(session, Some(&thread), "Beans or peas?", &["Beans."]);
    let draft = draft(&mut app, &thread, "recap", "Beans.");
    let engine = crash_and_restart(engine);
    let mut app = Follower::enter(&engine);
    confirm(&mut app, &thread, &draft, "recap", "Beans.");
    assert_eq!(last(&mut app), "null");
}

/// A thread does not end while something is being written from it.
#[test]
fn merge_draft_of_what_is_there() {
    let engine = start();
    let mut app = Follower::enter(&engine);
    let mut other = Follower::enter(&engine);
    let (room, thread) = thread(&mut app);
    let gone = app.page_in(&room.session, &thread)["messages"][0]["id"].clone();
    let shown = price(&mut app, &thread, "recap");
    app.script("openai", json!([{"text": ["Beans"], "open": true}]));
    let params = json!({"id": thread, "kind": "recap", "shown_micro_usd": shown});
    let asked = other.send("thread.merge.draft", params);
    app.until("call.started");
    assert_eq!(
        app.code("message.purge", json!({"id": gone})),
        "session_busy"
    );
    // Something else is said meanwhile, so the draft is out of date.
    app.script("openai", json!([{"text": ["Peas."]}]));
    app.say_in(&room.session, &thread, "Sure?");
    app.until("burst.finished");
    app.more("openai", json!({}));
    let late = other.answer(asked)["result"].clone();
    assert_eq!(late["value"]["text"], "Beans");
    // A newer preview does not make it newer.
    let shown = app.call("thread.merge.preview", json!({"id": thread}));
    let click = |seq: &Value, draft: &Value| {
        json!({
            "id": thread, "seq": seq, "how": {
                "mode": "recap", "text": "Beans", "draft_id": draft["value"]["draft_id"],
            },
        })
    };
    for seq in [&late["seq"], &shown["seq"]] {
        let code = app.code("thread.merge.confirm", click(seq, &late));
        assert_eq!(code, "merge_stale");
    }
    // The same when what it repeats was deleted: it would be back.
    let repeats = draft(&mut app, &thread, "recap", "Beans");
    app.value("message.purge", json!({"id": gone}));
    let shown = app.call("thread.merge.preview", json!({"id": thread}));
    let code = app.code("thread.merge.confirm", click(&shown["seq"], &repeats));
    assert_eq!(code, "merge_stale");
    let fresh = draft(&mut app, &thread, "recap", "Beans");
    app.value("thread.merge.confirm", click(&fresh["seq"], &fresh));
}
