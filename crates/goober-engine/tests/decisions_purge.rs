//! Deleting what decisions say, with the message, the session or the project that
//! it came from: every copy is gone, or named in the answer.

mod chat;
mod common;
mod decisions;
mod delivery;
mod tasks;
mod workspace;

use std::path::Path;

use chat::{Talk, blocks};
use common::Engine;
use decisions::{
    Decide, another_session, answers, ask, asking_with, crash_and_restart, room, start,
};
use delivery::Follower;
use serde_json::{Value, json};
use tasks::Plan;
use workspace::{App, Canary, files_with, id};

/// Have a backup of the database as it is now, which a purge must reach too.
fn back_up(dir: &Path) {
    let copy = dir.join("goober.db.bak");
    rusqlite::Connection::open(dir.join("goober.db"))
        .expect("opens")
        .execute("VACUUM INTO ?1", [copy.to_str().expect("UTF-8")])
        .expect("copies");
}

/// In how many files of the engine's each of these is.
fn left(engine: &Engine, canaries: &[&Canary]) -> Vec<usize> {
    let left = canaries
        .iter()
        .map(|it| files_with(&engine.data_dir(), &[it]).len());
    left.collect()
}

/// A question in which every text has a canary of its own: the question, two
/// answers and the reason.
struct Asked {
    words: [Canary; 4],
    reply: String,
}

impl Asked {
    fn new() -> Self {
        let words = [Canary::new(), Canary::new(), Canary::new(), Canary::new()];
        let [question, one, two, why] = &words;
        let reply = asking_with(&question.0, &[&one.0, &two.0], 1, &why.0);
        Self { words, reply }
    }

    fn all(&self) -> Vec<&Canary> {
        self.words.iter().collect()
    }
}

/// What is listed as a copy, as `kind id`.
fn copies(purged: &Value) -> Vec<String> {
    let copies = purged["copies"].as_array().expect("a list").iter();
    copies
        .map(|it| format!("{} {}", it["kind"].as_str().expect("a kind"), id(it)))
        .collect()
}

fn told_in(app: &mut Follower, decision: &Value) -> Vec<String> {
    let sql = format!(
        "SELECT message_id FROM decision_told WHERE decision_id = '{}' ORDER BY created_seq",
        decision["id"].as_str().expect("an id")
    );
    app.query(&sql).into_iter().flatten().collect()
}

/// A question goes with its message. What the user made of one stays and is
/// named, with every message that told of it and every run that was given it.
#[test]
fn decisions_purge_reach() {
    let engine = start();
    let mut app = Follower::enter(&engine);
    let room = room(&mut app, &["ana"]);
    let (project, one) = (room.project.as_str(), room.session.as_str());
    let two = another_session(&mut app, project, &room.agents);
    let [open, made] = [Asked::new(), Asked::new()];
    let waits = ask(&mut app, one, None, &open.reply);
    let decided = ask(&mut app, one, None, &made.reply);
    // Decided in the first session, and given to a build of another one.
    let decided = app.choose(&decided, 1).expect("decides");
    app.put_into(&decided, Some(&two)).expect("moves");
    let (run, text) = app.build(&two);
    assert!(text.contains(&made.words[1].0) && !text.contains(&made.words[2].0));
    let told = told_in(&mut app, &decided);
    assert_eq!(told.len(), 1);
    back_up(&engine.data_dir());
    assert!(
        left(&engine, &[open.all(), made.all()].concat())
            .iter()
            .all(|it| *it >= 2)
    );

    let purged = app.value("message.purge", json!({"id": waits["message_id"]}));
    assert_eq!(
        (&purged["finished"], copies(&purged)),
        (&json!(true), vec![])
    );
    let counts = json!({"dropped": 1, "kept": 0, "left_without_plan": 0});
    assert_eq!(purged["decisions"], counts);
    assert_eq!(left(&engine, &open.all()), [0; 4]);
    let now = app.decision(&id(&waits));
    assert_eq!(
        (&now["state"], &now["question"]),
        (&json!("dropped"), &json!("purged"))
    );
    assert_eq!(answers(&now), ["purged"; 2]);
    assert_eq!(app.in_inbox(), [] as [Value; 0]);
    assert_eq!(app.marks(project).0, 0);
    let below = app.below(one);
    assert_eq!(
        below,
        ["Decision 1 needs no answer any more", "You made Decision 2"]
    );

    // The one that was made is named, and so is what repeats it.
    let purged = app.value("message.purge", json!({"id": decided["message_id"]}));
    let expected = [
        format!("decided {}", id(&decided)),
        format!("decision {}", told[0]),
        format!("brief {run}"),
    ];
    assert_eq!(copies(&purged), expected);
    let counts = json!({"dropped": 0, "kept": 1, "left_without_plan": 0});
    assert_eq!(purged["decisions"], counts);
    assert_eq!(app.decision(&id(&decided))["state"], "decided");
    assert_eq!(
        left(&engine, &made.all())
            .iter()
            .filter(|it| **it > 0)
            .count(),
        4
    );
    // Naming it changes nothing, so it is named again.
    let again = app.value("message.purge", json!({"id": decided["message_id"]}));
    assert_eq!(copies(&again), expected);

    let purged = json!({"id": decided["message_id"], "copies": true});
    let purged = app.value("message.purge", purged);
    assert_eq!(copies(&purged), [format!("brief {run}")]);
    assert_eq!(left(&engine, &made.all()), [0; 4]);
    assert_eq!(app.told(), ["purged"]);
    let page = app.page(one);
    let last = page["messages"].as_array().expect("a list").last();
    let last = last.expect("the message");
    assert_eq!(
        (&last["kind"], &last["decision"]),
        (&json!("decision"), &Value::Null)
    );
    // What a build was given says that it was given something, and no more.
    let of_run = app.value("decisions.of_run", json!({"id": run}));
    assert_eq!(of_run["decisions"][0]["question"], "purged");
    assert_eq!(app.for_handoff(&two)["decided"], json!([]));

    // Also for an engine that starts from what is left.
    assert_eq!(app.call("test.rebuild", json!({})), true);
    drop(app);
    let engine = crash_and_restart(engine);
    let mut app = Follower::enter(&engine);
    assert_eq!(left(&engine, &[open.all(), made.all()].concat()), [0; 8]);
    assert_eq!(app.told(), ["purged"]);
}

/// Every revision goes, also one that is not shown any more.
#[test]
fn an_older_revision_goes_too() {
    for is_decided in [false, true] {
        let engine = start();
        let mut app = Follower::enter(&engine);
        let room = room(&mut app, &["ana"]);
        let session = room.session.as_str();
        let first = Asked::new();
        let decision = ask(&mut app, session, None, &first.reply);
        let own = Canary::new();
        let revised = json!({
            "decision": decision["id"], "question": own.0, "answers": [own.0.clone() + " 1", "No"],
        });
        assert_eq!(app.call("test.revise", revised), 2);
        // What was on the screen before is not what there is now.
        assert_eq!(app.choose(&decision, 1), Err("decision_stale".to_owned()));
        let decision = app.decision(&id(&decision));
        assert_eq!(decision["question"]["text"], own.0);
        assert_eq!(decision["asked_by"]["kind"], "user");
        if is_decided {
            app.choose(&decision, 1).expect("decides");
        }
        let all = [first.all(), vec![&own]].concat();
        back_up(&engine.data_dir());
        let purge = json!({"id": decision["message_id"], "copies": is_decided});
        let purged = app.value("message.purge", purge);
        assert_eq!(copies(&purged), [""; 0]);
        assert_eq!(left(&engine, &all), [0; 5]);
        assert_eq!(app.call("test.rebuild", json!({})), true);
    }
}

/// The message about a decision was quoted when its thread came back as a whole.
#[test]
fn it_is_gone_where_a_thread_came_back() {
    let engine = start();
    let mut app = Follower::enter(&engine);
    let room = room(&mut app, &["ana"]);
    let session = room.session.as_str();
    app.says(session, None, "Hello.");
    let hello = id(&app.page(session)["messages"][0]);
    let thread = app.fork(session, None, &hello);
    let asked = Asked::new();
    let decision = ask(&mut app, session, Some(&thread), &asked.reply);
    app.choose(&decision, 1).expect("decides");
    app.merge(&thread, json!({"mode": "full"})).expect("merges");
    app.says(session, None, "Fine.");
    let seen = |app: &mut Follower| app.view(session, None).concat();
    let answer = &asked.words[1].0;
    // In the reply that asked and in what Goober says of it.
    assert_eq!(seen(&mut app).matches(answer.as_str()).count(), 2);
    let told = told_in(&mut app, &decision);
    // The question alone: what tells of it is still quoted, and named.
    let purged = app.value("message.purge", json!({"id": decision["message_id"]}));
    let copied = copies(&purged);
    assert!(
        copied.contains(&format!("decision {}", told[0])),
        "{copied:?}"
    );
    assert_eq!(seen(&mut app).matches(answer.as_str()).count(), 1);
    let purged = json!({"id": decision["message_id"], "copies": true});
    app.value("message.purge", purged);
    assert_eq!(seen(&mut app).matches(answer.as_str()).count(), 0);
    assert_eq!(left(&engine, &asked.all()), [0; 4]);
    // Nothing of how it was built stays behind either.
    assert_eq!(app.call("test.rebuild", json!({})), true);
}

/// A message that tells of a decision can be deleted by itself. It says what
/// else says that.
#[test]
fn only_what_was_told() {
    let engine = start();
    let mut app = Follower::enter(&engine);
    let room = room(&mut app, &["ana"]);
    let session = room.session.as_str();
    let asked = Asked::new();
    let decision = ask(&mut app, session, None, &asked.reply);
    app.choose(&decision, 2).expect("decides");
    let told = told_in(&mut app, &decision).remove(0);
    let purged = app.value("message.purge", json!({"id": told}));
    assert_eq!(copies(&purged), [format!("decided {}", id(&decision))]);
    assert_eq!(app.told(), ["purged"]);
    let now = app.decision(&id(&decision));
    assert_eq!(
        (&now["state"], &now["told"]),
        (&json!("decided"), &Value::Null)
    );
    // It has been told once, and that was it.
    app.value("session.close", json!({"id": session}));
    app.value("session.reopen", json!({"id": session}));
    assert_eq!(app.told(), ["purged"]);
    app.says(session, None, "Fine.");
    let request = app.requests("openai").pop().expect("a request");
    assert!(
        blocks(&request)
            .concat()
            .contains("[Goober]: (This message was deleted.)")
    );
    // The message that asked still says it.
    assert_eq!(
        left(&engine, &asked.all())
            .iter()
            .filter(|it| **it > 0)
            .count(),
        4
    );
}

/// With a session goes what was asked in it and its plan, wherever its questions
/// went. What came in from elsewhere stays, in no plan.
#[test]
fn session_purge_reach() {
    let engine = start();
    let mut app = Follower::enter(&engine);
    let room = room(&mut app, &["ana", "ben"]);
    let (project, one) = (room.project.as_str(), room.session.as_str());
    let two = another_session(&mut app, project, &room.agents);
    let [waits, made, came, let_go] = [Asked::new(), Asked::new(), Asked::new(), Asked::new()];
    let waiting = ask(&mut app, one, None, &waits.reply);
    app.put_into(&waiting, Some(&two)).expect("moves");
    let decided = ask(&mut app, one, None, &made.reply);
    let decided = app.choose(&decided, 1).expect("decides");
    let came_in = ask(&mut app, &two, None, &came.reply);
    app.put_into(&came_in, Some(one)).expect("moves");
    let hello = id(&app.page(one)["messages"][0]);
    let thread = app.fork(one, None, &hello);
    app.talk(one, Some(&thread), "@ben go on.", &[&let_go.reply]);
    app.value("thread.discard", json!({"id": thread}));
    let (run, _) = app.build(one);
    back_up(&engine.data_dir());

    let purged = app.value("session.purge", json!({"id": one}));
    let counts = json!({"dropped": 1, "kept": 1, "left_without_plan": 2});
    assert_eq!(purged["decisions"], counts);
    // What was told in the session went with it. The run was given both.
    let expected = [format!("decided {}", id(&decided)), format!("brief {run}")];
    assert_eq!(copies(&purged), expected);
    assert_eq!(left(&engine, &waits.all()), [0; 4]);
    assert_eq!(left(&engine, &let_go.all()), [0; 4]);
    assert_eq!(app.told(), ["purged"]);
    let list = app.decisions_in(project, &json!("none"));
    assert_eq!(
        (list["open"][0]["id"].clone(), &list["decided"]),
        (came_in["id"].clone(), &json!(1))
    );
    assert_eq!(
        app.decisions_in(project, &json!({"session": two}))["open"],
        json!([])
    );

    let purged = app.value("session.purge", json!({"id": one, "copies": true}));
    assert_eq!(copies(&purged), [format!("brief {run}")]);
    assert_eq!(left(&engine, &made.all()), [0; 4]);
    assert!(left(&engine, &came.all()).iter().all(|it| *it > 0));
    app.choose(&came_in, 1).expect("still decides");
    assert_eq!(app.call("test.rebuild", json!({})), true);
}

/// With a project goes everything that it ever asked. Not while somebody is
/// writing who sees it.
#[test]
fn project_purge_reach() {
    let engine = start();
    let mut app = Follower::enter(&engine);
    let room = room(&mut app, &["ana"]);
    let (project, session) = (room.project.as_str(), room.session.as_str());
    let all = [Asked::new(), Asked::new(), Asked::new()];
    ask(&mut app, session, None, &all[0].reply);
    let decision = ask(&mut app, session, None, &all[1].reply);
    let decided = app.choose(&decision, 1).expect("decides");
    let changed = ask(&mut app, session, None, &all[2].reply);
    let revised = json!({
        "decision": changed["id"], "question": "Anew?", "answers": ["Yes", "No"],
    });
    app.call("test.revise", revised);
    let own_words = all.iter().flat_map(Asked::all).collect::<Vec<_>>();
    back_up(&engine.data_dir());

    app.script("openai", json!([{"text": ["Well"], "open": true}]));
    app.say(session, "Go on.");
    app.until_text("Well");
    app.value("project.close", json!({"id": project}));
    assert_eq!(
        app.code("project.purge", json!({"id": project})),
        "session_busy"
    );
    app.more("openai", json!({"text": [" then."]}));
    app.until("burst.finished");
    assert_eq!(app.decision(&id(&decided)), decided);

    app.value("project.purge", json!({"id": project}));
    // The conversation is not the project's own, so what was said there stays. Of
    // the decisions nothing is left.
    let of_decisions = "SELECT count(*) FROM content WHERE kind = 'decision'";
    assert_eq!(app.number(of_decisions), 0);
    assert_eq!(app.told(), ["purged"]);
    let sessions = app.query("SELECT id FROM session");
    for session in sessions.into_iter().flatten() {
        app.value("session.purge", json!({"id": session}));
    }
    assert_eq!(left(&engine, &own_words), [0; 12]);
    assert_eq!(app.call("test.rebuild", json!({})), true);
}

/// Nobody may be on the way to a provider with what is being deleted, in
/// whichever session that is.
#[test]
fn purge_waits_for_whoever_writes() {
    let engine = start();
    let mut app = Follower::enter(&engine);
    let room = room(&mut app, &["ana"]);
    let (project, session) = (room.project.as_str(), room.session.as_str());
    app.says(session, None, "Hello.");
    let hello = id(&app.page(session)["messages"][0]);
    let thread = app.fork(session, None, &hello);
    let asked = Asked::new();
    let decision = ask(&mut app, session, Some(&thread), &asked.reply);
    let handoff = json!({"mode": "handoff", "text": "Go on there."});
    app.merge(&thread, handoff).expect("hands it off");
    let decided = app.choose(&decision, 1).expect("decides");
    let there = decided["told"]["session_id"]
        .as_str()
        .expect("an id")
        .to_owned();
    assert_ne!(there, session);

    app.script("openai", json!([{"text": ["Well"], "open": true}]));
    app.say(&there, "Go on.");
    app.until_text("Well");
    // Its message is in a thread where nobody writes, but what tells of it is not.
    let message = decision["message_id"].clone();
    let with_copies = json!({"id": message, "copies": true});
    assert_eq!(
        app.code("message.purge", with_copies.clone()),
        "session_busy"
    );
    app.value("project.close", json!({"id": project}));
    assert_eq!(
        app.code("project.purge", json!({"id": project})),
        "session_busy"
    );
    assert_eq!(app.decision(&id(&decided)), decided);
    app.more("openai", json!({"text": [" then."]}));
    app.until("burst.finished");
    let purged = app.value("message.purge", with_copies);
    assert_eq!(
        copies(&purged)
            .iter()
            .filter(|it| it.starts_with("dec"))
            .count(),
        0
    );
    assert_eq!(left(&engine, &asked.all()), [0; 4]);
}
