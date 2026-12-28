//! Searching through the protocol, previews, and making the index again.

mod chat;
mod common;
mod delivery;
mod search;
mod workspace;

use std::collections::BTreeSet;

use chat::Talk;
use common::{Engine, temp_dir, wait_for};
use delivery::Follower;
use search::{Finds, crash_and_restart, index, start, start_with};
use serde_json::{Value, json};
use workspace::{App, Canary, id};

/// The parts of a text that are marked, cut out as JavaScript would.
fn marked(text: &Value) -> Vec<String> {
    let units: Vec<u16> = text["text"]
        .as_str()
        .expect("a text")
        .encode_utf16()
        .collect();
    let marks = text["marks"].as_array().expect("a list").iter();
    let marks = marks.map(|mark| {
        let at = |end: &str| mark[end].as_u64().expect("a number") as usize;
        String::from_utf16(&units[at("start")..at("end")]).expect("no half characters")
    });
    marks.collect()
}

#[test]
fn search_through_the_protocol() {
    let engine = start();
    let mut app = Follower::enter(&engine);
    let room = app.room(&["ana"]);
    app.no_limits();
    app.subscribe(0);
    app.value(
        "session.rename",
        json!({"id": room.session, "title": "Quokka plans"}),
    );
    app.replies(&["Here is what a \u{1F998} quokka\nneeds."]);
    let asked = app.say(&room.session, "What does a QUOKKA need?");
    app.until("burst.finished");

    let found = app.search(json!({"text": "quok"}));
    assert_eq!(found["rebuilding"], false);
    let newest = app.number("SELECT max(seq) FROM events");
    assert_eq!(found["seq"], newest);
    let groups = found["groups"].as_array().expect("a list");
    let kinds: Vec<_> = groups.iter().map(|group| &group["kind"]).collect();
    assert_eq!(kinds, ["session", "message"]);
    let session = &groups[0]["hits"][0];
    assert_eq!(
        (&session["id"], &session["state"]),
        (&json!(room.session), &json!("open"))
    );
    assert_eq!(session["project_id"], *room.project);
    assert_eq!(marked(&session["title"]), ["Quok"]);
    assert_eq!(groups[1]["total"], 2);
    let reply = groups[1]["hits"]
        .as_array()
        .expect("a list")
        .iter()
        .find(|hit| hit["author"] == "agent")
        .expect("the reply");
    assert_eq!(
        reply["excerpt"]["text"],
        "Here is what a \u{1F998} quokka needs."
    );
    assert_eq!(marked(&reply["excerpt"]), ["quok"]);
    assert_eq!(reply["agent_id"], *room.agents[0]);
    assert_eq!(reply["session_title"], json!({"text": "Quokka plans"}));

    // Filters, as a client sends them.
    let mut groups = |params: Value| {
        let found = app.search(params);
        found["groups"].as_array().expect("a list").len()
    };
    assert_eq!(groups(json!({"text": "quok", "kinds": ["message"]})), 1);
    assert_eq!(groups(json!({"text": "quok", "kinds": []})), 0);
    assert_eq!(
        groups(json!({"text": "quok", "scope": {"project": room.project}})),
        2
    );
    let channel = app.value("project.get", json!({"id": room.project}))["channel_id"].clone();
    let mut groups = |params: Value| {
        let found = app.search(params);
        found["groups"].as_array().expect("a list").len()
    };
    assert_eq!(
        groups(json!({"text": "quok", "scope": {"channel": channel}})),
        2
    );
    assert_eq!(
        groups(json!({"text": "ana", "scope": {"channel": channel}})),
        0
    );
    assert_eq!(groups(json!({"text": "ana"})), 1);
    let one = app.search(json!({"text": "quok", "kinds": ["message"], "limit": 1}));
    assert_eq!(one["groups"][0]["hits"].as_array().map(Vec::len), Some(1));
    let all = app.search(json!({"text": "quok", "limit": 0}));
    assert_eq!(all["groups"][1]["hits"].as_array().map(Vec::len), Some(1));

    let missing = "01J00000000000000000000000";
    for (params, code) in [
        (
            json!({"text": "a", "scope": {"channel": missing}}),
            "channel_not_found",
        ),
        (
            json!({"text": "a", "scope": {"channel": "x"}}),
            "channel_not_found",
        ),
        (
            json!({"text": "a", "scope": {"project": missing}}),
            "project_not_found",
        ),
        (json!({"text": "a", "kinds": ["setting"]}), "bad_params"),
        (json!({"words": "a"}), "bad_params"),
        (json!({"text": 1}), "bad_params"),
    ] {
        assert_eq!(app.code("search.query", params), code);
    }

    // A reply is indexed once, when it is done, however often it was saved.
    let documents = "SELECT count(*) FROM search_doc";
    let before = app.number(documents);
    app.script("openai", json!([{"text": ["Wombats "], "open": true}]));
    app.say(&room.session, "And another?");
    app.until("message.part_saved");
    assert_eq!(app.number(documents), before + 1, "only the question");
    assert_eq!(app.finds("wombats"), [""; 0]);
    app.more("openai", json!({"text": ["too"]}));
    app.until("burst.finished");
    assert_eq!(app.number(documents), before + 2);
    assert_eq!(app.finds("wombats too").len(), 1);

    // What is archived or closed is found like everything else, and says so.
    app.value("session.archive", json!({"id": room.session}));
    app.value("project.close", json!({"id": room.project}));
    app.value("agent.archive", json!({"id": room.agents[0]}));
    for (text, kind, state) in [
        ("quokka", "session", "archived"),
        ("pond", "project", "closed"),
        ("ana", "agent", "archived"),
    ] {
        let found = app.search(json!({"text": text, "kinds": [kind]}));
        assert_eq!(found["groups"][0]["hits"][0]["state"], state);
    }
    assert!(app.finds("quokka").contains(&format!("message {asked}")));
}

/// A result says whose text it is, and that is who wrote the newest version. In
/// a list of results that is the first thing to know about a plan.
#[test]
fn search_says_who_wrote_a_plan_document() {
    let engine = start();
    let mut app = Follower::enter(&engine);
    let room = app.room(&["ana"]);
    app.no_limits();
    app.subscribe(0);
    let ana = &room.agents[0];
    app.value("agent.set_plan_documents", json!({"id": ana, "on": true}));
    let new = json!({"session_id": room.session, "title": "Pay", "text": "Quokka fees.\n"});
    app.value("docs.create", new);
    let document = app.query("SELECT id FROM plan_document")[0][0].clone();
    let writer = |app: &mut Follower, words: &str| {
        let found = app.search(json!({"text": words, "kinds": ["plan_document"]}));
        let hit = &found["groups"][0]["hits"][0];
        assert_eq!(hit["id"], *document, "{words}");
        (hit["author"].clone(), hit["agent_id"].clone())
    };
    assert_eq!(writer(&mut app, "quokka"), (json!("user"), Value::Null));

    // Ana adds a line. The document is still found by what the user wrote.
    let line = json!([{"append": "Wombat fees.\n"}]);
    let edit = json!({"id": document, "base_version": 1, "edits": line});
    app.script(
        "openai",
        json!([
            {"asks": [{"tool": "read_document", "arguments": {"id": document}}]},
            {"asks": [{"tool": "edit_document", "arguments": edit}]},
            {"text": ["Added."]},
        ]),
    );
    app.say(&room.session, "Write down what wombats pay.");
    app.until("burst.finished");
    for words in ["quokka", "wombat"] {
        assert_eq!(writer(&mut app, words), (json!("agent"), json!(ana)));
    }

    // And then the user again.
    app.value("docs.rename", json!({"id": document, "title": "Fees"}));
    assert_eq!(writer(&mut app, "wombat"), (json!("user"), Value::Null));
}

#[test]
fn search_preview_local() {
    let engine = start();
    let mut app = Follower::enter(&engine);
    let room = app.room(&["ana", "ben"]);
    app.no_limits();
    app.subscribe(0);
    app.value(
        "session.rename",
        json!({"id": room.session, "title": "Plans"}),
    );
    app.value(
        "agent.update",
        json!({"id": room.agents[0], "persona": "Short and direct."}),
    );
    app.replies(&["An answer."]);
    let asked = app.say(&room.session, "A question");
    app.until("burst.finished");
    let replied = id(&app.page(&room.session)["messages"][1]);
    let thread = app.call(
        "test.branch",
        json!({"session": room.session, "from": asked, "text": "Aside", "recap": "In short"}),
    );
    let project = app.value("project.get", json!({"id": room.project}));
    let workspace = id(&project["workspace"]);
    app.call(
        "test.files",
        json!({"workspace": workspace, "paths": ["src/main.rs"]}),
    );
    // Held back, so that the session waits for something.
    app.limits(json!(0), json!("off"));
    app.say(&room.session, "@ben and you?");
    app.until("burst.waiting");

    let sent = app.requests("openai").len();
    let events = "SELECT max(seq) FROM events";
    let newest = app.number(events);
    let preview = |app: &mut Follower, kind: &str, id: &str| {
        let shown = app.call("search.preview", json!({"kind": kind, "id": id}));
        assert_eq!(shown["seq"], newest, "{kind}");
        assert_eq!(shown["value"]["kind"], kind);
        shown["value"].clone()
    };

    // Each is what the service it belongs to answers.
    let session = app.value("session.get", json!({"id": room.session}));
    let page = app.page(&room.session);
    let shown = preview(&mut app, "session", &room.session);
    assert_eq!(shown["session"], session);
    assert_eq!(shown["burst"], page["burst"]);
    assert_eq!(shown["burst"]["question"]["code"], "ask_to_continue");
    assert_eq!(
        &shown["last_message"],
        page["messages"]
            .as_array()
            .and_then(|it| it.last())
            .expect("one")
    );
    assert_eq!(
        shown["usage"],
        app.call("usage.session", json!({"id": room.session}))
    );

    let shown = preview(&mut app, "message", &replied);
    assert_eq!(
        shown["message"],
        app.value("message.get", json!({"id": replied}))
    );
    assert_eq!(shown["message"]["body"]["text"], "An answer.");
    assert_eq!(shown["author"]["id"], *room.agents[0]);
    assert_eq!(
        (&shown["session"], &shown["thread"]),
        (&session, &Value::Null)
    );
    let aside = thread["message"].as_str().expect("an id");
    let shown = preview(&mut app, "message", aside);
    assert_eq!(
        (&shown["author"], &shown["thread"]["status"]),
        (&Value::Null, &json!("open"))
    );
    let shown = preview(
        &mut app,
        "thread",
        thread["thread"].as_str().expect("an id"),
    );
    assert_eq!(
        (&shown["thread"]["title"], &shown["session"]),
        (&Value::Null, &session)
    );

    let shown = preview(&mut app, "project", &room.project);
    assert_eq!(shown["project"], project);
    assert_eq!(
        (&shown["sessions"], &shown["more"]),
        (&json!([session]), &json!(false))
    );
    let channel = project["channel_id"].as_str().expect("an id");
    let shown = preview(&mut app, "channel", channel);
    assert_eq!(
        shown["channel"],
        app.value("channel.get", json!({"id": channel}))
    );
    assert_eq!(shown["projects"], json!([project]));

    let shown = preview(&mut app, "agent", &room.agents[0]);
    assert_eq!(shown["agent"]["persona"]["text"], "Short and direct.");
    let one_reply = json!({
        "replies": 1, "cost_micro_usd": chat::REPLY_COST, "unpriced": 0, "plan_requests": 0,
    });
    assert_eq!(shown["today"], one_reply);
    assert_eq!(
        app.call("usage.today", json!({}))["spent_micro_usd"],
        chat::REPLY_COST
    );
    let shown = preview(&mut app, "agent", &room.agents[1]);
    assert_eq!(shown["today"]["replies"], 0);

    let file = format!("{workspace}/src/main.rs");
    let shown = preview(&mut app, "file", &file);
    assert_eq!(
        shown,
        json!({
            "kind": "file", "name": "main.rs", "path": "src/main.rs",
            "workspace_id": workspace, "state": "ready", "project": project,
        })
    );

    // Nothing was written, and no provider heard of it.
    assert_eq!(app.number(events), newest);
    assert_eq!(app.requests("openai").len(), sent);

    // The day after, nothing has been done yet.
    let today = app.number("SELECT day FROM spend_day");
    app.call("fake.today", json!({"day": today + 1}));
    let shown = preview(&mut app, "agent", &room.agents[0]);
    assert_eq!(shown["today"]["replies"], 0);
    app.call("fake.today", json!({"day": today}));

    // What is purged has the placeholder that its own service shows.
    let burst = id(&app.page(&room.session)["burst"]);
    app.value("burst.stop", json!({"id": burst}));
    app.value("message.purge", json!({"id": replied}));
    let after = |app: &mut Follower, kind: &str, id: &str| {
        app.value("search.preview", json!({"kind": kind, "id": id}))
    };
    let shown = after(&mut app, "message", &replied);
    assert_eq!(shown["message"]["body"], "purged");
    assert_eq!(
        shown["message"],
        app.value("message.get", json!({"id": replied}))
    );
    app.value("session.purge", json!({"id": room.session}));
    let shown = after(&mut app, "session", &room.session);
    assert_eq!(shown["session"]["title"], "purged");
    assert_eq!(shown["last_message"]["body"], "purged");
    let shown = after(&mut app, "message", aside);
    assert_eq!(
        (&shown["message"]["body"], &shown["session"]["title"]),
        (&json!("purged"), &json!("purged"))
    );

    // On another day only what was done on that day counts.
    app.no_limits();
    app.call("fake.today", json!({"day": today + 1}));
    app.value("profile.update", json!({"about": "Somebody."}));
    app.replies(&["Hello."]);
    app.say(&room.session, "@ana good morning");
    app.until("burst.finished");
    let shown = after(&mut app, "agent", &room.agents[0]);
    assert_eq!(shown["today"], one_reply);

    // There is none of something that cannot be found.
    app.call("test.private", json!({"workspace": workspace, "texts": {}}));
    let sql = "SELECT m.id, m.session_id FROM message AS m JOIN session AS s ON s.id = m.session_id
               WHERE s.kind = 'assistant'";
    let own = app.query(sql)[0].clone();
    let notice = app.query("SELECT id FROM message WHERE kind = 'system'");
    let missing = "01J00000000000000000000000".to_owned();
    for (kind, id, code) in [
        ("message", &own[0], "message_not_found"),
        ("session", &own[1], "session_not_found"),
        ("session", &missing, "session_not_found"),
        ("thread", &missing, "thread_not_found"),
        ("message", &missing, "message_not_found"),
        ("project", &missing, "project_not_found"),
        ("channel", &missing, "channel_not_found"),
        ("agent", &missing, "agent_not_found"),
        ("file", &missing, "file_not_found"),
        (
            "file",
            &format!("{workspace}/src/other.rs"),
            "file_not_found",
        ),
        ("file", &format!("{missing}/src/main.rs"), "file_not_found"),
    ] {
        let refused = app.code("search.preview", json!({"kind": kind, "id": id}));
        assert_eq!(refused, code, "{kind} {id}");
    }
    assert_eq!(notice.len(), 1, "that the profile has changed");
    for notice in notice {
        let refused = app.code(
            "search.preview",
            json!({"kind": "message", "id": notice[0]}),
        );
        assert_eq!(refused, "message_not_found");
    }
}

/// On request, and by itself at a start that finds the index damaged.
#[test]
fn search_rebuild_by_the_engine() {
    let engine = start();
    let mut app = Follower::enter(&engine);
    let room = app.room(&["ana"]);
    let project = room.project.clone();
    for number in 0..400 {
        let title = format!("quokka {number}");
        app.value(
            "session.create",
            json!({"project_id": project, "title": title}),
        );
    }
    let seq = app.number("SELECT max(seq) FROM events");
    app.subscribe(seq);
    let answer =
        |app: &mut Follower| app.search(json!({"text": "quokka", "limit": 50}))["groups"].clone();
    let before = answer(&mut app);
    assert_eq!(before[0]["total"], 400);

    // Nothing can be written for now, so it cannot be over before it is seen.
    app.call("test.hold", json!({}));
    assert_eq!(
        app.call("search.rebuild", json!({})),
        json!({"started": true})
    );
    assert_eq!(
        app.call("search.rebuild", json!({})),
        json!({"started": false})
    );
    let found = app.search(json!({"text": "quokka", "limit": 50}));
    assert_eq!(
        (&found["rebuilding"], &found["groups"]),
        (&json!(true), &before)
    );
    app.call("test.release", json!({}));
    let begun = app.until("search.rebuild_started");
    assert_eq!(
        (&begun["actor"], &begun["data"]["reason"]),
        (&json!("user"), &json!("requested"))
    );
    let done = app.until("search.rebuilt");
    let documents = app.number("SELECT count(*) FROM search_doc");
    assert_eq!(done["data"]["documents"], documents);
    wait_for("the engine to say so", || {
        let found = app.search(json!({"text": "quokka", "limit": 50}));
        assert_eq!(found["groups"], before);
        (found["rebuilding"] == false).then_some(())
    });

    // A good index is left alone at the next start.
    let seq = app.number("SELECT max(seq) FROM events");
    let engine = crash_and_restart(engine);
    let mut app = Follower::enter(&engine);
    assert_eq!(answer(&mut app), before);
    assert_eq!(app.number("SELECT max(seq) FROM events"), seq);

    // A damaged one is not, whether documents are gone or their words.
    let mut engine = engine;
    let without_words = "INSERT INTO search_fts (search_fts, rowid, title, body)
                         SELECT 'delete', id, title, body FROM search_text WHERE id % 2 = 0;";
    let without_documents = "DELETE FROM search_text WHERE id % 2 = 0;
                             DELETE FROM search_doc WHERE id % 2 = 0;";
    for (damage, reason) in [
        (format!("{without_words} {without_documents}"), "differs"),
        (without_words.to_owned(), "damaged"),
    ] {
        engine.signal(nix::sys::signal::Signal::SIGKILL);
        let (_, dir) = engine.wait();
        let db = index::raw(&common::data_dir(&dir));
        let seq = db.query_row("SELECT max(seq) FROM events", [], |row| {
            row.get::<_, i64>(0)
        });
        let seq = seq.expect("reads").unsigned_abs();
        db.execute_batch(&damage).expect("damages");
        drop(db);
        engine = start_with(dir, |_| {});
        let mut app = Follower::enter(&engine);
        app.subscribe(seq);
        let begun = app.until("search.rebuild_started");
        assert_eq!(
            (&begun["actor"], &begun["data"]["reason"]),
            (&json!("system"), &json!(reason))
        );
        app.until("search.rebuilt");
        assert_eq!(answer(&mut app), before, "{damage}");
    }
    let log = engine.log();
    assert!(
        log.contains("making the search index again reason=\"damaged\""),
        "{log}"
    );
}

/// The index breaks while the engine runs. Messages are sent and answered all
/// the same, the index is made again without anybody asking for it, and then
/// they are found. The log says so and has none of their words.
#[test]
fn search_damaged_index_holds_up_nobody() {
    let damage = "UPDATE search_fts_data SET block = x'ffffffffffffffffffff' WHERE id > 1000";
    let engine = start();
    let mut app = Follower::enter(&engine);
    let room = app.room(&["ana"]);
    app.no_limits();
    let canary = Canary::new();
    let word = &canary.0;
    app.replies(&["first"]);
    app.subscribe(0);
    app.say(&room.session, &format!("quokka one {word}"));
    app.until("burst.finished");
    let data = engine.data_dir();

    // Found by whoever writes next.
    index::raw(&data).execute_batch(damage).expect("breaks it");
    app.replies(&["second"]);
    app.say(&room.session, &format!("quokka two {word}"));
    app.until("burst.finished");
    let rebuilt = |app: &mut Follower| {
        let last = "SELECT count(*) FROM events WHERE kind = 'search.rebuilt'";
        let last = app.number(last);
        wait_for("the index to be whole again", || {
            let found = app.search(json!({"text": "quokka"}));
            let events = "SELECT count(*) FROM events WHERE kind = 'search.rebuilt'";
            (found["rebuilding"] == false).then(|| app.number(events).max(last))
        })
    };
    assert_eq!(rebuilt(&mut app), 1);
    let found = app.search(json!({"text": "quokka"}));
    assert_eq!(found["groups"][0]["total"], 2);

    // Found by whoever searches next. There is an answer, and it says that it
    // is not the last word.
    index::raw(&data).execute_batch(damage).expect("breaks it");
    let found = app.search(json!({"text": "quokka"}));
    assert_eq!(
        (&found["groups"], &found["rebuilding"]),
        (&json!([]), &json!(true))
    );
    assert_eq!(rebuilt(&mut app), 2);
    assert_eq!(app.search(json!({"text": word}))["groups"][0]["total"], 2);
    let reason = "SELECT count(*) FROM events WHERE kind = 'search.rebuild_started'
                    AND json_extract(payload, '$.data.reason') = 'damaged'";
    assert_eq!(app.number(reason), 2);

    let log = engine.log();
    assert!(log.contains("the search index is damaged"), "{log}");
    assert!(log.contains("making the search index again reason=\"damaged\""));
    assert!(!canary.is_in(log.as_bytes()) && !log.contains("quokka"));
}

/// No text goes into the log, into an event or into an error, not even the one
/// that is looked for.
#[test]
fn search_nothing_logged() {
    let engine = start_with(temp_dir(), |command| {
        command.env("GOOBER_LOG", "trace");
    });
    let mut app = Follower::enter(&engine);
    let room = app.room(&["ana"]);
    let canary = Canary::new();
    let word = &canary.0;
    app.value("session.rename", json!({"id": room.session, "title": word}));
    let workspace = id(&app.value("project.get", json!({"id": room.project}))["workspace"]);
    let paths = [
        format!("src/{word}.rs"),
        format!("/{word}"),
        format!("../{word}"),
    ];
    app.call(
        "test.files",
        json!({"workspace": workspace, "paths": paths}),
    );

    let mut called = BTreeSet::new();
    let mut failures = Vec::new();
    let mut ask = |app: &mut Follower, method: &str, params: Value| {
        called.insert(method.to_owned());
        let answer = app.ask(method, params);
        if !answer["error"].is_null() {
            failures.push(answer.to_string());
        }
        answer["result"].clone()
    };
    let found = ask(&mut app, "search.query", json!({ "text": word }));
    assert_eq!(found["groups"].as_array().map(Vec::len), Some(2));
    for params in [
        json!({"text": format!("\"{word}\" NEAR( title:{word} *")}),
        json!({"text": word, "scope": {"project": word}}),
        json!({"text": word, "scope": {"channel": word}}),
        json!({"text": word, "kinds": [word]}),
        json!({ word: word }),
    ] {
        ask(&mut app, "search.query", params);
    }
    for kind in [
        "session", "thread", "message", "project", "channel", "agent", "file", word,
    ] {
        ask(
            &mut app,
            "search.preview",
            json!({"kind": kind, "id": word}),
        );
    }
    ask(
        &mut app,
        "search.preview",
        json!({"kind": "file", "id": format!("{workspace}/{word}")}),
    );
    ask(
        &mut app,
        "search.preview",
        json!({"kind": "session", "id": room.session}),
    );
    for of in [workspace.as_str(), word] {
        ask(&mut app, "search.add_files", json!({ "workspace_id": of }));
    }
    ask(&mut app, "search.rebuild", json!({}));
    ask(&mut app, "search.rebuild", json!({ word: word }));
    app.subscribe(0);
    app.until("search.rebuilt");

    let described = goober_engine::describe_protocol();
    let methods = described["methods"].as_array().expect("methods").iter();
    let names = methods.map(|method| method["name"].as_str().expect("a name").to_owned());
    let all: BTreeSet<_> = names.filter(|name| name.starts_with("search.")).collect();
    assert_eq!(called, all);

    assert!(failures.len() > 10, "{}", failures.len());
    for failure in &failures {
        assert!(!canary.is_in(failure.as_bytes()), "{failure}");
        assert!(!failure.contains("\"internal\""), "{failure}");
    }
    for event in app.query("SELECT kind || entity_id || payload FROM events") {
        assert!(!canary.is_in(event[0].as_bytes()), "{event:?}");
    }
    let log = engine.log();
    assert!(log.contains("search.query"), "it says a lot");
    assert!(!canary.is_in(log.as_bytes()), "{log}");
}

/// How often the engine was woken up, and how long it has worked. Apple's
/// processors count that at 24 MHz.
#[allow(unsafe_code)]
fn activity(engine: &Engine) -> (u64, u64) {
    let mut usage = std::mem::MaybeUninit::<libc::rusage_info_v2>::zeroed();
    let pid = engine.pid() as i32;
    // SAFETY: for this flavor the kernel writes one record of this type, which
    // is plain integers.
    let usage = unsafe {
        let result = libc::proc_pid_rusage(pid, libc::RUSAGE_INFO_V2, usage.as_mut_ptr().cast());
        assert_eq!(result, 0);
        usage.assume_init()
    };
    let wakeups = usage.ri_pkg_idle_wkups + usage.ri_interrupt_wkups;
    (wakeups, usage.ri_user_time + usage.ri_system_time)
}

/// Nothing of it runs while nobody searches. An engine that has searched,
/// listed files and made its index again sleeps like any other.
#[test]
fn search_idle_cost() {
    let engine = start();
    let mut app = Follower::enter(&engine);
    let room = app.room(&["ana"]);
    let workspace = id(&app.value("project.get", json!({"id": room.project}))["workspace"]);
    app.call(
        "test.files",
        json!({"workspace": workspace, "paths": ["src/main.rs"]}),
    );
    app.value(
        "session.rename",
        json!({"id": room.session, "title": "quokka"}),
    );
    assert_eq!(app.finds("quokka").len(), 1);
    app.subscribe(0);
    app.call("search.rebuild", json!({}));
    app.until("search.rebuilt");

    // The first rounds can still see threads go to sleep. A timer would be seen
    // in every one.
    let mut seen = Vec::new();
    for _ in 0..10 {
        let (wakeups, worked) = activity(&engine);
        std::thread::sleep(std::time::Duration::from_secs(2));
        let after = activity(&engine);
        seen.push((after.0 - wakeups, after.1 - worked));
        // One per cent of the two seconds.
        let most = 2 * 24_000_000 / 100;
        if seen.last().is_some_and(|it| it.0 <= 1 && it.1 < most) {
            return;
        }
    }
    panic!("wakeups and time in two seconds: {seen:?}");
}
