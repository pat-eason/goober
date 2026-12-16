//! How a thread ends: where its result goes, what stays behind, and what has to
//! be true for it to happen at all.

mod chat;
mod common;
mod delivery;
mod workspace;

use chat::{Talk, crash_and_restart, start, start_in};
use delivery::Follower;
use serde_json::{Value, json};
use workspace::{App, id};

fn recap(text: &str) -> Value {
    json!({"mode": "recap", "text": text})
}

fn full() -> Value {
    json!({"mode": "full"})
}

fn note(text: &str) -> Value {
    json!({"mode": "handoff", "text": text})
}

fn status(app: &mut Follower, thread: &str) -> String {
    let thread = app.value("thread.get", json!({"id": thread}));
    thread["status"].as_str().expect("a status").to_owned()
}

/// The kinds of the messages of a line, in order.
fn kinds(page: &Value) -> Vec<String> {
    let all = page["messages"].as_array().expect("a list").iter();
    all.map(|it| it["kind"].as_str().expect("a kind").to_owned())
        .collect()
}

/// A thread for each entry, each from the last message of the one before, with
/// something said in it.
fn chain(app: &mut Follower, session: &str, from: &str, names: &[&str]) -> Vec<String> {
    let (mut threads, mut from): (Vec<String>, _) = (Vec::new(), from.to_owned());
    for name in names {
        let thread = app.fork(session, threads.last().map(String::as_str), &from);
        let said = app.talk(session, Some(&thread), name, &["Noted."]);
        from.clone_from(&said[1]);
        threads.push(thread);
    }
    threads
}

#[test]
fn merge_routing_immediate_parent() {
    let engine = start();
    let mut app = Follower::enter(&engine);
    let (room, said) = app.started(&["ana", "ben"]);
    let session = room.session.as_str();
    let threads = chain(&mut app, session, &said[1], &["One", "Two"]);
    let [one, two] = [&threads[0], &threads[1]];
    let sent = app.requests("openai").len();
    let everything = "SELECT * FROM message ORDER BY id";
    let before = app.query(everything);

    // Not past the line it branched from, whatever the client says.
    let shown = app.call("thread.merge.preview", json!({"id": two}));
    assert_eq!(shown["value"]["into"]["id"], **one);
    assert_eq!(shown["value"]["rerouted"], false);
    let past = json!({
        "id": two, "seq": shown["seq"],
        "how": {"mode": "recap", "text": "x", "into_thread_id": null},
    });
    assert_eq!(
        app.code("thread.merge.confirm", past),
        "merge_target_changed"
    );

    let merged = app.merge(two, recap("Out of two")).expect("merges");
    assert_eq!(merged["thread"]["status"], "merged");
    assert_eq!(merged["thread"]["merge_mode"], "recap");
    let message = &merged["message"];
    assert_eq!(message["kind"], "merge");
    assert_eq!(message["thread_id"], **one);
    assert_eq!(message["state"], "complete");
    assert_eq!(message["merge"]["thread_id"], **two);
    assert_eq!(app.page_in(session, one)["messages"][2], *message);
    assert_eq!(
        app.lines_in(session, one),
        ["user: One", "agent: Noted.", "system: Out of two"]
    );
    assert_eq!(app.lines(session).len(), 2);

    // The next step up is another merge.
    app.merge(one, recap("Out of one")).expect("merges");
    assert_eq!(app.lines(session)[2..], ["system: Out of one"]);
    assert_eq!(
        app.value_of("thread.list_open", session),
        Vec::<String>::new()
    );

    // Two messages more, and all others are what they were. Nobody was asked.
    let after = app.query(everything);
    assert_eq!(after.len(), before.len() + 2);
    assert!(before.iter().all(|row| after.contains(row)));
    assert_eq!(app.requests("openai").len(), sent);
    assert_eq!(app.number("SELECT count(*) FROM burst"), 3);

    // It is over, and once is enough.
    for how in [recap("Again"), full(), note("Again")] {
        assert_eq!(app.merge(two, how), Err("thread_closed".to_owned()));
    }
    for method in ["thread.discard", "thread.park", "thread.reopen"] {
        assert_eq!(app.code(method, json!({"id": two})), "thread_closed");
    }
    let say = json!({"session_id": session, "thread_id": two, "text": "Hello?"});
    assert_eq!(app.code("session.send_message", say), "thread_closed");
    assert_eq!(app.call("test.rebuild", json!({})), true);
}

/// The nearest line above that is not over. It is told to the user before, and
/// to the agents after.
#[test]
fn merge_closed_parent_reroute() {
    let engine = start();
    let mut app = Follower::enter(&engine);
    let (room, said) = app.started(&["ana"]);
    let session = room.session.as_str();
    let names = ["One", "Two", "Three", "Four"];
    let threads = chain(&mut app, session, &said[1], &names);
    let [one, two, three, four] = [0, 1, 2, 3].map(|it| threads[it].as_str());

    // Two goes away between the preview and the click.
    let shown = app.call("thread.merge.preview", json!({"id": three}));
    assert_eq!(shown["value"]["into"]["id"], two);
    app.value("thread.discard", json!({"id": two}));
    let click = json!({
        "id": three, "seq": shown["seq"],
        "how": {"mode": "full", "into_thread_id": two},
    });
    assert_eq!(
        app.code("thread.merge.confirm", click),
        "merge_target_changed"
    );
    let shown = app.value("thread.merge.preview", json!({"id": three}));
    assert_eq!(
        (&shown["into"]["id"], &shown["rerouted"]),
        (&json!(one), &json!(true))
    );

    // A parked thread is not over, so it takes what comes back to it.
    app.value("thread.park", json!({"id": one}));
    let merged = app.merge(three, recap("Out of three")).expect("merges");
    assert_eq!(merged["message"]["thread_id"], one);
    let notice = merged["message"]["merge"]["notice"]
        .as_str()
        .expect("a text");
    assert!(
        notice.contains("It branched from thread 2, after message 2 there, by @ana.\nThat thread is closed, so this came to thread 1.\n"),
        "{notice}"
    );
    app.value("thread.reopen", json!({"id": one}));
    let seen = app.view(session, Some(one));
    assert!(seen.last().expect("a block").contains(notice));

    // With nothing open above it, the session.
    app.merge(one, recap("Out of one")).expect("merges");
    let shown = app.value("thread.merge.preview", json!({"id": four}));
    assert_eq!(
        (&shown["into"], &shown["rerouted"]),
        (&Value::Null, &json!(true))
    );
    let merged = app.merge(four, full()).expect("merges");
    assert_eq!(merged["message"]["thread_id"], Value::Null);
    let notice = merged["message"]["merge"]["notice"]
        .as_str()
        .expect("a text");
    assert!(
        notice.contains("so this came to the main line of the session."),
        "{notice}"
    );
    assert_eq!(kinds(&app.page(session))[2..], ["merge", "merge"]);
}

/// Nothing about a thread changes because the one it branched from ends, except
/// where its own result will go.
#[test]
fn merge_open_children_allowed() {
    let engine = start();
    let mut app = Follower::enter(&engine);
    let (room, said) = app.started(&["ana", "ben"]);
    let session = room.session.as_str();
    for mode in ["recap", "full", "handoff", "discard"] {
        let parent = app.fork(session, None, &said[1]);
        let own = app.talk(session, Some(&parent), "Aside", &["Yes."]);
        let first = app.fork(session, Some(&parent), &own[0]);
        app.talk(session, Some(&first), "@ben first", &["1"]);
        let second = app.fork(session, Some(&parent), &own[1]);
        // One that is over itself, with an open one behind it.
        let over = app.fork(session, Some(&parent), &own[1]);
        let last = app.talk(session, Some(&over), "Third", &["3"]);
        let behind = app.fork(session, Some(&over), &last[1]);
        app.value("thread.discard", json!({"id": over}));
        let children = [&first, &second, &behind];
        let before = children.map(|child| app.view(session, Some(child)));

        // All of them, and where they will go.
        let shown = app.value("thread.merge.preview", json!({"id": parent}));
        let listed = shown["open_children"].as_array().expect("a list").iter();
        let listed: Vec<_> = listed.map(id).collect();
        assert_eq!(listed, children.map(Clone::clone));
        assert_eq!(shown["into"], Value::Null);
        match mode {
            "recap" => app.merge(&parent, recap("It is fine")).map(drop),
            "full" => app.merge(&parent, full()).map(drop),
            "handoff" => app.merge(&parent, note("Go on")).map(drop),
            _ => app
                .try_run("thread.discard", json!({"id": parent}))
                .map(drop),
        }
        .expect("ends");

        for (child, before) in children.iter().zip(&before) {
            assert_eq!(status(&mut app, child), "open");
            assert_eq!(app.view(session, Some(child)), *before);
            let shown = app.value("thread.merge.preview", json!({"id": child}));
            assert_eq!(
                (&shown["into"], &shown["rerouted"]),
                (&Value::Null, &json!(true))
            );
        }
        // They are still threads that one can talk in and bring back.
        app.talk(session, Some(&first), "@ben more?", &["No."]);
        app.merge(&first, full()).expect("merges");
    }
    assert_eq!(app.call("test.rebuild", json!({})), true);
}

/// A thread goes on in a session of its own.
#[test]
fn merge_handoff() {
    let engine = start();
    let mut app = Follower::enter(&engine);
    let (room, said) = app.started(&["ana", "ben"]);
    let session = room.session.as_str();
    let threads = chain(&mut app, session, &said[1], &["One", "Two"]);
    let [one, two] = [&threads[0], &threads[1]];
    app.value("agent.archive", json!({"id": room.agents[0]}));
    let sent = app.requests("openai").len();
    let mut how = note("Build the trellis first.");
    how["title"] = "The trellis".into();
    let merged = app.merge(one, how).expect("goes on");
    assert_eq!(merged["thread"]["status"], "handed_off");
    assert_eq!(merged["thread"]["merge_mode"], "handoff");
    let message = &merged["message"];
    assert_eq!(message["kind"], "handoff");
    assert_eq!(message["merge"]["mode"], "handoff");
    let new = message["session_id"].as_str().expect("an id").to_owned();
    assert_ne!(new, session);
    let made = app.value("session.get", json!({"id": new}));
    assert_eq!(made["project_id"], *room.project);
    assert_eq!(made["title"], json!({"text": "The trellis"}));
    // Only those who can still answer.
    assert_eq!(made["agents"], json!([room.agents[1]]));
    assert_eq!(made["lead"], *room.agents[1]);
    assert_eq!(app.lines(&new), ["system: Build the trellis first."]);
    // Nobody was asked, there or here, and nothing arrived in this session.
    assert_eq!(app.requests("openai").len(), sent);
    assert_eq!(app.lines(session).len(), 2);
    // The thread in it stays, and its result goes where this one's would have.
    assert_eq!(status(&mut app, two), "open");
    let shown = app.value("thread.merge.preview", json!({"id": two}));
    assert_eq!(shown["into"], Value::Null);

    // Ben begins there with the note and knows nothing else.
    app.talk(&new, None, "Go on", &["On it."]);
    let seen = app.view(&new, None);
    assert_eq!(seen.len(), 3);
    assert!(seen[0].starts_with(
        "user: [Goober]: This session goes on from a side thread of another session.\n"
    ));
    assert!(seen[0].contains("\nBuild the trellis first.\n"));

    // Without a title there is none: the one of the thread is not copied.
    app.value("thread.rename", json!({"id": two, "title": "Which wood"}));
    let merged = app.merge(two, note("Oak.")).expect("goes on");
    let new = &merged["message"]["session_id"];
    let made = app.value("session.get", json!({"id": new}));
    assert_eq!(made["title"], Value::Null);
    assert_eq!(app.call("test.rebuild", json!({})), true);
}

/// A reply has its place when it begins and its text when it ends. What comes
/// back must not get in between.
#[test]
fn merge_waits_for_replies() {
    let engine = start();
    let mut app = Follower::enter(&engine);
    let (room, said) = app.started(&["ana", "ben"]);
    let session = room.session.as_str();
    let threads = chain(&mut app, session, &said[1], &["One", "Two"]);
    let [one, two] = [&threads[0], &threads[1]];
    let busy = |app: &mut Follower, thread: &str| {
        app.value("thread.merge.preview", json!({"id": thread}))["busy"].clone()
    };
    let refused = |app: &mut Follower, thread: &str, code: &str| {
        assert_eq!(busy(app, thread), code);
        for how in [recap("x"), full()] {
            assert_eq!(app.merge(thread, how), Err(code.to_owned()));
        }
    };

    // Where it goes somebody writes.
    app.script("openai", json!([{"text": ["Well"], "open": true}]));
    app.say(session, "Think about it");
    app.until_text("Well");
    let before = app.page(session)["messages"][3]["id"].clone();
    refused(&mut app, one, "merge_target_busy");
    // Elsewhere is none of its business.
    assert_eq!(busy(&mut app, two), Value::Null);
    app.merge(two, recap("Out of two")).expect("merges");
    app.more("openai", json!({"text": [", yes."]}));
    app.until("burst.finished");

    // In the thread itself, also when it is let go or goes on elsewhere.
    app.script("openai", json!([{"text": ["Hm"], "open": true}]));
    app.say_in(session, one, "And you?");
    app.until_text("Hm");
    refused(&mut app, one, "thread_busy");
    assert_eq!(app.merge(one, note("x")), Err("thread_busy".to_owned()));
    let discard = json!({"id": one});
    assert_eq!(app.code("thread.discard", discard), "thread_busy");
    app.more("openai", json!({}));
    app.until("burst.finished");

    // A question that waits for the user is a burst that goes on later.
    app.limits(json!(0), json!("off"));
    app.say(session, "@ben and you?");
    app.until("burst.waiting");
    refused(&mut app, one, "merge_target_busy");
    let burst = app.page(session)["burst"]["id"].clone();
    app.value("burst.stop", json!({"id": burst}));
    app.no_limits();

    let seen = app.view(session, None);
    app.merge(one, full()).expect("merges");
    let page = app.page(session);
    let all = page["messages"].as_array().expect("a list");
    assert_eq!(all.last().expect("a message")["kind"], "merge");
    assert_eq!(all[3]["id"], before);
    let places: Vec<_> = all.iter().map(|it| it["place"].as_u64()).collect();
    assert!(places.is_sorted());
    assert_eq!(app.view(session, None)[..seen.len()], seen);
}

/// The user confirms what they were shown and nothing else.
#[test]
fn merge_of_what_was_shown() {
    let engine = start();
    let mut app = Follower::enter(&engine);
    let (room, said) = app.started(&["ana"]);
    let session = room.session.as_str();
    let threads = chain(&mut app, session, &said[1], &["One", "Two"]);
    let [one, two] = [&threads[0], &threads[1]];
    let shown = |app: &mut Follower| {
        let shown = app.call("thread.merge.preview", json!({"id": one}));
        json!({
            "id": one, "seq": shown["seq"],
            "how": {"mode": "full", "into_thread_id": null},
        })
    };
    let stale = |app: &mut Follower, click: &Value| {
        let code = app.code("thread.merge.confirm", click.clone());
        assert_eq!(code, "merge_stale");
        assert_eq!(status(app, one), "open");
    };
    // Somebody said something.
    let click = shown(&mut app);
    app.talk(session, Some(one), "Wait", &["What?"]);
    stale(&mut app, &click);
    // A thread came back to it.
    let click = shown(&mut app);
    app.merge(two, full()).expect("merges");
    stale(&mut app, &click);
    // Something in it was deleted: there, in what it begins with, and in the
    // thread that came back.
    let inner = app.page_in(session, two)["messages"][0]["id"].clone();
    let own = app.page_in(session, one)["messages"][0]["id"].clone();
    for gone in [json!(said[0]), own, inner] {
        let click = shown(&mut app);
        app.value("message.purge", json!({"id": gone}));
        stale(&mut app, &click);
    }
    // What happens elsewhere changes nothing.
    let click = shown(&mut app);
    app.talk(session, None, "Elsewhere", &["Yes."]);
    app.value("thread.rename", json!({"id": one, "title": "A title"}));
    app.value("thread.merge.confirm", click);
    assert_eq!(status(&mut app, one), "merged");
}

#[test]
fn merge_refusals() {
    let engine = start();
    let mut app = Follower::enter(&engine);
    let (room, said) = app.started(&["ana"]);
    let session = room.session.as_str();
    // Without a word in it there is nothing to bring back. It can be let go.
    let empty = app.fork(session, None, &said[1]);
    let shown = app.value("thread.merge.preview", json!({"id": empty}));
    assert_eq!(
        (&shown["messages"], &shown["tokens"], &shown["draft"]),
        (&json!(0), &json!(0), &Value::Null)
    );
    for how in [recap("x"), full(), note("x")] {
        assert_eq!(app.merge(&empty, how), Err("thread_empty".to_owned()));
    }
    let draft = json!({"id": empty, "kind": "recap", "shown_micro_usd": null});
    assert_eq!(app.code("thread.merge.draft", draft), "thread_empty");
    let events = app.number("SELECT count(*) FROM events");
    for _ in 0..2 {
        let over = app.value("thread.discard", json!({"id": empty}));
        assert_eq!(over["status"], "discarded");
        assert_eq!(over["merge_mode"], Value::Null);
    }
    assert_eq!(app.number("SELECT count(*) FROM events"), events + 1);

    let thread = chain(&mut app, session, &said[1], &["One"]).remove(0);
    let sessions = app.number("SELECT count(*) FROM session");
    let events = app.number("SELECT count(*) FROM events");
    let contents = app.number("SELECT count(*) FROM content");
    let long = "x".repeat(goober_protocol::chat::ChatLimits::MESSAGE + 1);
    for (text, code) in [(" \n", "message_empty"), (&*long, "text_too_long")] {
        for how in [recap(text), note(text)] {
            assert_eq!(app.merge(&thread, how), Err(code.to_owned()));
        }
    }
    let mut titled = note("Fine");
    titled["title"] = "a\u{202e}b".into();
    assert_eq!(
        app.merge(&thread, titled),
        Err("name_characters".to_owned())
    );
    // The new session had been made by then, and is not there.
    assert_eq!(app.number("SELECT count(*) FROM session"), sessions);
    assert_eq!(app.number("SELECT count(*) FROM events"), events);
    assert_eq!(app.number("SELECT count(*) FROM content"), contents);
    assert_eq!(status(&mut app, &thread), "open");

    for method in ["thread.merge.preview", "thread.discard"] {
        assert_eq!(app.code(method, json!({"id": "x"})), "thread_not_found");
        assert_eq!(app.code(method, json!({"id": session})), "thread_not_found");
    }
    app.value("session.close", json!({"id": session}));
    let draft = json!({"id": thread, "kind": "recap", "shown_micro_usd": u64::MAX});
    assert_eq!(app.code("thread.merge.draft", draft), "session_closed");
    for how in [recap("x"), full(), note("x")] {
        assert_eq!(app.merge(&thread, how), Err("session_closed".to_owned()));
    }
}

/// What waits in a thread never has its turn once the thread is over. The user
/// is told how much there is.
#[test]
fn merge_with_waiting_messages() {
    let engine = start();
    let mut app = Follower::enter(&engine);
    let (room, said) = app.started(&["ana"]);
    let session = room.session.as_str();
    let thread = chain(&mut app, session, &said[1], &["One"]).remove(0);
    app.script("openai", json!([{"text": ["Hm"], "open": true}]));
    app.say_in(session, &thread, "Two");
    app.until_text("Hm");
    app.say_in(session, &thread, "Three");
    let engine = crash_and_restart(engine);
    let mut app = Follower::enter(&engine);
    app.run(
        "secrets.set",
        json!({"provider": "openai", "key": "fake-key"}),
    );
    let shown = app.value("thread.merge.preview", json!({"id": thread}));
    // The reply broke off before any of it was stored.
    assert_eq!(
        (&shown["waiting"], &shown["messages"]),
        (&json!(1), &json!(3))
    );
    app.merge(&thread, full()).expect("merges");
    app.call("session.send_waiting", json!({"id": session}));
    app.replies(&["Four"]);
    let seq = app_seq(&mut app, session);
    app.subscribe(seq);
    app.say(session, "Is it over?");
    app.until("burst.finished");
    assert_eq!(app.requests("openai").len(), 1);
    let seen = app.view(session, None).concat();
    assert!(seen.contains("Two") && !seen.contains("Three"));
    let lines = app.lines_in(session, &thread);
    assert_eq!(lines.last().expect("a line"), "user: Three (queued)");
}

fn app_seq(app: &mut Follower, session: &str) -> u64 {
    app.page(session)["seq"].as_u64().expect("a number")
}

/// The engine dies at any moment while a thread ends. Either it happened or it
/// did not, and what there is can be read as before.
#[test]
fn merge_crash() {
    let mut engine = start();
    let mut app = Follower::enter(&engine);
    let (room, said) = app.started(&["ana"]);
    let session = room.session;
    let mut counts = [0; 2];
    for round in 0..18_u64 {
        let thread = chain(&mut app, &session, &said[1], &["One"]).remove(0);
        let shown = app.call("thread.merge.preview", json!({"id": thread}));
        let mut how = [recap("Out of it"), full(), note("Go on")][round as usize % 3].clone();
        if how["mode"] != "handoff" {
            how["into_thread_id"] = Value::Null;
        }
        let params = json!({"id": thread, "seq": shown["seq"], "how": how});
        app.send("thread.merge.confirm", params);
        // A little later each time, from before it begins to after it is done.
        std::thread::sleep(std::time::Duration::from_micros(round * 150));
        engine.signal(nix::sys::signal::Signal::SIGKILL);
        let (_, dir) = engine.wait();
        engine = start_in(dir);
        app = Follower::enter(&engine);

        let sql = |what: &str| format!("SELECT count(*) FROM {what}");
        let came = app.number(&sql(&format!(
            "message WHERE source_thread_id = '{thread}'"
        )));
        let status = status(&mut app, &thread);
        let over = match (came, round % 3) {
            (0, _) => "open",
            (_, 2) => "handed_off",
            _ => "merged",
        };
        assert_eq!((came <= 1, &*status), (true, over));
        counts[usize::from(came == 1)] += 1;
        // A session for every note, and a note for every session but the first.
        let notes = app.number(&sql("message WHERE kind = 'handoff'"));
        assert_eq!(app.number(&sql("session")), notes + 1);
        assert_eq!(app.call("test.rebuild", json!({})), true);

        app.run(
            "secrets.set",
            json!({"provider": "openai", "key": "fake-key"}),
        );
        let seq = app_seq(&mut app, &session);
        app.subscribe(seq);
        app.view(&session, None);
        // It can be done now if it was not.
        let again = app.try_run("thread.discard", json!({"id": thread}));
        assert_eq!(again.is_ok(), came == 0);
    }
    println!("{} did not happen, {} did", counts[0], counts[1]);
}

/// A title is text, also the one before. `session.purge` finds all of them.
#[test]
fn threads_rename() {
    let engine = start();
    let mut app = Follower::enter(&engine);
    let (room, said) = app.started(&["ana"]);
    let session = room.session.as_str();
    let thread = chain(&mut app, session, &said[1], &["One"]).remove(0);
    let titles = [(); 3].map(|()| workspace::Canary::new());
    for title in &titles {
        let params = json!({"id": thread, "title": format!(" {} ", title.0)});
        let renamed = app.value("thread.rename", params);
        assert_eq!(renamed["title"], json!({"text": title.0}));
        let event = app.until("thread.renamed");
        assert_eq!(event["data"]["session_id"], session);
    }
    let events = app.number("SELECT count(*) FROM events");
    let same = json!({"id": thread, "title": titles[2].0});
    app.value("thread.rename", same);
    assert_eq!(app.number("SELECT count(*) FROM events"), events);
    for title in ["a\nb", "a\u{202e}b", &"x".repeat(201)] {
        let refused = app.code("thread.rename", json!({"id": thread, "title": title}));
        assert!(["name_characters", "text_too_long"].contains(&&*refused));
    }
    let nobody = json!({"id": session, "title": "x"});
    assert_eq!(app.code("thread.rename", nobody), "thread_not_found");
    for event in app.query("SELECT kind || entity_id || payload FROM events") {
        for title in &titles {
            assert!(!title.is_in(event[0].as_bytes()), "{event:?}");
        }
    }

    // Also when it is over. What came back keeps the title it had.
    app.merge(&thread, recap("Done")).expect("merges");
    let seen = app.view(session, None);
    let last = seen.last().expect("a block");
    assert!(last.contains(&titles[2].0) && !last.contains(&titles[1].0));
    let none = json!({"id": thread, "title": ""});
    assert_eq!(app.value("thread.rename", none)["title"], Value::Null);
    assert_eq!(app.view(session, None), seen);

    app.value("session.purge", json!({"id": session}));
    let all: Vec<_> = titles.iter().collect();
    assert_eq!(workspace::files_with(&engine.data_dir(), &all), [""; 0]);
    let purged = app.page(session)["messages"][2]["merge"].clone();
    assert_eq!(purged["title"], "purged");
    assert_eq!(app.call("test.rebuild", json!({})), true);
}

trait Listed {
    fn value_of(&mut self, method: &str, session: &str) -> Vec<String>;
}

impl Listed for Follower {
    fn value_of(&mut self, method: &str, session: &str) -> Vec<String> {
        let page = self.call(method, json!({"session_id": session}));
        page["items"]
            .as_array()
            .expect("a list")
            .iter()
            .map(id)
            .collect()
    }
}
