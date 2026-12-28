//! What documents say, and what they are called, is content. Events, the log and
//! errors have ids and numbers.

mod chat;
mod common;
mod delivery;
mod plan_documents;
mod workspace;

use std::collections::BTreeSet;

use chat::Talk;
use common::{is_of_the_plan_documents, temp_dir};
use delivery::Follower;
use plan_documents::{Write, assistant, having_read, room, start_with_log};
use serde_json::{Value, json};
use workspace::{App, Canary};

/// Every method of documents, where it works and where it is refused, with
/// words that must not be in an event, in the log or in a refusal.
#[test]
fn events_carry_no_text() {
    let engine = start_with_log(temp_dir(), "trace");
    let mut app = Follower::enter(&engine);
    let (room, ana) = room(&mut app);
    let (project, session) = (room.project.as_str(), room.session.as_str());
    let canary = Canary::new();
    let word = canary.0.as_str();
    let (mut called, mut failures) = (BTreeSet::new(), Vec::new());
    let mut ask_for = |app: &mut Follower, method: &str, params: Value| {
        called.insert(method.to_owned());
        let answer = app.ask(method, params);
        failures.extend(answer.get("error").map(Value::to_string));
        answer["result"].clone()
    };
    let hidden = format!("{word}\u{202e}");
    let long = word.repeat(6);
    let text = format!("{word}\n{hidden}\n");
    // Where nothing is.
    for (method, params) in [
        ("docs.get", json!({"id": word})),
        ("docs.history", json!({"id": word})),
        ("docs.archive", json!({"id": word})),
        ("docs.unarchive", json!({"id": word})),
        (
            "docs.save",
            json!({"id": word, "base_version": 1, "text": word}),
        ),
        ("docs.rename", json!({"id": word, "title": word})),
        (
            "docs.create",
            json!({"session_id": word, "title": word, "text": word}),
        ),
        (
            "docs.create",
            json!({"session_id": session, "title": hidden, "text": word}),
        ),
        (
            "docs.create",
            json!({"session_id": session, "title": long, "text": word}),
        ),
        (
            "docs.create",
            json!({"session_id": session, "title": word, "text": word.repeat(3_000)}),
        ),
        (
            "docs.create",
            json!({"session_id": session, "title": word, "text": format!("{word}\n").repeat(4_001)}),
        ),
        (
            "docs.list",
            json!({"project_id": word, "scope": "all", "state": "active"}),
        ),
        (
            "docs.list",
            json!({"project_id": project, "scope": {"session": word}, "state": "active"}),
        ),
        (
            "docs.list",
            json!({"project_id": project, "scope": "all", "state": word}),
        ),
    ] {
        let refused = ask_for(&mut app, method, params);
        assert_eq!(refused, Value::Null, "{method}");
    }

    // Whether an agent may work on them, and whoever is held in a test.
    for id in [room.agents[0].as_str(), word] {
        let on = json!({"id": id, "on": true});
        ask_for(&mut app, "agent.set_plan_documents", on);
    }
    for hold in [json!(false), json!(word)] {
        ask_for(&mut app, "fake.documents", json!({"hold": hold}));
    }

    // And where it works.
    let new = json!({"session_id": session, "title": word, "text": text});
    let made = ask_for(&mut app, "docs.create", new)["value"].clone();
    let of_it = json!({"id": made["id"]});
    let save = |base: u32| {
        let text = format!("{text}{word} more\n");
        json!({"id": made["id"], "base_version": base, "text": text})
    };
    assert_eq!(ask_for(&mut app, "docs.save", save(7)), Value::Null);
    let saved = ask_for(&mut app, "docs.save", save(1));
    assert_eq!(saved["value"]["version"], 2);
    let title = json!({"id": made["id"], "title": format!("{word} b")});
    ask_for(&mut app, "docs.rename", title);
    let whole = ask_for(&mut app, "docs.get", of_it.clone());
    assert!(canary.is_in(whole.to_string().as_bytes()));
    let history = ask_for(&mut app, "docs.history", of_it.clone());
    assert_eq!(history["items"].as_array().expect("a list").len(), 3);
    let list = json!({"project_id": project, "scope": "all", "state": "active"});
    let list = ask_for(&mut app, "docs.list", list);
    assert!(canary.is_in(list.to_string().as_bytes()));

    // Edits, with a word that is there, one that is not and one that is there
    // more than once, and what becomes of them.
    let mut of_others = Vec::new();
    let more = format!("{word} more");
    let edits = |edits: Value| json!({"id": made["id"], "base_version": 3, "edits": edits});
    for refused in [
        json!([{"old": format!("{word} less"), "new": word}]),
        json!([{"old": word, "new": word}]),
        json!([{"old": more, "new": word}, {"old": more, "new": word}]),
        json!([{"old": "", "new": word}]),
        json!([{"old": word}]),
        json!([{"append": word.repeat(2_000)}]),
        json!([]),
    ] {
        assert_eq!(
            ask_for(&mut app, "docs.edit", edits(refused.clone())),
            Value::Null
        );
        let mut params = edits(refused);
        params["by"] = ana.clone();
        of_others.push(app.ask("test.docs_edit", params)["error"].to_string());
    }
    let fits = edits(json!([{"old": more, "new": format!("{word} least")}, {"append": word}]));
    assert_eq!(ask_for(&mut app, "docs.edit", fits)["value"]["version"], 4);
    for (method, spoils) in [
        ("docs.take", false),
        ("docs.leave", false),
        ("docs.take", true),
    ] {
        let least =
            json!([{"old": format!("{word} least"), "new": format!("{word}\n{word} least")}]);
        let id = app.propose(&ana, &made, least);
        let waits = ask_for(&mut app, "docs.get", of_it.clone());
        assert!(canary.is_in(waits["value"]["proposals"].to_string().as_bytes()));
        if spoils {
            app.save(&made, &format!("{word}\n"));
        }
        let done = ask_for(&mut app, method, id);
        assert_eq!(done.is_null(), spoils, "{method}");
    }
    ask_for(&mut app, "docs.take", json!({"proposal_id": word}));
    ask_for(&mut app, "docs.leave", json!({"proposal_id": word}));
    let seen = |id: &Value| json!({"id": id, "version": 2, "read_it": true});
    ask_for(&mut app, "docs.seen", seen(&made["id"]));
    ask_for(&mut app, "docs.seen", seen(&json!(word)));

    ask_for(&mut app, "docs.archive", of_it.clone());
    assert_eq!(ask_for(&mut app, "docs.save", save(3)), Value::Null);
    ask_for(&mut app, "docs.unarchive", of_it.clone());
    let mut last = None;
    for by in [having_read(&ana, "web"), assistant()] {
        last = Some(app.begin_by(&by, session, &text));
        let new = json!({"by": by, "session": word, "title": word, "text": word});
        of_others.push(app.ask("test.docs_create", new)["error"].to_string());
    }

    // What is new, an older version, another plan, and the end.
    let new = ask_for(&mut app, "docs.changes", of_it.clone());
    assert!(canary.is_in(new.to_string().as_bytes()));
    let back = |base: &Value, version: u32| json!({"id": made["id"], "base_version": base, "version": version});
    let now = app.document(&made)["version"].clone();
    ask_for(&mut app, "docs.restore", back(&now, 1));
    ask_for(&mut app, "docs.restore", back(&now, 1));
    let to =
        |from: Value, to: Value| json!({"id": made["id"], "from_session": from, "to_session": to});
    ask_for(&mut app, "docs.move", to(json!(session), Value::Null));
    ask_for(&mut app, "docs.move", to(json!(session), json!(word)));
    ask_for(&mut app, "docs.move", to(Value::Null, json!(word)));
    for method in ["docs.changes", "docs.purge"] {
        assert_eq!(ask_for(&mut app, method, json!({"id": word})), Value::Null);
    }
    let nowhere = json!({"id": word, "base_version": 1, "version": 1});
    ask_for(&mut app, "docs.restore", nowhere);
    let nowhere = json!({"id": word, "from_session": word, "to_session": word});
    ask_for(&mut app, "docs.move", nowhere);

    let bodies = format!("SELECT count(*) FROM content WHERE body LIKE '%{word}%'");
    assert!(app.number(&bodies) > 4, "there was something to find");
    let last = last.expect("a document");
    let purged = ask_for(&mut app, "docs.purge", json!({"id": last["id"]}));
    assert_eq!(purged["value"]["finished"], true);
    let kinds = "SELECT kind FROM events WHERE entity_type = 'plan_document' GROUP BY kind";
    let kinds: Vec<_> = app.query(kinds).concat();
    assert_eq!(
        kinds,
        [
            "document.archived",
            "document.created",
            "document.edited",
            "document.left",
            "document.moved",
            "document.proposed",
            "document.purged",
            "document.renamed",
            "document.restored",
            "document.saved",
            "document.seen",
            "document.stale",
            "document.taken",
            "document.unarchived",
        ]
    );
    for event in app.query("SELECT kind || entity_id || payload FROM events") {
        assert!(!canary.is_in(event[0].as_bytes()), "{event:?}");
    }
    let log = engine.log();
    assert!(log.len() > 1_000 && !canary.is_in(log.as_bytes()), "{log}");

    let described = goober_engine::describe_protocol();
    let methods = described["methods"].as_array().expect("methods").iter();
    let names = methods.map(|method| method["name"].as_str().expect("a name").to_owned());
    let all: BTreeSet<_> = names.filter(|it| is_of_the_plan_documents(it)).collect();
    assert_eq!(called, all);
    for failure in failures.iter().chain(&of_others) {
        assert!(!canary.is_in(failure.as_bytes()), "{failure}");
        assert!(!failure.contains("\"internal\""), "{failure}");
    }
}
