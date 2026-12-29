//! Messages, replies and their order, over the real socket.

mod chat;
mod common;
mod delivery;
mod workspace;

use std::collections::BTreeSet;

use chat::{Talk, blocks, start, start_with};
use common::{is_of_the_chat, temp_dir};
use delivery::Follower;
use goober_chat::abilities::WITHOUT_FILES;
use serde_json::{Value, json};
use workspace::{App, Canary, id};

fn ids(app: &mut Follower, sql: &str) -> Vec<String> {
    app.query(sql).into_iter().flatten().collect()
}

/// Whether the blocks of one request begin with all blocks of another.
fn begins_with(later: &Value, earlier: &Value) -> bool {
    let (later, earlier) = (blocks(later), blocks(earlier));
    later.len() > earlier.len() && later[..earlier.len()] == earlier[..]
}

#[test]
fn chat_flow() {
    let dir = temp_dir();
    let engine = start_with(dir, |command| {
        command.env("GOOBER_LOG", "trace");
    });
    let mut app = Follower::enter(&engine);
    let room = app.room(&["ana", "ben"]);
    app.no_limits();
    let said: Vec<_> = (0..3).map(|_| Canary::new().0).collect();
    app.script(
        "openai",
        json!([{"text": [said[1], " one"]}, {"text": [said[2], " two"]}]),
    );
    app.subscribe(0);
    let text = format!("{} @ben @ana", said[0]);
    let message = app.say(&room.session, &text);

    // Ben was named first. Each reply is announced, comes in pieces that join
    // up, and is stored.
    let mut deltas = Vec::new();
    let mut started = Vec::new();
    loop {
        let pushed = app.next();
        match pushed["kind"].as_str().expect("a kind") {
            "turn.started" => started.push(pushed["data"]["agent_id"].clone()),
            "message.delta" => deltas.push(pushed["payload"].clone()),
            "burst.finished" => break,
            _ => {}
        }
    }
    assert_eq!(started, [json!(room.agents[1]), json!(room.agents[0])]);
    let pieces: Vec<_> = deltas.iter().map(|it| (&it["at"], &it["text"])).collect();
    let after = json!(said[1].len());
    assert_eq!(
        pieces,
        [
            (&json!(0), &json!(said[1])),
            (&after, &json!(" one")),
            (&json!(0), &json!(said[2])),
            (&after, &json!(" two")),
        ]
    );
    assert!(deltas.iter().all(|it| it["session_id"] == *room.session));

    let page = app.page(&room.session);
    let messages = page["messages"].as_array().expect("a list");
    assert_eq!(
        app.lines(&room.session),
        [
            format!("user: {text}"),
            format!("agent: {} one", said[1]),
            format!("agent: {} two", said[2]),
        ]
    );
    assert_eq!(messages[0]["id"], *message);
    assert_eq!(messages[1]["agent_id"], *room.agents[1]);
    assert_eq!(deltas[0]["message_id"], messages[1]["id"]);
    assert_eq!(
        messages[2]["cost"],
        json!({"micro_usd": 110, "basis": "measured"})
    );
    assert_eq!(messages[0]["cost"], Value::Null);
    assert_eq!(page["waiting"], json!([]));
    assert_eq!(page["burst"], Value::Null);
    let one = app.call("message.get", json!({"id": message}));
    assert_eq!(one["value"], messages[0]);

    // Ana was shown Ben's reply, and Ben was not shown hers.
    let requests = app.requests("openai");
    assert_eq!(requests.len(), 2);
    assert_eq!(blocks(&requests[0]), [format!("user: [@user]: {text}")]);
    assert_eq!(
        blocks(&requests[1])[1],
        format!("user: [@ben]: {} one", said[1])
    );

    // No event and no log line holds any of it, and the tables can be made again
    // from the events.
    let events = ids(&mut app, "SELECT kind || entity_id || payload FROM events");
    for text in &said {
        assert!(!events.iter().any(|event| event.contains(text)));
        assert!(!engine.log().contains(text));
    }
    assert!(engine.log().contains("answered"), "the log was on");
    assert_eq!(app.call("test.rebuild", json!({})), true);
}

#[test]
fn chat_stop() {
    let engine = start();
    let mut app = Follower::enter(&engine);
    let room = app.room(&["ana", "ben"]);
    app.no_limits();
    // Ana asks Ben, who was asked by the user as well.
    app.script(
        "openai",
        json!([{"text": ["Let me ", "ask @ben"], "open": true}]),
    );
    app.subscribe(0);
    app.say(&room.session, "@ana @ben go");
    app.until_text("ask @ben");
    let waiting = app.say(&room.session, "@ana never mind");
    let burst = app.page(&room.session)["burst"].clone();
    assert_eq!(burst["state"], "running");

    app.replies(&["Fine."]);
    let stopped = app.value("burst.stop", json!({"id": burst["id"]}));
    assert_eq!(stopped["state"], "stopped");
    // What there was is stored by the time the answer comes. Ben never was
    // asked. The message that waited has its turn now.
    app.until("burst.stopped");
    app.until("burst.finished");
    assert_eq!(
        app.lines(&room.session),
        [
            "user: @ana @ben go",
            "agent: Let me ask @ben (interrupted: stopped)",
            "user: @ana never mind",
            "agent: Fine.",
        ]
    );
    let requests = app.requests("openai");
    assert_eq!(requests.len(), 2);
    assert!(begins_with(&requests[1], &requests[0]));
    let message = app.value("message.get", json!({"id": waiting}));
    assert_eq!(message["state"], "complete");

    // Stopping what is over changes nothing.
    let seq = app.page(&room.session)["seq"].clone();
    let again = app.value("burst.stop", json!({"id": burst["id"]}));
    assert_eq!(again, stopped);
    assert_eq!(app.page(&room.session)["seq"], seq);
    assert_eq!(
        app.code("burst.stop", json!({"id": "x"})),
        "burst_not_found"
    );
    assert_eq!(app.call("test.rebuild", json!({})), true);
}

/// Stopped before its first word, a reply has no text and nobody is shown it.
#[test]
fn chat_stop_before_the_first_word() {
    let engine = start();
    let mut app = Follower::enter(&engine);
    let room = app.room(&["ana"]);
    app.no_limits();
    app.script("openai", json!([{"open": true}, {"text": ["Yes."]}]));
    app.subscribe(0);
    app.say(&room.session, "Hello?");
    app.until("turn.started");
    let burst = app.page(&room.session)["burst"]["id"].clone();
    app.value("burst.stop", json!({"id": burst}));
    app.say(&room.session, "Are you there?");
    app.until("burst.finished");
    assert_eq!(
        app.lines(&room.session),
        [
            "user: Hello?",
            "agent: - (interrupted: stopped)",
            "user: Are you there?",
            "agent: Yes.",
        ]
    );
    let requests = app.requests("openai");
    assert_eq!(
        blocks(&requests[1]),
        ["user: [@user]: Hello?", "user: [@user]: Are you there?"]
    );
}

#[test]
fn chat_concurrent_send() {
    let engine = start();
    let mut app = Follower::enter(&engine);
    let mut other = Follower::enter(&engine);
    let room = app.room(&["ana", "ben"]);
    app.no_limits();
    // Three turns, and Ana has two of them.
    app.script(
        "openai",
        json!([
            {"text": ["One. @ben?"], "open": true},
            {"text": ["Two. @ana?"]},
            {"text": ["Three."]},
            {"text": ["Four."]},
            {"text": ["Five."]},
        ]),
    );
    app.subscribe(0);
    app.say(&room.session, "@ana first");
    app.until_text("@ben?");

    // Sent by somebody else meanwhile: stored at once, in the order they came,
    // without a place.
    let second = other.say(&room.session, "@ana second");
    let third = app.say(&room.session, "@ben third");
    let page = other.page(&room.session);
    let waiting = page["waiting"].as_array().expect("a list").clone();
    assert_eq!([&waiting[0]["id"], &waiting[1]["id"]], [&second, &third]);
    for message in &waiting {
        assert_eq!(message["state"], "queued");
        assert_eq!(message["place"], Value::Null);
    }
    assert_eq!(page["burst"]["state"], "running");
    let burst = page["burst"]["id"].clone();

    app.more("openai", json!({}));
    for _ in 0..3 {
        app.until("burst.finished");
    }
    let lines = app.lines(&room.session);
    assert_eq!(
        lines,
        [
            "user: @ana first",
            "agent: One. @ben?",
            "agent: Two. @ana?",
            "agent: Three.",
            "user: @ana second",
            "agent: Four.",
            "user: @ben third",
            "agent: Five.",
        ]
    );
    // The rule that other readers of the database go by.
    let read = ids(
        &mut app,
        "SELECT c.body FROM message AS m JOIN content AS c ON c.id = m.body_content_id
         WHERE placed_seq IS NOT NULL ORDER BY placed_seq, m.created_seq",
    );
    assert_eq!(read.len(), 8);
    assert!(
        lines
            .iter()
            .zip(&read)
            .all(|(line, text)| line.ends_with(text))
    );
    let hops = app.value("burst.get", json!({"id": burst}))["hops"].clone();
    assert_eq!(hops, 2);

    // Each agent's view only ever grows at its end. A message that waits is in
    // nobody's.
    let requests = app.requests("openai");
    let (ana, ben) = ([0, 2, 3], [1, 4]);
    for turns in [&ana[..], &ben[..]] {
        for pair in turns.windows(2) {
            assert!(begins_with(&requests[pair[1]], &requests[pair[0]]));
        }
    }
    assert!(!blocks(&requests[2]).concat().contains("second"));
    assert_eq!(app.call("test.rebuild", json!({})), true);
}

/// Whoever follows this rule has the text without a gap or a repeat: subscribe,
/// then ask for the messages, and put each piece where it belongs.
struct Reader {
    text: String,
}

impl Reader {
    fn add(&mut self, delta: &Value) {
        let have = self.text.encode_utf16().count() as u64;
        let at = delta["at"].as_u64().expect("a number");
        assert!(at <= have, "a gap: {at} after {have}");
        let piece = delta["text"].as_str().expect("a text");
        // What it has already: all of the piece, or none of it.
        if at == have {
            self.text.push_str(piece);
        } else {
            assert!(at + piece.encode_utf16().count() as u64 <= have);
        }
    }
}

#[test]
fn chat_join_mid_stream() {
    let engine = start();
    let mut app = Follower::enter(&engine);
    let room = app.room(&["ana"]);
    app.no_limits();
    // Characters that JavaScript counts as two, and some that it counts as one.
    let pieces: Vec<_> = (0..200).map(|it| format!("{it}\u{1F33F}é ")).collect();
    app.script("openai", json!([{"text": [pieces[0]], "open": true}]));
    app.subscribe(0);
    app.say(&room.session, "Count");
    app.until_text(&pieces[0]);

    let (mut late, mut sent) = (Vec::new(), Vec::new());
    for (number, piece) in pieces.iter().enumerate().skip(1) {
        // Not waited for, so clients join at any moment in between.
        sent.push(app.send(
            "fake.more",
            json!({"provider": "openai", "text": [piece], "open": true}),
        ));
        if number % 40 == 0 {
            let mut client = Follower::enter(&engine);
            client.subscribe(0);
            let page = client.page(&room.session);
            let reply = &page["messages"][1];
            assert_eq!(reply["state"], "streaming");
            let text = reply["body"]["text"].as_str().expect("a text").to_owned();
            assert!(text.starts_with(&pieces[0]));
            late.push((client, Reader { text }));
        }
        // A client that never reads is not written to for ever.
        if number % 10 == 0 || number + 1 == pieces.len() {
            for request in sent.drain(..) {
                assert!(app.answer(request)["error"].is_null());
            }
        }
    }
    app.more("openai", json!({}));
    for (mut client, mut reader) in late {
        loop {
            let pushed = client.next();
            match pushed["kind"].as_str() {
                Some("message.delta") => reader.add(&pushed["payload"]),
                Some("message.completed") => break,
                _ => {}
            }
        }
        assert_eq!(reader.text, pieces.concat());
        // And the stored one is the same.
        let page = client.page(&room.session);
        assert_eq!(page["messages"][1]["body"]["text"], reader.text);
    }
}

#[test]
fn chat_stuck_provider() {
    let engine = start();
    let mut app = Follower::enter(&engine);
    let room = app.room(&["ana@anthropic", "ben@fireworks"]);
    let other = app.session(&room.project);
    app.no_limits();
    app.script("anthropic", json!([{"open": true}]));
    app.script(
        "fireworks",
        json!([{"text": ["Here."]}, {"text": ["Still here."]}]),
    );
    app.subscribe(0);
    app.say(&room.session, "@ana are you there?");
    app.until("turn.started");
    // Another session goes on, also with a second client, while this one waits.
    app.say(&other, "@ben and you?");
    app.until("burst.finished");
    Follower::enter(&engine).say(&other, "@ben now?");
    app.until("burst.finished");
    assert_eq!(
        app.lines(&other).last().expect("a line"),
        "agent: Still here."
    );
    assert_eq!(
        app.lines(&room.session),
        ["user: @ana are you there?", "agent:  (streaming)"]
    );
}

#[test]
fn chat_agents_ask_each_other_only_so_often() {
    let engine = start();
    let mut app = Follower::enter(&engine);
    let room = app.room(&["ana", "ben"]);
    app.no_limits();
    app.replies(&["@ben?", "@ana?", "@ben?", "@ana?", "Good."]);
    app.subscribe(0);
    app.say(&room.session, "@ana go");
    app.until("burst.finished");
    let page = app.page(&room.session);
    let last = &page["messages"][5];
    assert_eq!(last["author"], "system");
    assert_eq!(last["note"], "halted");
    let notice = last["body"]["text"].as_str().expect("a text");
    assert!(notice.starts_with("ana did not reply again."), "{notice}");
    // The agents see it too.
    app.say(&room.session, "@ana and now?");
    app.until("burst.finished");
    let requests = app.requests("openai");
    assert_eq!(requests.len(), 5);
    assert_eq!(blocks(&requests[4])[5], format!("user: [Goober]: {notice}"));
}

#[test]
fn chat_provider_errors() {
    let engine = start();
    let mut app = Follower::enter(&engine);
    let room = app.room(&["ana", "ben@anthropic", "kim@fireworks"]);
    app.no_limits();
    app.script(
        "openai",
        json!([{"error": {"code": "rate_limited", "retry_after_ms": 30_000}}]),
    );
    app.script(
        "anthropic",
        json!([{"text": ["Half, @ana"], "error": {"code": "provider_failed", "status": 502}}]),
    );
    app.script("fireworks", json!([{"error": {"code": "auth"}}]));
    app.subscribe(0);
    // One agent's trouble does not keep the next one from its turn.
    app.say(&room.session, "@ana @ben @kim go");
    app.until("burst.finished");
    let page = app.page(&room.session);
    let messages = page["messages"].as_array().expect("a list");
    assert_eq!(
        app.lines(&room.session)[1..],
        [
            "agent: - (interrupted: rate_limited)",
            "agent: Half, @ana (interrupted: provider_failed)",
            "agent: - (interrupted: auth)",
        ]
    );
    let retry_at = messages[1]["end"]["retry_at"].as_i64().expect("a time");
    let waits = retry_at - messages[1]["created_at"].as_i64().expect("a time");
    assert!(waits >= 30_000, "{waits}");
    assert_eq!(messages[2]["end"]["status"], 502);
    // A refusal is free. A reply that broke off may not be, and then counts
    // with the most it can have cost.
    assert_eq!(messages[1]["cost"], Value::Null);
    assert_eq!(messages[2]["cost"]["basis"], "estimated");
    assert_eq!(app.number("SELECT count(*) FROM usage_event"), 1);
    // Half a reply asks nobody.
    assert_eq!(app.requests("openai").len(), 1);
}

/// No key is not the same as a refused one: the request never left.
#[test]
fn chat_without_a_key() {
    let engine = start();
    let mut app = Follower::enter(&engine);
    let params = json!({
        "handle": "lee", "name": "Lee", "provider": "openai", "model": "x",
    });
    let lee = id(&app.value("agent.create", params)["agent"]);
    let channel = app.channel(&[&lee]);
    let (_dir, path) = workspace::folders();
    let project = id(&app.folder(&channel, "Pond", &path));
    let session = app.session(&project);
    app.no_limits();
    app.subscribe(0);
    app.say(&session, "Hello");
    let waiting = app.until("burst.waiting");
    assert_eq!(waiting["data"]["code"], "no_key");
    assert_eq!(app.requests("openai").len(), 0);
    // It goes on once there is one.
    app.call(
        "secrets.set",
        json!({"provider": "openai", "key": "fake-key"}),
    );
    app.replies(&["Hi."]);
    let question = app.page(&session)["burst"]["question"]["id"].clone();
    let burst = json!({"id": waiting["entity_id"], "question": question});
    app.value("burst.continue", burst);
    app.until("burst.finished");
    assert_eq!(app.lines(&session), ["user: Hello", "agent: Hi."]);
}

#[test]
fn profile_edit_note() {
    let engine = start();
    let mut app = Follower::enter(&engine);
    app.value(
        "profile.update",
        json!({"name": "Pat Doe", "about": "I garden."}),
    );
    let room = app.room(&["ana"]);
    app.no_limits();
    app.replies(&["1", "2", "3", "4", "5"]);
    app.subscribe(0);
    let say = |app: &mut Follower, text: &str| {
        app.say(&room.session, text);
        app.until("burst.finished");
    };
    say(&mut app, "One");
    app.value("profile.update", json!({"about": "I sail."}));
    say(&mut app, "Two");
    say(&mut app, "Three");
    app.value("profile.update", json!({"about": ""}));
    say(&mut app, "Four");
    say(&mut app, "Five");

    let requests = app.requests("openai");
    for pair in requests.windows(2) {
        assert!(begins_with(&pair[1], &pair[0]));
        assert_eq!(pair[0]["system"], pair[1]["system"]);
    }
    let about = "About @Pat-Doe, in their own words:\nI garden.";
    assert_eq!(requests[0]["system"][0], about);
    let changed = |to: &str| {
        format!("user: [Goober]: @Pat-Doe changed the text about themselves. It now reads:\n{to}")
    };
    assert_eq!(
        blocks(&requests[4]),
        [
            "user: [@Pat-Doe]: One".to_owned(),
            "assistant: 1".to_owned(),
            "user: [@Pat-Doe]: Two".to_owned(),
            changed("I sail."),
            "assistant: 2".to_owned(),
            "user: [@Pat-Doe]: Three".to_owned(),
            "assistant: 3".to_owned(),
            "user: [@Pat-Doe]: Four".to_owned(),
            changed("(This message has no text.)"),
            "assistant: 4".to_owned(),
            "user: [@Pat-Doe]: Five".to_owned(),
        ]
    );

    // The note shows the profile's text and has no copy of it.
    let sql = "SELECT count(*) FROM content WHERE body = 'I sail.'";
    assert_eq!(app.number(sql), 1);
    let page = app.page(&room.session);
    let note = &page["messages"][3];
    assert_eq!(
        (&note["note"], &note["author"]),
        (&json!("profile"), &json!("system"))
    );
    assert_eq!(
        app.code("message.purge", json!({"id": note["id"]})),
        "profile_text"
    );
    assert_eq!(app.call("test.rebuild", json!({})), true);
}

/// The whole view of both agents, before and after one of them and the user got
/// new names.
#[test]
fn followups_names() {
    let engine = start();
    let mut app = Follower::enter(&engine);
    app.value("profile.update", json!({"name": "Pat"}));
    let room = app.room(&["ana", "ben"]);
    app.no_limits();
    app.replies(&["Beans.", "Peas.", "Corn.", "Figs."]);
    app.subscribe(0);
    app.say(&room.session, "@ana @ben What grows here?");
    app.until("burst.finished");
    app.value(
        "agent.update",
        json!({"id": room.agents[0], "handle": "olive"}),
    );
    app.value("profile.update", json!({"call_me": "Doc"}));
    app.say(&room.session, "@olive @ben And there?");
    app.until("burst.finished");

    let requests = app.requests("openai");
    let golden = |own: usize| {
        let said = [
            ("[@Pat]: ", "@ana @ben What grows here?"),
            ("[@ana]: ", "Beans."),
            ("[@ben]: ", "Peas."),
            ("[@Doc]: ", "@olive @ben And there?"),
            ("[@olive]: ", "Corn."),
        ];
        let lines = said.iter().enumerate().map(|(number, (tag, text))| {
            if number == own {
                format!("assistant: {text}")
            } else {
                format!("user: {tag}{text}")
            }
        });
        lines.collect::<Vec<_>>()
    };
    assert_eq!(blocks(&requests[0]), golden(1)[..1]);
    assert_eq!(blocks(&requests[1]), golden(2)[..2]);
    assert_eq!(blocks(&requests[2]), golden(1)[..4]);
    assert_eq!(blocks(&requests[3]), golden(2));
    // Ben's instructions are the same to the byte, so his cache still holds.
    // Olive is told her new name, and nothing else changed for her.
    assert_eq!(requests[1]["system"], requests[3]["system"]);
    for request in &requests {
        let system = request["system"].as_array().expect("a list");
        // No agent can look at a file, and each of them is told so.
        let told = system.iter().filter(|text| *text == WITHOUT_FILES);
        assert_eq!(told.count(), 1);
    }
    let told = |request: &Value| request["system"].to_string();
    assert!(told(&requests[2]).contains("You are @olive in"));
    assert_eq!(
        told(&requests[2]).replace("@olive", "@ana"),
        told(&requests[0])
    );
}

#[test]
fn followups_short_reply() {
    let engine = start();
    let mut app = Follower::enter(&engine);
    let room = app.room(&["ana"]);
    app.no_limits();
    let long = "x".repeat(200);
    app.script(
        "openai",
        json!([
            {"text": ["Well"], "stop": "max_tokens"},
            {"text": [long], "stop": "max_tokens"},
            {"text": ["Well"]},
        ]),
    );
    app.subscribe(0);
    for _ in 0..3 {
        app.say(&room.session, "Go on");
        app.until("burst.finished");
    }
    let page = app.page(&room.session);
    let reply = |number: usize| &page["messages"][number * 2 + 1];
    assert_eq!(reply(0)["short_reason"], "length_limit");
    assert_eq!(reply(0)["end"]["code"], "max_tokens");
    assert_eq!(reply(0)["state"], "complete");
    assert_eq!(reply(1)["short_reason"], Value::Null);
    assert_eq!(reply(1)["end"]["code"], "max_tokens");
    assert_eq!(reply(2)["short_reason"], Value::Null);
    assert_eq!(reply(2)["end"], Value::Null);
}

/// What a review and the assistant do: choose who replies, whatever the text
/// says.
#[test]
fn chat_chosen_recipients() {
    let engine = start();
    let mut app = Follower::enter(&engine);
    let room = app.room(&["ana", "ben"]);
    app.no_limits();
    app.script("openai", json!([{"text": ["Busy"], "open": true}]));
    app.subscribe(0);
    app.say(&room.session, "@ana go");
    app.until_text("Busy");
    let params = json!({
        "session": room.session, "text": "A quote: @ana, do it", "to": [room.agents[1]],
    });
    // It waits its turn, and who it is for waits with it.
    let sent = app.value("test.send_as_assistant", params.clone());
    assert_eq!(sent["state"], "queued");
    assert_eq!(sent["via_assistant"], true);
    assert_eq!(
        (&sent["kind"], &sent["author"]),
        (&json!("review"), &json!("user"))
    );
    app.replies(&["Looks good."]);
    app.more("openai", json!({}));
    app.until("burst.finished");
    app.until("burst.finished");
    let page = app.page(&room.session);
    assert_eq!(page["messages"][3]["agent_id"], *room.agents[1]);
    assert_eq!(page["messages"].as_array().expect("a list").len(), 4);
    let actor = "SELECT actor FROM events WHERE kind = 'message.queued' ORDER BY seq";
    assert_eq!(ids(&mut app, actor), ["user", "assistant"]);

    app.value("agent.archive", json!({"id": room.agents[1]}));
    assert_eq!(
        app.code("test.send_as_assistant", params),
        "nobody_to_answer"
    );
    assert_eq!(app.call("test.rebuild", json!({})), true);
}

#[test]
fn chat_refusals() {
    let engine = start();
    let mut app = Follower::enter(&engine);
    let room = app.room(&["ana"]);
    app.no_limits();
    let send = |session: &str, text: &str| json!({"session_id": session, "text": text});
    for (session, text, code) in [
        ("x", "Hello", "session_not_found"),
        (room.agents[0].as_str(), "Hello", "session_not_found"),
        (room.session.as_str(), " \n", "message_empty"),
        (room.session.as_str(), &"é".repeat(100_001), "text_too_long"),
    ] {
        assert_eq!(app.code("session.send_message", send(session, text)), code);
    }
    for method in ["message.get", "message.purge"] {
        assert_eq!(
            app.code(method, json!({"id": room.session})),
            "message_not_found"
        );
    }
    assert_eq!(
        app.code("message.list", json!({"session_id": room.project})),
        "session_not_found"
    );
    // The longest one works.
    app.replies(&["Long.", "Bye."]);
    app.subscribe(0);
    app.say(&room.session, &"é".repeat(100_000));
    app.until("burst.finished");

    app.value("session.close", json!({"id": room.session}));
    let refused = app.code("session.send_message", send(&room.session, "More"));
    assert_eq!(refused, "session_closed");
    let other = app.session(&room.project);
    app.value("agent.archive", json!({"id": room.agents[0]}));
    let refused = app.code("session.send_message", send(&other, "Hello"));
    assert_eq!(refused, "nobody_to_answer");
    assert_eq!(app.number("SELECT count(*) FROM message"), 2);
}

/// Calls every method of the chat with text that must not turn up in the log,
/// in an event or in an error, in places where it belongs and where it does not.
#[test]
fn chat_nothing_logged() {
    // The skills of whoever runs this are nobody's business here.
    let home = temp_dir();
    let engine = start_with(temp_dir(), |command| {
        command.env("GOOBER_LOG", "trace").env("HOME", home.path());
    });
    let mut app = Follower::enter(&engine);
    let canary = Canary::new();
    let word = canary.0.as_str();
    let hidden = format!("{word}\u{202e}");
    app.value("profile.update", json!({"name": word, "about": word}));
    let room = app.room(&["ana", "ben"]);
    app.value(
        "agent.update",
        json!({"id": room.agents[0], "persona": word}),
    );
    app.subscribe(0);
    let skills = room.dir.path().join(".claude/skills").join(word);
    std::fs::create_dir_all(&skills).expect("creates");
    let about = format!("---\ndescription: {word}\n---\n{word} $ARGUMENTS");
    std::fs::write(skills.join("SKILL.md"), about).expect("writes");
    let nowhere = json!({"name": word, "place": "claude_skills", "folder_id": word});

    let mut called = BTreeSet::new();
    let mut failures = Vec::new();
    let mut ask = |app: &mut Follower, method: &str, params: Value| {
        called.insert(method.to_owned());
        let answer = app.ask(method, params);
        if answer["error"].is_object() {
            failures.push(answer.to_string());
        }
        answer["result"].clone()
    };
    for (method, params) in [
        (
            "session.send_message",
            json!({"session_id": room.session, "text": word}),
        ),
        (
            "session.send_message",
            json!({"session_id": word, "text": word}),
        ),
        (
            "session.send_message",
            json!({"session_id": room.session, word: word}),
        ),
        ("session.send_waiting", json!({"id": word})),
        ("session.purge", json!({"id": word})),
        ("message.list", json!({"session_id": word})),
        ("message.get", json!({"id": word})),
        ("message.purge", json!({"id": word})),
        ("message.skill", json!({"id": word})),
        ("skill.list", json!({"project_id": word})),
        (
            "skill.measure",
            json!({"project_id": word, "text": word, "skill": nowhere}),
        ),
        (
            "skill.measure",
            json!({"project_id": room.project, "text": format!("/{word}"), "skill": nowhere}),
        ),
        ("burst.get", json!({"id": word})),
        ("burst.stop", json!({"id": word})),
        ("burst.continue", json!({"id": word, "question": 1})),
        (
            "burst.continue",
            json!({"id": room.session, "question": word}),
        ),
        ("limits.set", json!({"burst_ask": word})),
        ("limits.set_plan", json!({"burst_ask": word})),
        ("price.get", json!({"provider": word, "model": word})),
        ("price.get", json!({"provider": "openai", "model": hidden})),
        (
            "price.set",
            json!({"provider": "openai", "model": hidden, "input": 1, "output": 1}),
        ),
        (
            "price.set",
            json!({"provider": "openai", "model": "x", "input": word, "output": 1}),
        ),
        ("provider.test", json!({"provider": word, "model": word})),
        (
            "provider.test",
            json!({"provider": "openai", "model": hidden}),
        ),
        ("usage.session", json!({"id": word})),
        ("context.meter", json!({"session_id": word})),
        (
            "context.meter",
            json!({"session_id": room.session, "thread_id": word}),
        ),
        ("context.meter", json!({"session_id": room.session})),
        (
            "session.send_message",
            json!({"session_id": room.session, "thread_id": word, "text": word}),
        ),
        (
            "message.list",
            json!({"session_id": room.session, "thread_id": word}),
        ),
        (
            "thread.fork",
            json!({"session_id": word, "at_message_id": word, "title": word}),
        ),
        (
            "thread.fork",
            json!({"session_id": room.session, "at_message_id": word, "title": hidden}),
        ),
        ("thread.get", json!({"id": word})),
        ("thread.list", json!({"session_id": word})),
        ("thread.list_open", json!({"session_id": word})),
        ("thread.park", json!({"id": word})),
        ("thread.reopen", json!({"id": word})),
        ("thread.rename", json!({"id": word, "title": word})),
        (
            "thread.rename",
            json!({"id": room.session, "title": hidden}),
        ),
        ("thread.discard", json!({"id": word})),
        ("thread.merge.preview", json!({"id": word})),
        ("thread.merge.draft", json!({"id": word, "kind": word})),
        ("thread.merge.confirm", json!({"id": word, "how": word})),
        (
            "thread.merge.confirm",
            json!({"id": word, "seq": 1, "how": {"mode": "recap", "text": word}}),
        ),
        ("fake.script", json!({"provider": word, "replies": []})),
        (
            "fake.script",
            json!({"replies": [{"error": {"code": word}}]}),
        ),
        ("fake.more", json!({"text": [word]})),
        ("fake.today", json!({"day": word})),
        ("fake.chatgpt", json!({"port": word})),
    ] {
        ask(&mut app, method, params);
    }
    // The same where it works: a reply with it that asks another agent, is
    // saved on the way, stopped, purged and listed.
    for method in ["limits.get", "limits.get_plan"] {
        ask(&mut app, method, json!({}));
    }
    app.no_limits();
    let replies = json!([{"text": [format!("{word} @ben")]}, {"text": [word], "open": true}]);
    ask(
        &mut app,
        "fake.script",
        json!({"provider": "openai", "replies": replies}),
    );
    let list = ask(&mut app, "skill.list", json!({"project_id": room.project}));
    let skill = &list["skills"][0]["skill"];
    assert_eq!(skill["name"], word);
    let text = format!("/{word} @ana {word}");
    let size = json!({"project_id": room.project, "text": text, "skill": skill});
    let size = ask(&mut app, "skill.measure", size);
    let sent = json!({"session_id": room.session, "text": text, "skill": skill});
    let sent = ask(&mut app, "session.send_message", sent);
    assert_eq!(sent["value"]["skill"]["bytes"], size["bytes"]);
    let text = ask(
        &mut app,
        "message.skill",
        json!({"id": sent["value"]["id"]}),
    );
    assert!(canary.is_in(text.to_string().as_bytes()), "{text}");
    app.until("message.part_saved");
    let more = json!({"provider": "openai", "text": [word], "open": true});
    ask(&mut app, "fake.more", more);
    let page = json!({"session_id": room.session});
    let page = ask(&mut app, "message.list", page);
    let burst = page["burst"]["id"].clone();
    for method in ["burst.get", "burst.stop"] {
        ask(&mut app, method, json!({"id": burst}));
    }
    let from = &sent["value"]["id"];
    let thread = json!({"session_id": room.session, "at_message_id": from, "title": word});
    let thread = ask(&mut app, "thread.fork", thread);
    assert_eq!(thread["value"]["title"]["text"], word);
    let thread = &thread["value"]["id"];
    let other = format!("{word} again");
    let title = json!({"id": thread, "title": other});
    let renamed = ask(&mut app, "thread.rename", title);
    assert_eq!(renamed["value"]["title"]["text"], *other);
    for method in ["thread.get", "thread.park", "thread.reopen"] {
        ask(&mut app, method, json!({"id": thread}));
    }
    // A merge, with the word in the thread, in its title, in the draft and in
    // what the user made of it.
    app.replies(&[word, word]);
    let aside = json!({"session_id": room.session, "thread_id": thread, "text": word});
    ask(&mut app, "session.send_message", aside);
    app.until("burst.finished");
    let preview = ask(&mut app, "thread.merge.preview", json!({"id": thread}));
    let price = &preview["value"]["draft"]["recap_micro_usd"];
    let draft = json!({"id": thread, "kind": "recap", "shown_micro_usd": price});
    let draft = ask(&mut app, "thread.merge.draft", draft);
    assert_eq!(draft["value"]["text"], word);
    let merge = json!({
        "id": thread, "seq": draft["seq"], "how": {
            "mode": "recap", "text": other, "draft_id": draft["value"]["draft_id"],
        },
    });
    let merged = ask(&mut app, "thread.merge.confirm", merge.clone());
    assert_eq!(merged["value"]["message"]["body"]["text"], *other);
    ask(&mut app, "thread.merge.confirm", merge);
    ask(&mut app, "thread.discard", json!({"id": thread}));
    for method in ["message.get", "message.purge"] {
        ask(&mut app, method, json!({"id": from}));
    }
    for method in ["session.send_waiting", "usage.session", "session.purge"] {
        ask(&mut app, method, json!({"id": room.session}));
    }
    ask(&mut app, "usage.today", json!({}));
    ask(&mut app, "fake.requests", json!({"provider": "openai"}));
    assert_eq!(app.lines(&room.session)[1], "agent: purged");

    // None was forgotten.
    let described = goober_engine::describe_protocol();
    let methods = described["methods"].as_array().expect("methods").iter();
    let names = methods.map(|method| method["name"].as_str().expect("a name").to_owned());
    let all: BTreeSet<_> = names.filter(|name| is_of_the_chat(name)).collect();
    assert_eq!(called, all);

    assert!(failures.len() > 20, "{}", failures.len());
    for failure in &failures {
        assert!(!canary.is_in(failure.as_bytes()), "{failure}");
        assert!(!failure.contains("\"internal\""), "{failure}");
    }
    for event in ids(&mut app, "SELECT kind || entity_id || payload FROM events") {
        assert!(!canary.is_in(event.as_bytes()), "{event}");
    }
    let log = engine.log();
    assert!(log.contains("DEBUG") && log.contains("session.send_message"));
    assert!(!canary.is_in(log.as_bytes()), "{log}");
}

#[test]
fn chat_pages() {
    let engine = start();
    let mut app = Follower::enter(&engine);
    let room = app.room(&["ana"]);
    app.no_limits();
    app.subscribe(0);
    // Two of these do not fit into one answer.
    let long = "y".repeat(99_000);
    let mut expected = Vec::new();
    for number in 0..8 {
        app.replies(&["ok"]);
        let text = format!("{number}{long}");
        app.say(&room.session, &text);
        app.until("burst.finished");
        expected.extend([format!("user: {text}"), "agent: ok".to_owned()]);
    }
    for limit in [None, Some(3), Some(1)] {
        let mut read: Vec<String> = Vec::new();
        let mut before = Value::Null;
        let mut pages = 0;
        loop {
            let mut params = json!({"session_id": room.session, "before": before});
            if let Some(limit) = limit {
                params["limit"] = limit.into();
            }
            let page = app.call("message.list", params);
            let messages = page["messages"].as_array().expect("a list");
            assert!(messages.len() <= limit.unwrap_or(200) && !messages.is_empty());
            let lines = messages.iter().map(chat::line);
            read = lines.chain(read).collect();
            pages += 1;
            before = page["earlier"].clone();
            if before.is_null() {
                break;
            }
        }
        assert!(read == expected, "with {limit:?}");
        assert!(pages >= 2);
    }
}
