//! Deleting a document for good, finding one before that, and what people are told
//! about both.

mod chat;
mod common;
mod delivery;
mod plan_documents;
#[path = "plan_documents/purged.rs"]
mod purged;
mod search;
mod workspace;

use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};

use chat::Talk;
use delivery::Follower;
use plan_documents::{Write, agent, crash_and_restart, room, start};
use purged::{Canary, Full, GoneAtLast, check_gone, check_there, first_word};
use search::Finds;
use serde_json::{Value, json};
use workspace::App;

const EVENTS: &str = "SELECT count(*) FROM events WHERE entity_type = 'plan_document'";

/// Every version, every title and every change that ever waited is gone from
/// everywhere, and what is beside it is as it was.
#[test]
fn purge_reaches_every_version() {
    let engine = start();
    let mut app = Follower::enter(&engine);
    let (room, ana) = room(&mut app);
    let session = room.session.as_str();
    let dir = engine.data_dir();
    let full = Full::new(&mut app, session, &ana);
    // An older version is what it says twice.
    app.restore(&full.document, 1);
    app.restore(&full.document, 5);
    let beside = Canary::new();
    let kept = app.begin(session, "Kept", &format!("{}\n", beside.text));
    check_there(&dir, &[full.canaries(), vec![&beside]].concat());
    full.check_found(&mut app);

    let of_it = json!({"id": full.document["id"]});
    let done = json!({"finished": true, "blocked_by": null});
    assert_eq!(app.value("docs.purge", of_it.clone()), done);
    check_gone(&mut app, &dir, &full.canaries());
    let log = engine.log();
    for (name, canary) in &full.words {
        assert_eq!(canary.pieces_in(log.as_bytes()), 0, "{name}");
    }
    // No text is left that came with any event of it, whatever it says.
    let left = format!(
        "SELECT count(*) FROM content AS c JOIN events AS e ON e.seq = c.created_seq
         WHERE e.entity_id = {}",
        full.document["id"].to_string().replace('"', "'")
    );
    assert_eq!(app.number(&left), 0);

    // There is nothing to ask about it any more.
    let id = &full.document["id"];
    let events = app.number(EVENTS);
    for (method, params) in [
        ("docs.get", of_it.clone()),
        ("docs.get", json!({"id": id, "version": 1})),
        ("docs.history", of_it.clone()),
        ("docs.changes", of_it.clone()),
        (
            "docs.save",
            json!({"id": id, "base_version": 7, "text": "x"}),
        ),
        (
            "docs.edit",
            json!({"id": id, "base_version": 7, "edits": [{"append": "x"}]}),
        ),
        ("docs.rename", json!({"id": id, "title": "x"})),
        (
            "docs.restore",
            json!({"id": id, "base_version": 7, "version": 1}),
        ),
        ("docs.archive", of_it.clone()),
        ("docs.unarchive", of_it.clone()),
        (
            "docs.seen",
            json!({"id": id, "version": 1, "read_it": true}),
        ),
        (
            "docs.move",
            json!({"id": id, "from_session": session, "to_session": null}),
        ),
        (
            "test.docs_edit",
            json!({"by": ana, "id": id, "base_version": 7, "edits": [{"append": "x"}]}),
        ),
    ] {
        assert_eq!(app.code(method, params), "document_not_found", "{method}");
    }
    for method in ["docs.take", "docs.leave"] {
        assert_eq!(app.code(method, full.waits.clone()), "proposal_not_found");
    }
    let all = json!("all");
    assert_eq!(app.titles(&room.project, &all, "active"), ["Kept"]);
    assert_eq!(app.titles(&room.project, &all, "archived"), [""; 0]);
    assert_eq!(app.number(EVENTS), events);
    // Again: the same answer, and nothing new in the log.
    assert_eq!(app.value("docs.purge", of_it), done);
    assert_eq!(app.number(EVENTS), events);
    let nothing = json!({"id": session});
    assert_eq!(app.code("docs.purge", nothing), "document_not_found");

    // It stays gone when everything is made again.
    assert_eq!(app.call("test.rebuild", json!({})), true);
    app.call("search.rebuild", json!({}));
    app.until("search.rebuilt");
    let engine = crash_and_restart(engine);
    let mut app = Follower::enter(&engine);
    check_gone(&mut app, &dir, &full.canaries());
    assert_eq!(app.text(&kept), format!("{}\n", beside.text));
    assert_eq!(app.finds(first_word(&beside)).len(), 1);
}

/// It goes from wherever it is. Nobody has to bring it back for that.
#[test]
fn a_document_goes_from_the_archive_and_from_a_closed_project() {
    let engine = start();
    let mut app = Follower::enter(&engine);
    let (room, ana) = room(&mut app);
    let dir = engine.data_dir();
    let [one, two] = [(); 2].map(|()| Full::new(&mut app, &room.session, &ana));
    let purge = |app: &mut Follower, full: &Full| {
        let purged = app.value("docs.purge", json!({"id": full.document["id"]}));
        assert_eq!(purged["finished"], true);
        check_gone(app, &dir, &full.canaries());
    };
    app.value("docs.archive", json!({"id": one.document["id"]}));
    purge(&mut app, &one);
    app.value("session.close", json!({"id": room.session}));
    app.value("project.close", json!({"id": room.project}));
    two.check_found(&mut app);
    purge(&mut app, &two);
}

/// Two agents write into a document without a pause while the user deletes it.
/// Whatever comes after that writes nothing.
#[test]
fn what_arrives_after_a_purge_writes_nothing() {
    let engine = start();
    let mut app = Follower::enter(&engine);
    let (room, said) = app.started(&["ana", "bo"]);
    let dir = engine.data_dir();
    let canary = Canary::new();
    let writers = room.agents.iter();
    let writers: Vec<_> = writers
        .map(|it| agent(it, &room.session, &said[1]))
        .collect();
    let made = app.begin_by(&writers[0], &room.session, &format!("{}\n", canary.text));
    let gone = AtomicBool::new(false);
    std::thread::scope(|scope| {
        let threads: Vec<_> = writers
            .iter()
            .map(|by| {
                let (engine, made, gone, text) = (&engine, &made, &gone, &canary.text);
                scope.spawn(move || {
                    let mut own = Follower::enter(engine);
                    let (mut applied, mut version) = (0, 1);
                    loop {
                        let was_gone = gone.load(Ordering::SeqCst);
                        let edits = json!([{"append": format!("{text}\n")}]);
                        let edit = json!({
                            "by": by, "id": made["id"], "base_version": version, "edits": edits,
                        });
                        let answer = own.ask("test.docs_edit", edit);
                        match answer["error"]["code"].as_str() {
                            None => {
                                assert!(!was_gone, "it was written after the purge");
                                let now = &answer["result"]["value"]["version"];
                                version = now.as_u64().expect("a number");
                                applied += 1;
                            }
                            // The other one was faster.
                            Some("document_changed") => version += 1,
                            Some("document_not_found") => return applied,
                            Some(code) => panic!("{code}"),
                        }
                    }
                })
            })
            .collect();
        // Once both have something to lose.
        let _at_last = GoneAtLast(&gone);
        common::wait_for("versions of both", || {
            (app.document(&made)["version"].as_u64() >= Some(12)).then_some(())
        });
        let purged = app.value("docs.purge", json!({"id": made["id"]}));
        gone.store(true, Ordering::SeqCst);
        assert_eq!(purged["finished"], true);
        let applied: Vec<u64> = threads
            .into_iter()
            .map(|it| it.join().expect("no panic"))
            .collect();
        assert!(applied.iter().sum::<u64>() >= 11, "{applied:?}");
    });
    check_gone(&mut app, &dir, &[&canary]);
    let texts = "SELECT count(*) FROM content WHERE kind LIKE 'plan_document%'";
    assert_eq!(app.number(texts), 0);
}

/// What the search says while a document is there: its newest title and
/// text, with a look at the beginning of it.
#[test]
fn a_document_is_found() {
    let engine = start();
    let mut app = Follower::enter(&engine);
    let (room, ana) = room(&mut app);
    let filler = "Something else entirely.\n".repeat(200);
    let text = format!("The wombat digs.\n{filler}The \u{202e}quokka smiles.\n");
    let made = app.begin(&room.session, "About the numbat", &text);
    let id = made["id"].as_str().expect("an id");
    let found = [format!("plan_document {id}")];
    for words in ["wombat", "quokka", "numbat", "numbat quokka", "smil"] {
        assert_eq!(app.finds(words), found, "{words}");
    }
    let hit = |app: &mut Follower, text: &str| {
        let kinds = json!({"text": text, "kinds": ["plan_document"]});
        app.search(kinds)["groups"][0]["hits"][0].take()
    };
    let by_text = hit(&mut app, "quokka");
    let excerpt = by_text["excerpt"]["text"].as_str().expect("a part of it");
    assert!(excerpt.contains("quokka smiles") && excerpt.len() < 1_000);
    assert_eq!(
        by_text["title"],
        json!({"text": "About the numbat", "marks": []})
    );
    assert_eq!(
        (&by_text["state"], &by_text["project_id"]),
        (&json!("active"), &json!(room.project))
    );
    assert_eq!(hit(&mut app, "numbat")["excerpt"], Value::Null);

    // Beside it: which document it is, where it is, and how it begins.
    let of_it = json!({"kind": "plan_document", "id": id});
    let shown = app.value("search.preview", of_it.clone());
    assert_eq!(
        (&shown["kind"], &shown["more"]),
        (&json!("plan_document"), &json!(true))
    );
    assert_eq!(shown["document"], app.document(&made));
    assert_eq!(shown["session"]["id"], *room.session);
    let begins = shown["text"].as_str().expect("a text");
    assert!(begins.starts_with("The wombat digs.\n") && begins.chars().count() == 4_000);

    // A change that only waits is not what it says.
    let waits = app.propose(
        &ana,
        &made,
        json!([{"old": "The wombat digs.", "new": "A bilby."}]),
    );
    assert_eq!(app.finds("bilby"), [""; 0]);
    app.value("docs.take", waits);
    assert_eq!(
        (app.finds("bilby"), app.finds("wombat")),
        (found.to_vec(), vec![])
    );
    app.restore(&made, 1);
    assert_eq!(
        (app.finds("bilby"), app.finds("wombat")),
        (vec![], found.to_vec())
    );
    let title = json!({"id": id, "title": "About the bettong"});
    app.value("docs.rename", title);
    assert_eq!(
        (app.finds("numbat"), app.finds("bettong")),
        (vec![], found.to_vec())
    );

    // In the archive and in no plan it is still found, and says so.
    app.value("docs.archive", json!({"id": id}));
    let out = json!({"id": id, "from_session": room.session, "to_session": null});
    app.value("docs.move", out);
    assert_eq!(hit(&mut app, "wombat")["state"], "archived");
    assert_eq!(
        app.value("search.preview", of_it.clone())["session"],
        Value::Null
    );
    // Where it is not looked for it isn't.
    let of = |scope: Value| json!({"text": "wombat", "scope": scope});
    let there = app.search(of(json!({"project": room.project})));
    assert_eq!(there["groups"][0]["hits"][0]["id"], *id);
    let (_dir, other, _) = plan_documents::another_project(&mut app);
    let elsewhere = app.search(of(json!({"project": other})));
    assert_eq!(elsewhere["groups"], json!([]));

    app.value("docs.purge", json!({"id": id}));
    assert_eq!(app.finds("wombat"), [""; 0]);
    assert_eq!(app.code("search.preview", of_it), "document_not_found");
}

/// A file of the repository, however its lines are broken.
fn read(path: &str) -> String {
    let path = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../..")
        .join(path);
    let text = std::fs::read_to_string(path).expect("reads");
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// What there is room for, what waits, what a mark is, and what none of this can
/// do is said to people, once each, and is what the engine goes by.
#[test]
fn docs_say_what_stays() {
    use goober_protocol::plan_documents::PlanDocumentLimits as Limits;
    let kib = |bytes: usize| format!("{} KiB", bytes / 1024);
    let limits = [
        format!("| Text | {}, and 4,000 lines |", kib(Limits::BYTES)),
        format!("| Title | {} characters |", Limits::TITLE),
        format!("| Documents in use in a project | {} |", Limits::DOCUMENTS),
        format!(
            "| Documents in a project that you didn't begin | {}, with those in the archive |",
            Limits::BY_OTHERS
        ),
        format!(
            "| Edits in one call | {}, and {} together |",
            Limits::EDITS,
            kib(Limits::EDITS_BYTES)
        ),
    ];
    assert_eq!(Limits::LINES, 4_000);
    let others = [
        "| Changes of one writer that wait in a document | 1 |",
        "**An edit that touches a line of yours waits for you**",
        "What a connected tool wants to change always waits",
        "**A mark goes when you say that you have read the document**",
        "| `read_files` |",
        "| `read_web` |",
        "| `outside` |",
        "An agent can write around your words.",
        "Only the [comparison](#what-is-new) shows what was put beside them",
        "the page on which you check a build before it starts",
        "**What a purge doesn't reach** is whatever has left the document: a file that you \
         copied it to, a message or a brief that repeats it, what was already sent to the \
         provider of a model, and backups that Goober didn't make.",
    ];
    let documents = read("docs/PLAN-DOCUMENTS.md");
    for sentence in limits.iter().map(String::as_str).chain(others) {
        assert_eq!(documents.matches(sentence).count(), 1, "{sentence}");
    }
    let protocol = read("docs/PROTOCOL.md");
    for kind in app_kinds() {
        assert!(protocol.contains(&format!("`{kind}`")), "{kind}");
    }
}

/// Every method and every event that there is about documents.
fn app_kinds() -> Vec<String> {
    let described = goober_engine::describe_protocol();
    let methods = described["methods"].as_array().expect("methods").iter();
    let methods = methods.map(|method| method["name"].as_str().expect("a name").to_owned());
    let events = [
        "created",
        "saved",
        "edited",
        "renamed",
        "restored",
        "proposed",
        "taken",
        "left",
        "stale",
        "seen",
        "archived",
        "unarchived",
        "moved",
        "purged",
    ];
    methods
        .filter(|name| name.starts_with("docs."))
        .chain(events.map(|event| format!("document.{event}")))
        .collect()
}
