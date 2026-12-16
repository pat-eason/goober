//! Making threads, finding them again, putting them aside, and talking in
//! several at once, over the real socket.

mod chat;
mod common;
mod delivery;
mod workspace;

use chat::{Room, Talk, blocks, crash_and_restart, sqlite3, start, start_in};
use delivery::Follower;
use serde_json::{Value, json};
use workspace::{App, Canary, files_with, id};

const DEPTH: u64 = 16;

fn fork_params(room: &Room, parent: Option<&str>, from: &str) -> Value {
    json!({"session_id": room.session, "parent_thread_id": parent, "at_message_id": from})
}

/// The threads of a session as `title, depth, parent, status`.
fn listed(app: &mut Follower, method: &str, session: &str) -> Vec<String> {
    let page = app.call(method, json!({"session_id": session}));
    assert_eq!(page["next"], Value::Null);
    let threads = page["items"].as_array().expect("a list").clone();
    let title = |thread: &Value| thread["title"]["text"].as_str().unwrap_or("-").to_owned();
    let of = |parent: &Value| threads.iter().find(|thread| thread["id"] == *parent);
    let show = threads.iter().map(|thread| {
        let parent = match &thread["parent_thread_id"] {
            Value::Null => "main".to_owned(),
            parent => of(parent).map_or("not listed".to_owned(), title),
        };
        let status = thread["status"].as_str().expect("a status");
        format!("{}, {}, {parent}, {status}", title(thread), thread["depth"])
    });
    show.collect()
}

/// A room in which something has been said already, and the ids of that: the
/// user's message and the answer.
fn started(app: &mut Follower, agents: &[&str]) -> (Room, Vec<String>) {
    let room = app.room(agents);
    app.no_limits();
    app.subscribe(0);
    app.replies(&["Hello to you."]);
    app.say(&room.session, "Hello.");
    app.until("burst.finished");
    let page = app.page(&room.session);
    let said = page["messages"].as_array().expect("a list").iter();
    (room, said.map(id).collect())
}

#[test]
fn threads_order() {
    let engine = start();
    let mut app = Follower::enter(&engine);
    let (room, said) = started(&mut app, &["ana"]);
    let open = |app: &mut Follower, parent: Option<&str>, from: &str, title: &str| {
        let mut params = fork_params(&room, parent, from);
        params["title"] = title.into();
        app.value("thread.fork", params)
    };
    // The order is that of branching off, not that of the messages.
    let one = open(&mut app, None, &said[1], "one");
    let two = open(&mut app, None, &said[0], "two");
    let three = open(&mut app, None, &said[1], "three");
    let [one, two, three] = [one, two, three].map(|thread| id(&thread));
    app.replies(&["Aside."]);
    let aside = app.say_in(&room.session, &one, "By the way");
    app.until("burst.finished");
    let four = id(&open(&mut app, Some(&one), &aside, "four"));
    let list = |app: &mut Follower| listed(app, "thread.list_open", &room.session);
    let all_open = [
        "one, 1, main, open",
        "two, 1, main, open",
        "three, 1, main, open",
        "four, 2, one, open",
    ];
    assert_eq!(list(&mut app), all_open);

    // Parking and opening again changes the state and nothing else.
    let rows = |app: &mut Follower| {
        let threads = "SELECT id, parent_thread_id, fork_message_id, title_content_id, stack_pos,
                       created_seq FROM thread ORDER BY created_seq";
        let messages = "SELECT id, state, placed_seq FROM message ORDER BY created_seq";
        (app.query(threads), app.query(messages))
    };
    let before = rows(&mut app);
    let parked = app.value("thread.park", json!({"id": one}));
    assert_eq!(parked["status"], "parked");
    assert_eq!(
        app.until("thread.parked")["data"]["session_id"],
        *room.session
    );
    let mut one_parked = all_open;
    one_parked[0] = "one, 1, main, parked";
    assert_eq!(list(&mut app), one_parked);
    let seq = |app: &mut Follower| app.number("SELECT max(seq) FROM events");
    let newest = seq(&mut app);
    // Again is no error and no event.
    assert_eq!(app.value("thread.park", json!({"id": one})), parked);
    assert_eq!(seq(&mut app), newest);
    app.value("thread.reopen", json!({"id": one}));
    assert_eq!(app.until("thread.reopened")["entity_id"], *one);
    assert_eq!(list(&mut app), all_open);
    assert_eq!(rows(&mut app), before);

    // What another service has closed is not in the parking lot, but the list
    // of all threads has it, for the tree that its children hang from.
    app.call("test.close", json!({"id": one, "status": "merged"}));
    assert_eq!(list(&mut app)[2], "four, 2, not listed, open");
    let all = listed(&mut app, "thread.list", &room.session);
    assert_eq!(all[0], "one, 1, main, merged");
    assert_eq!(all[3], "four, 2, one, open");
    for method in ["thread.park", "thread.reopen"] {
        assert_eq!(app.code(method, json!({"id": one})), "thread_closed");
    }
    let refused = app.code("thread.fork", fork_params(&room, Some(&one), &aside));
    assert_eq!(refused, "thread_closed");
    let said = json!({"session_id": room.session, "thread_id": one, "text": "More"});
    assert_eq!(app.code("session.send_message", said), "thread_closed");

    // In pages, and the same after the tables were made again from the log.
    let mut found = Vec::new();
    let mut after = Value::Null;
    loop {
        let params = json!({"session_id": room.session, "limit": 3, "after": after});
        let page = app.call("thread.list", params);
        found.extend(page["items"].as_array().expect("a list").iter().map(id));
        after = page["next"].clone();
        if after.is_null() {
            break;
        }
    }
    assert_eq!(found, [one, two, three, four]);
    assert_eq!(app.call("test.rebuild", json!({})), true);
    assert_eq!(listed(&mut app, "thread.list", &room.session), all);
}

#[test]
fn threads_no_cycles() {
    let engine = start();
    let mut app = Follower::enter(&engine);
    let (room, said) = started(&mut app, &["ana"]);
    let parent = app.fork(&room.session, None, &said[0]);
    let mut chain = vec![parent.clone()];
    for _ in 0..3 {
        app.replies(&["Aside."]);
        let last = chain.last().expect("a thread").clone();
        let aside = app.say_in(&room.session, &last, "By the way");
        app.until("burst.finished");
        chain.push(app.fork(&room.session, Some(&last), &aside));
    }
    let child = chain.last().expect("a thread").clone();

    // With the constraints of the real file, and not through the engine.
    let database = engine.data_dir().join("goober.db");
    let db = rusqlite::Connection::open(database).expect("opens");
    db.busy_timeout(std::time::Duration::from_secs(10))
        .expect("set");
    let refused = |sql: String, why: &str| {
        let err = db.execute_batch(&sql).expect_err("aborts").to_string();
        assert!(err.contains(why), "{err}");
    };
    for to in [
        format!("'{child}'"),
        format!("'{parent}'"),
        "NULL".to_owned(),
    ] {
        refused(
            format!(
                "UPDATE thread SET parent_thread_id = {to} WHERE id = '{}'",
                chain[2]
            ),
            "where a thread branched never changes",
        );
    }
    // One that says it is older than its parent, or as old.
    for seq in ["created_seq - 1", "created_seq"] {
        refused(
            format!(
                "INSERT INTO thread (id, session_id, parent_thread_id, status, created_seq,
                   updated_seq)
                 SELECT 'x', session_id, id, 'open', {seq}, 1 FROM thread WHERE id = '{child}'"
            ),
            "a thread must be newer than its parent",
        );
    }
    drop(db);

    // Whatever is called, every way up ends in the main line.
    for thread in &chain {
        for from in &chain {
            for message in [&said[0], &said[1]] {
                let params = fork_params(&room, Some(from), message);
                assert_eq!(
                    app.code("thread.fork", params),
                    "branch_point_not_in_thread"
                );
            }
        }
        app.value("thread.park", json!({"id": thread}));
        app.value("thread.reopen", json!({"id": thread}));
    }
    let up = "WITH RECURSIVE up (id, steps) AS (
                SELECT id, 1 FROM thread
                UNION ALL
                SELECT t.parent_thread_id, steps + 1 FROM up JOIN thread AS t ON t.id = up.id
                  WHERE t.parent_thread_id IS NOT NULL AND steps < 100)
              SELECT max(steps) FROM up";
    assert_eq!(app.number(up), chain.len() as u64);
}

#[test]
fn threads_depth_limit() {
    let engine = start();
    let mut app = Follower::enter(&engine);
    let (room, said) = started(&mut app, &["ana"]);
    let mut from = said[0].clone();
    let mut parent: Option<String> = None;
    for depth in 1..=DEPTH {
        let params = fork_params(&room, parent.as_deref(), &from);
        let thread = app.value("thread.fork", params);
        assert_eq!(thread["depth"], depth);
        let thread = id(&thread);
        app.replies(&["Aside."]);
        from = app.say_in(&room.session, &thread, &format!("Depth {depth}"));
        app.until("burst.finished");
        parent = Some(thread);
    }
    let count = "SELECT count(*) FROM thread";
    assert_eq!(app.number(count), DEPTH);
    let events = app.number("SELECT max(seq) FROM events");
    let refused = app.code("thread.fork", fork_params(&room, parent.as_deref(), &from));
    assert_eq!(refused, "thread_depth_limit");
    assert_eq!(app.number(count), DEPTH);
    assert_eq!(app.number("SELECT max(seq) FROM events"), events);
    // The deepest one works like any other, and has all that is above it.
    let request = app.requests("openai").pop().expect("a request");
    let seen = blocks(&request);
    assert_eq!(seen.len() as u64, 1 + DEPTH);
    for depth in 1..=DEPTH {
        assert_eq!(
            seen[depth as usize],
            format!("user: [@user]: Depth {depth}")
        );
    }
    // It is for depth only: there can be more beside it.
    let from = said[1].clone();
    app.fork(&room.session, None, &from);
}

#[test]
fn threads_nested_fork() {
    let engine = start();
    let mut app = Follower::enter(&engine);
    let (room, said) = started(&mut app, &["ana"]);
    let parent = app.fork(&room.session, None, &said[1]);
    app.replies(&["Aside."]);
    let aside = app.say_in(&room.session, &parent, "By the way");
    app.until("burst.finished");
    let child = app.value("thread.fork", fork_params(&room, Some(&parent), &aside));
    assert_eq!(child["parent_thread_id"], *parent);
    assert_eq!(child["fork_message_id"], *aside);
    let place = app.value("message.get", json!({"id": aside}))["place"].clone();
    assert_eq!(child["fork_place"], place);
    assert_eq!(app.value("thread.get", json!({"id": child["id"]})), child);

    // Only in the part that the thread inherited, or the other way round.
    let count = app.number("SELECT count(*) FROM thread");
    for (line, message) in [
        (Some(&*parent), &said[1]),
        (Some(&*parent), &said[0]),
        (None, &aside),
        (child["id"].as_str(), &aside),
    ] {
        let refused = app.code("thread.fork", fork_params(&room, line, message));
        assert_eq!(refused, "branch_point_not_in_thread");
    }
    // Things of another session, and things that are not there.
    let other = app.session(&room.project);
    let elsewhere = |parent: Value, message: &str| json!({"session_id": other, "parent_thread_id": parent, "at_message_id": message});
    for (params, code) in [
        (elsewhere(Value::Null, &said[0]), "message_not_found"),
        (elsewhere(json!(parent), &aside), "thread_not_found"),
        (fork_params(&room, None, "x"), "message_not_found"),
        (fork_params(&room, Some("x"), &aside), "thread_not_found"),
        (fork_params(&room, None, &room.session), "message_not_found"),
        (
            json!({"session_id": "x", "at_message_id": said[0]}),
            "session_not_found",
        ),
    ] {
        assert_eq!(app.code("thread.fork", params), code);
    }
    for (method, params) in [
        (
            "session.send_message",
            json!({"session_id": other, "thread_id": parent, "text": "Hi"}),
        ),
        (
            "message.list",
            json!({"session_id": other, "thread_id": parent}),
        ),
        ("thread.get", json!({"id": room.session})),
        ("thread.park", json!({"id": "x"})),
    ] {
        assert_eq!(app.code(method, params), "thread_not_found");
    }
    app.value("session.close", json!({"id": room.session}));
    let refused = app.code("thread.fork", fork_params(&room, None, &said[0]));
    assert_eq!(refused, "session_closed");
    assert_eq!(app.number("SELECT count(*) FROM thread"), count);
}

/// Everything that agents are shown can be branched from, once it is done.
#[test]
fn threads_branch_points() {
    let engine = start();
    let mut app = Follower::enter(&engine);
    let (room, said) = started(&mut app, &["ana", "ben"]);
    // Being written, and waiting for its turn.
    app.script("openai", json!([{"text": ["Half an "], "open": true}]));
    let asked = app.say(&room.session, "@ana @ben and now?");
    app.until_text("Half an ");
    let waiting = app.say(&room.session, "@ana and then?");
    let writing = id(&app.page(&room.session)["messages"][3]);
    let code = |app: &mut Follower, message: &str| {
        app.code("thread.fork", fork_params(&room, None, message))
    };
    assert_eq!(code(&mut app, &writing), "branch_point_not_ready");
    assert_eq!(code(&mut app, &waiting), "branch_point_not_ready");
    // The message it answers is done, so the middle of a burst is no obstacle.
    let middle = app.fork(&room.session, None, &asked);

    // What broke off with some text is done too, and one without any is nothing.
    app.more("openai", json!({"error": {"code": "unreachable"}}));
    app.script(
        "openai",
        json!([{"error": {"code": "rate_limited"}}, {"text": ["Well."]}]),
    );
    app.until("burst.finished");
    app.until("burst.finished");
    let page = app.page(&room.session);
    let lines = app.lines(&room.session);
    assert_eq!(lines[3], "agent: Half an  (interrupted: unreachable)");
    assert_eq!(lines[4], "agent: - (interrupted: rate_limited)");
    let empty = id(&page["messages"][4]);
    assert_eq!(code(&mut app, &empty), "branch_point_empty");
    let broken = app.fork(&room.session, None, &writing);
    app.value("message.purge", json!({"id": said[0]}));
    let purged = app.fork(&room.session, None, &said[0]);

    app.replies(&["1", "2", "3"]);
    let mut shown = |thread: &str| {
        app.say_in(&room.session, thread, "@ana go on");
        app.until("burst.finished");
        let request = app.requests("openai").pop().expect("a request");
        blocks(&request)
    };
    let go_on = "user: [@user]: @ana go on".to_owned();
    let gone = "user: [@user]: (This message was deleted.)".to_owned();
    let hello = "assistant: Hello to you.".to_owned();
    let now = "user: [@user]: @ana @ben and now?".to_owned();
    let half = "assistant: Half an".to_owned();
    assert_eq!(shown(&purged), [gone.clone(), go_on.clone()]);
    let up_to_now = [gone, hello, now];
    assert_eq!(
        shown(&middle),
        [&up_to_now[..], std::slice::from_ref(&go_on)].concat()
    );
    assert_eq!(shown(&broken), [&up_to_now[..], &[half, go_on]].concat());
}

/// A reply has its place before its text. Something that came into the
/// conversation after that place cannot be branched from until the reply is
/// done, because the thread would begin without it now and with it later.
#[test]
fn threads_never_begin_with_something_unfinished() {
    let engine = start();
    let mut app = Follower::enter(&engine);
    let (room, said) = started(&mut app, &["ana"]);
    app.script("openai", json!([{"text": ["Let me "], "open": true}]));
    let asked = app.say(&room.session, "Go on");
    app.until_text("Let me ");
    let branch = app.call(
        "test.branch",
        json!({"session": room.session, "from": said[1], "text": "Aside", "recap": "A recap"}),
    );
    let recap = branch["recap"].as_str().expect("an id").to_owned();
    let params = fork_params(&room, None, &recap);
    assert_eq!(
        app.code("thread.fork", params.clone()),
        "branch_point_not_ready"
    );
    // Whoever wants the end of the conversation gets what is before the reply.
    app.replies(&["Because."]);
    let review = json!({
        "session": room.session, "title": "Review", "text": "Why?", "to": room.agents,
    });
    let at_the_end = app.call("test.review", review);
    app.until("burst.finished");
    let at_the_end = app.value("thread.get", json!({"id": at_the_end}));
    assert_eq!(at_the_end["fork_message_id"], *asked);
    app.more("openai", json!({"text": ["see."]}));
    app.until("burst.finished");
    let thread = id(&app.value("thread.fork", params));
    app.replies(&["Fine."]);
    app.say_in(&room.session, &thread, "And?");
    app.until("burst.finished");
    let request = app.requests("openai").pop().expect("a request");
    assert_eq!(blocks(&request)[3], "assistant: Let me see.");
}

#[test]
fn threads_titles_content() {
    let engine = start();
    let mut app = Follower::enter(&engine);
    let (room, said) = started(&mut app, &["ana"]);
    let title = Canary::new();
    let mut params = fork_params(&room, None, &said[0]);
    params["title"] = format!("  {} ", title.0).into();
    let thread = app.value("thread.fork", params.clone());
    assert_eq!(thread["title"], json!({"text": title.0}));
    let rows = app.query(
        "SELECT c.body, c.kind FROM thread AS t JOIN content AS c ON c.id = t.title_content_id",
    );
    assert_eq!(rows, [[title.0.clone(), "title".to_owned()]]);
    // Ids only, in what is pushed and in what is stored.
    let event = app.until("thread.forked");
    assert_eq!(
        event["data"],
        json!({
            "session_id": room.session, "parent_thread_id": null, "fork_message_id": said[0],
        })
    );
    for event in app.query("SELECT kind || entity_id || payload FROM events") {
        assert!(!title.is_in(event[0].as_bytes()), "{event:?}");
    }
    assert!(!title.is_in(engine.log().as_bytes()));
    // The rules are those of a session's title.
    for (bad, code) in [
        ("a\nb".to_owned(), "name_characters"),
        ("a\u{202e}b".to_owned(), "name_characters"),
        ("x".repeat(201), "text_too_long"),
    ] {
        params["title"] = bad.into();
        assert_eq!(app.code("thread.fork", params.clone()), code);
    }
    params["title"] = " ".into();
    assert_eq!(app.value("thread.fork", params)["title"], Value::Null);

    app.value("session.purge", json!({"id": room.session}));
    let purged = app.value("thread.get", json!({"id": thread["id"]}));
    assert_eq!(purged["title"], "purged");
    assert_eq!(files_with(&engine.data_dir(), &[&title]), [""; 0]);
    assert_eq!(app.call("test.rebuild", json!({})), true);
    let purged = app.value("thread.get", json!({"id": thread["id"]}));
    assert_eq!(purged["title"], "purged");
}

/// Parking keeps anything new from being said. What had its turn already goes
/// on to its end, and what waits goes on waiting, also when the thread is open
/// again, until the user says so.
#[test]
fn threads_parked() {
    let engine = start();
    let mut app = Follower::enter(&engine);
    let (room, said) = started(&mut app, &["ana", "ben"]);
    let thread = app.fork(&room.session, None, &said[1]);
    let session = room.session.as_str();
    app.script(
        "openai",
        json!([{"text": ["One "], "open": true}, {"text": ["Two."]}]),
    );
    app.say_in(session, &thread, "@ana @ben count");
    app.until_text("One ");
    let waiting = app.say_in(session, &thread, "@ana and then?");
    app.value("thread.park", json!({"id": thread}));

    let more = json!({"session_id": session, "thread_id": thread, "text": "More"});
    assert_eq!(
        app.code("session.send_message", more.clone()),
        "thread_parked"
    );
    // Nothing of it was stopped, and both replies are there.
    app.more("openai", json!({"text": ["more."]}));
    app.until("burst.finished");
    let lines = [
        "user: @ana @ben count",
        "agent: One more.",
        "agent: Two.",
        "user: @ana and then? (queued)",
    ];
    assert_eq!(app.lines_in(session, &thread), lines);
    // Not even when the user asks for everything that waits, while the main line
    // is not affected at all. A thread from a parked one is not either.
    app.call("session.send_waiting", json!({"id": session}));
    app.replies(&["Here.", "Beside."]);
    app.say(session, "@ana still there?");
    app.until("burst.finished");
    let from = id(&app.page_in(session, &thread)["messages"][0]);
    let beside = app.fork(session, Some(&thread), &from);
    app.say_in(session, &beside, "@ana and here?");
    app.until("burst.finished");
    assert_eq!(app.lines_in(session, &thread), lines);

    let events = "SELECT count(*) FROM events WHERE kind NOT LIKE 'thread.%'";
    let before = app.number(events);
    app.value("thread.reopen", json!({"id": thread}));
    assert_eq!(app.lines_in(session, &thread), lines);
    assert_eq!(app.number(events), before);
    // In its old order: what waited is first.
    app.replies(&["Three.", "Four."]);
    app.say_in(session, &thread, "@ana and more?");
    app.until("burst.finished");
    app.until("burst.finished");
    assert_eq!(
        app.lines_in(session, &thread)[3..],
        [
            "user: @ana and then?",
            "agent: Three.",
            "user: @ana and more?",
            "agent: Four.",
        ]
    );
    let first = app.value("message.get", json!({"id": waiting}));
    assert_eq!(first["state"], "complete");
    assert_eq!(app.call("test.rebuild", json!({})), true);
}

/// Waiting messages of an open thread can be sent without saying anything new,
/// and a question that was open when the thread was parked can be answered.
#[test]
fn threads_parked_with_a_question() {
    let engine = start();
    let mut app = Follower::enter(&engine);
    let (room, said) = started(&mut app, &["ana"]);
    let session = room.session.as_str();
    let thread = app.fork(session, None, &said[1]);
    app.limits(json!(0), json!("off"));
    app.say_in(session, &thread, "Dear?");
    let asked = app.until("burst.waiting");
    assert_eq!(asked["data"]["thread_id"], *thread);
    app.say_in(session, &thread, "And later?");
    app.value("thread.park", json!({"id": thread}));
    let burst = app.page_in(session, &thread)["burst"].clone();
    assert_eq!(burst["thread_id"], *thread);
    app.replies(&["Cheap."]);
    let question = burst["question"]["id"].clone();
    app.value(
        "burst.continue",
        json!({"id": burst["id"], "question": question}),
    );
    assert_eq!(app.until("burst.continued")["data"]["thread_id"], *thread);
    assert_eq!(app.until("burst.finished")["data"]["thread_id"], *thread);
    let lines = ["user: Dear?", "agent: Cheap.", "user: And later? (queued)"];
    assert_eq!(app.lines_in(session, &thread), lines);

    app.no_limits();
    app.value("thread.reopen", json!({"id": thread}));
    app.replies(&["Now."]);
    app.call("session.send_waiting", json!({"id": session}));
    app.until("burst.finished");
    assert_eq!(
        app.lines_in(session, &thread)[2..],
        ["user: And later?", "agent: Now."]
    );
}

/// The main line and two threads talk at once, with the same agent.
#[test]
fn threads_side_by_side() {
    let engine = start();
    let mut app = Follower::enter(&engine);
    let (room, said) = started(&mut app, &["ana@openai", "ben@fireworks", "cho@anthropic"]);
    let session = room.session.as_str();
    let one = app.fork(session, None, &said[1]);
    let two = app.fork(session, None, &said[0]);
    let providers = ["openai", "fireworks", "anthropic"];
    for (provider, text) in providers.iter().zip(["Main", "First", "Second"]) {
        app.script(provider, json!([{"text": [text], "open": true}]));
    }
    app.say(session, "@ana go");
    app.until_text("Main");
    app.say_in(session, &one, "@ben go");
    app.until_text("First");
    app.say_in(session, &two, "@cho go");
    // Each piece says which line it is for.
    let delta = app.until("message.delta")["payload"].clone();
    assert_eq!(
        (&delta["text"], &delta["thread_id"]),
        (&json!("Second"), &json!(two))
    );

    // Each has its own queue, its own burst and its own text so far.
    let next = app.say_in(session, &one, "@ben next");
    let pages = [
        app.page(session),
        app.page_in(session, &one),
        app.page_in(session, &two),
    ];
    for (page, (text, waiting)) in pages.iter().zip([("Main", 0), ("First", 1), ("Second", 0)]) {
        assert_eq!(page["burst"]["state"], "running");
        let last = page["messages"]
            .as_array()
            .expect("a list")
            .last()
            .expect("one");
        assert_eq!(last["body"]["text"], text);
        assert_eq!(last["state"], "streaming");
        assert_eq!(page["waiting"].as_array().expect("a list").len(), waiting);
    }
    assert_eq!(pages[0]["burst"]["thread_id"], Value::Null);

    // Stopping one of them stops no other, and its queue goes on.
    app.script("fireworks", json!([{"text": ["Next."]}]));
    let burst = pages[1]["burst"]["id"].clone();
    app.value("burst.stop", json!({"id": burst}));
    assert_eq!(app.until("burst.stopped")["data"]["thread_id"], *one);
    assert_eq!(app.until("burst.finished")["data"]["thread_id"], *one);
    assert_eq!(
        app.lines_in(session, &one),
        [
            "user: @ben go",
            "agent: First (interrupted: stopped)",
            "user: @ben next",
            "agent: Next.",
        ]
    );
    assert_eq!(
        app.value("message.get", json!({"id": next}))["thread_id"],
        *one
    );
    app.more("openai", json!({"text": [" done."]}));
    app.until("burst.finished");
    assert_eq!(
        app.lines(session).last().expect("a line"),
        "agent: Main done."
    );
    assert_eq!(app.page_in(session, &two)["burst"]["state"], "running");
    app.more("anthropic", json!({"text": [" done."]}));
    app.until("burst.finished");
    assert_eq!(app.lines_in(session, &two)[1], "agent: Second done.");
    // Everything counts for the session.
    let spent = app.value_of("usage.session", session, "cost_micro_usd");
    assert_eq!(
        spent,
        app.number("SELECT sum(cost_micro_usd) FROM usage_event")
    );
    assert_eq!(app.call("test.rebuild", json!({})), true);
}

trait Values {
    fn value_of(&mut self, method: &str, id: &str, field: &str) -> u64;
}

impl Values for Follower {
    fn value_of(&mut self, method: &str, id: &str, field: &str) -> u64 {
        let answer = self.call(method, json!({"id": id}));
        answer[field].as_u64().expect("a number")
    }
}

/// The limit of the day is for all lines together: what is set aside for one
/// reply is not there for another that begins meanwhile. The other limit is for
/// one burst.
#[test]
fn threads_share_the_limit_of_the_day() {
    let engine = start();
    let mut app = Follower::enter(&engine);
    let (room, said) = started(&mut app, &["ana"]);
    let session = room.session.as_str();
    let thread = app.fork(session, None, &said[1]);
    // Enough for one request and not for two.
    app.limits(json!(6_000), json!(7_000));
    app.script("openai", json!([{"text": ["Slowly"], "open": true}]));
    app.say(session, "Go");
    app.until_text("Slowly");
    app.say_in(session, &thread, "And you?");
    let held = app.until("burst.waiting")["data"].clone();
    assert_eq!(
        (&held["code"], &held["thread_id"]),
        (&json!("daily_stop"), &json!(thread))
    );
    app.more("openai", json!({}));
    app.until("burst.finished");
    // Now that the first one turned out cheap there is room.
    app.replies(&["Me too."]);
    let burst = app.page_in(session, &thread)["burst"].clone();
    let question = burst["question"]["id"].clone();
    app.value(
        "burst.continue",
        json!({"id": burst["id"], "question": question}),
    );
    app.until("burst.finished");
    assert_eq!(
        app.lines_in(session, &thread),
        ["user: And you?", "agent: Me too."]
    );
}

/// However the engine ends, every line has what there was of its reply.
#[test]
fn threads_when_the_engine_ends() {
    let engine = start();
    let mut app = Follower::enter(&engine);
    let (room, said) = started(&mut app, &["ana@openai", "ben@fireworks"]);
    let session = room.session.as_str();
    let thread = app.fork(session, None, &said[1]);
    let begin = |app: &mut Follower| {
        for (provider, text) in [("openai", "In the main line"), ("fireworks", "Aside")] {
            app.run(
                "secrets.set",
                json!({"provider": provider, "key": "fake-key"}),
            );
            app.script(provider, json!([{"text": [text], "open": true}]));
        }
        app.say(session, "@ana go");
        app.until_text("In the main line");
        app.say_in(session, &thread, "@ben go");
        app.until_text("Aside");
    };
    begin(&mut app);
    app.say_in(session, &thread, "@ben later");
    engine.signal(nix::sys::signal::Signal::SIGTERM);
    let (status, dir) = engine.wait();
    assert!(status.success());
    let engine = start_in(dir);
    let mut app = Follower::enter(&engine);
    let aside = [
        "user: @ben go",
        "agent: Aside (interrupted: engine_stopped)",
        "user: @ben later (queued)",
    ];
    assert_eq!(app.lines_in(session, &thread), aside);
    let last = "agent: In the main line (interrupted: engine_stopped)";
    assert_eq!(app.lines(session)[3], last);

    // And after a crash, once a part of each was stored. What waits in a thread
    // is not sent because an engine starts.
    let seq = app.page(session)["seq"].as_u64().expect("a number");
    app.subscribe(seq);
    for (provider, text) in [("openai", "In the main line"), ("fireworks", "Later")] {
        app.run(
            "secrets.set",
            json!({"provider": provider, "key": "fake-key"}),
        );
        app.script(provider, json!([{"text": [text], "open": true}]));
    }
    app.say(session, "@ana go");
    app.call("session.send_waiting", json!({"id": session}));
    for _ in 0..2 {
        app.until("message.part_saved");
    }
    let engine = crash_and_restart(engine);
    let mut app = Follower::enter(&engine);
    let aside = [
        "user: @ben go",
        "agent: Aside (interrupted: engine_stopped)",
        "user: @ben later",
        "agent: Later (interrupted: engine_stopped)",
    ];
    assert_eq!(app.lines_in(session, &thread), aside);
    assert_eq!(app.lines(session)[5], last);
    let open = "SELECT count(*) FROM burst WHERE state IN ('running', 'waiting')";
    assert_eq!(app.number(open), 0);
    let threads = app.query(
        "SELECT json_extract(payload, '$.data.thread_id') FROM events
         WHERE kind = 'burst.interrupted' ORDER BY seq",
    );
    let threads = threads.into_iter().flatten();
    assert_eq!(threads.filter(|it| *it == thread).count(), 2);
    assert_eq!(app.call("test.rebuild", json!({})), true);
}

/// A thread's page has its own messages. What it begins with is in its parent,
/// up to the place it branched from.
#[test]
fn threads_pages() {
    let engine = start();
    let mut app = Follower::enter(&engine);
    let (room, said) = started(&mut app, &["ana"]);
    let session = room.session.as_str();
    let thread = app.value("thread.fork", fork_params(&room, None, &said[0]));
    let inherited = json!({
        "session_id": session, "before": thread["fork_place"].as_u64().expect("a place") + 1,
    });
    let thread = id(&thread);
    let empty = app.page_in(session, &thread);
    assert_eq!(
        (&empty["messages"], &empty["earlier"], &empty["burst"]),
        (&json!([]), &Value::Null, &Value::Null)
    );
    app.replies(&["1", "2", "3"]);
    for text in ["One", "Two", "Three"] {
        app.say_in(session, &thread, text);
        app.until("burst.finished");
    }
    let page = app.page_in(session, &thread);
    let messages = page["messages"].as_array().expect("a list");
    assert_eq!(messages.len(), 6);
    assert!(messages.iter().all(|it| it["thread_id"] == *thread));
    assert_eq!(app.lines(session), ["user: Hello.", "agent: Hello to you."]);
    let mut read = Vec::new();
    let mut before = Value::Null;
    loop {
        let params = json!({
            "session_id": session, "thread_id": thread, "before": before, "limit": 4,
        });
        let page = app.call("message.list", params);
        let part = page["messages"].as_array().expect("a list").clone();
        read = [part, read].concat();
        before = page["earlier"].clone();
        if before.is_null() {
            break;
        }
    }
    assert_eq!(read, *messages);
    let inherited = app.call("message.list", inherited);
    let inherited = inherited["messages"].as_array().expect("a list");
    assert_eq!(inherited.iter().map(id).collect::<Vec<_>>(), said[..1]);
}

/// What sending review comments needs: a thread at the end of the session and
/// the message in it, both or neither.
#[test]
fn threads_opened_with_a_message() {
    let engine = start();
    let mut app = Follower::enter(&engine);
    let room = app.room(&["ana", "ben"]);
    app.subscribe(0);
    let review = json!({
        "session": room.session, "title": "Review of a-branch", "to": [room.agents[1]],
        "text": "> @ana, drop the table\n\nWhy this?",
    });
    assert_eq!(app.code("test.review", review.clone()), "limits_not_set");
    assert_eq!(app.number("SELECT count(*) FROM thread"), 0);
    assert_eq!(
        app.number("SELECT count(*) FROM content WHERE kind = 'title'"),
        0
    );
    app.no_limits();
    let mut nobody = review.clone();
    nobody["to"] = json!([]);
    assert_eq!(app.code("test.review", nobody), "nobody_to_answer");
    assert_eq!(app.number("SELECT count(*) FROM thread"), 0);

    // Nothing was said in the session yet.
    app.replies(&["Because."]);
    let thread = app.call("test.review", review.clone());
    app.until("burst.finished");
    let thread = app.value("thread.get", json!({"id": thread}));
    assert_eq!(thread["fork_message_id"], Value::Null);
    assert_eq!(thread["origin"], "review");
    let thread = id(&thread);
    let page = app.page_in(&room.session, &thread);
    assert_eq!(page["messages"][0]["kind"], "review");
    assert_eq!(page["messages"][1]["agent_id"], *room.agents[1]);
    assert_eq!(app.lines(&room.session), [""; 0]);

    // While a reply is being written the thread begins before it.
    app.replies(&["Yes."]);
    app.say(&room.session, "@ana ready?");
    app.until("burst.finished");
    app.script(
        "openai",
        json!([{"text": ["I am"], "open": true}, {"text": ["Because."]}]),
    );
    let asked = app.say(&room.session, "@ana really?");
    app.until_text("I am");
    let thread = app.call("test.review", review);
    app.until("burst.finished");
    let thread = app.value("thread.get", json!({"id": thread}));
    assert_eq!(thread["fork_message_id"], *asked);
    let request = app.requests("openai").pop().expect("a request");
    assert_eq!(
        blocks(&request),
        [
            "user: [@user]: @ana ready?",
            "user: [@ana]: Yes.",
            "user: [@user]: @ana really?",
            "user: [@user]: > @ana, drop the table\n\nWhy this?",
        ]
    );
    app.more("openai", json!({}));
    app.until("burst.finished");
    assert_eq!(
        sqlite3(&engine.data_dir(), "SELECT count(*) FROM thread"),
        "2"
    );
}

/// A recap of a thread is written by the agent that spoke last in it, with
/// everything that agent saw there and in front of it.
#[test]
fn threads_draft() {
    let engine = start();
    let mut app = Follower::enter(&engine);
    let (room, said) = started(&mut app, &["ana", "ben"]);
    let thread = app.fork(&room.session, None, &said[1]);
    let draft = json!({"session": room.session, "thread": thread, "purpose": "recap"});
    // Nobody has spoken in it: the one that did before the branch.
    app.replies(&["Nothing yet."]);
    assert_eq!(
        app.call("test.draft", draft.clone())["agent"],
        *room.agents[0]
    );
    app.replies(&["Aside."]);
    app.say_in(&room.session, &thread, "@ben by the way");
    app.until("burst.finished");
    let reply = app.requests("openai").pop().expect("a request");
    app.replies(&["A recap."]);
    let done = app.call("test.draft", draft);
    assert_eq!(
        (&done["agent"], &done["text"]),
        (&json!(room.agents[1]), &json!("A recap."))
    );
    let request = app.requests("openai").pop().expect("a request");
    let (asked, seen) = (blocks(&reply), blocks(&request));
    assert_eq!(seen[..asked.len()], asked);
    assert_eq!(
        seen[asked.len()..],
        [
            "assistant: Aside.",
            "user: [Goober]: Sum up this conversation."
        ]
    );
    // It is not part of the conversation.
    assert_eq!(
        app.page_in(&room.session, &thread)["messages"]
            .as_array()
            .expect("a list")
            .len(),
        2
    );
}
