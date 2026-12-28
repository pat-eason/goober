//! What becomes of the documents of a project when its name and its folder are
//! deleted for good.

mod chat;
mod common;
mod delivery;
mod plan_documents;
#[path = "plan_documents/purged.rs"]
mod purged;
mod search;
mod workspace;

use std::io::{BufRead, BufReader, Write as _};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};

use chat::Talk;
use delivery::Follower;
use plan_documents::{Write, another_project, assistant, crash_and_restart, room, start};
use purged::{Canary, Full, GoneAtLast, check_gone, check_there, columns_with};
use serde_json::{Value, json};
use workspace::App;

const EVENTS: &str = "SELECT count(*) FROM events WHERE entity_type = 'plan_document'";
const TEXTS: &str = "SELECT count(*) FROM content WHERE kind LIKE 'plan_document%'";

fn purge(app: &mut Follower, project: &str) -> Value {
    app.value("project.purge", json!({"id": project}))
}

/// Every document goes, wherever in the project it is, and nothing else does.
#[test]
fn project_purge_takes_its_documents() {
    let engine = start();
    let mut app = Follower::enter(&engine);
    let (room, ana) = room(&mut app);
    let (project, session) = (room.project.as_str(), room.session.as_str());
    let dir = engine.data_dir();
    let (_dir, _, far) = another_project(&mut app);
    let stays = Full::new(&mut app, &far, &assistant());

    // In a plan, in the archive, in no plan, and in that of a closed session.
    let second = app.session(project);
    let in_plan = Full::new(&mut app, session, &ana);
    let archived = Full::new(&mut app, session, &ana);
    app.value("docs.archive", json!({"id": archived.document["id"]}));
    let in_none = Full::new(&mut app, session, &ana);
    let out = json!({
        "id": in_none.document["id"], "from_session": session, "to_session": null,
    });
    app.value("docs.move", out);
    let in_closed = Full::new(&mut app, &second, &assistant());
    app.value("session.close", json!({"id": second}));
    let goes: Vec<_> = [&in_plan, &archived, &in_none, &in_closed]
        .into_iter()
        .flat_map(Full::canaries)
        .collect();
    check_there(&dir, &[goes.clone(), stays.canaries()].concat());

    // As long as it is open nothing happens.
    let events = app.number(EVENTS);
    let params = json!({"id": project});
    assert_eq!(app.code("project.purge", params.clone()), "project_open");
    assert_eq!(app.number(EVENTS), events);
    in_plan.check_found(&mut app);

    app.value("project.close", params);
    let purged = purge(&mut app, project);
    assert_eq!(
        (&purged["finished"], &purged["blocked_by"]),
        (&json!(true), &Value::Null)
    );
    check_gone(&mut app, &dir, &goes);
    assert_eq!(app.number(EVENTS), events + 4);
    for scope in [json!("all"), json!("none"), json!({"session": session})] {
        for state in ["active", "archived"] {
            assert_eq!(app.titles(project, &scope, state), [""; 0]);
        }
    }
    for full in [&in_plan, &archived, &in_none, &in_closed] {
        let of_it = json!({"id": full.document["id"]});
        assert_eq!(app.code("docs.get", of_it), "document_not_found");
        let waits = full.waits.clone();
        assert_eq!(app.code("docs.take", waits), "proposal_not_found");
    }

    // The one of the other project is as it was, with everything it ever said.
    stays.check_found(&mut app);
    for (name, canary) in &stays.words {
        let columns = columns_with(&dir, canary);
        assert!(columns.contains(&"content.body".to_owned()), "{name}");
    }
    let whole = app.whole(&stays.document);
    assert_eq!(whole["proposals"][0]["fits"], true);
    assert_eq!(app.history(&stays.document).len(), 5);

    // Again: the same answer, and nothing new in the log.
    let all = "SELECT count(*) FROM events";
    let events = app.number(all);
    assert_eq!(purge(&mut app, project), purged);
    assert_eq!(app.number(all), events);
    assert_eq!(app.call("test.rebuild", json!({})), true);
    let engine = crash_and_restart(engine);
    let mut app = Follower::enter(&engine);
    check_gone(&mut app, &dir, &goes);
    assert_eq!(app.whole(&stays.document), whole);
}

/// Another program reads the database, so the old bytes have to stay in it for
/// now. Nobody is told that it is done, and the same question finishes it.
#[test]
fn a_blocked_purge_is_finished_later() {
    let engine = start();
    let mut app = Follower::enter(&engine);
    let (room, ana) = room(&mut app);
    let dir = engine.data_dir();
    let full = Full::new(&mut app, &room.session, &ana);
    app.value("project.close", json!({"id": room.project}));

    let mut other = Command::new("/usr/bin/sqlite3")
        .arg("-readonly")
        .arg(dir.join("goober.db"))
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .expect("sqlite3 runs");
    let mut ask = other.stdin.take().expect("stdin");
    ask.write_all(b"BEGIN; SELECT 'reading', count(*) FROM events;\n")
        .expect("writes");
    let mut said = String::new();
    let mut lines = BufReader::new(other.stdout.take().expect("stdout"));
    lines.read_line(&mut said).expect("reads");
    assert!(said.starts_with("reading"), "{said}");

    let purged = purge(&mut app, &room.project);
    assert_eq!(
        (&purged["finished"], &purged["blocked_by"]),
        (&json!(false), &json!("database_in_use"))
    );
    // Goober has nothing of it any more, and the files still have.
    assert_eq!(app.number(TEXTS), 0);
    let of_it = json!({"id": full.document["id"]});
    assert_eq!(app.code("docs.get", of_it), "document_not_found");
    let left = Canary::any_of(full.canaries());
    assert!(!search::files_with_letters(&dir, &left).is_empty());
    assert_eq!(purge(&mut app, &room.project)["finished"], false);

    drop(ask);
    assert!(other.wait().expect("ends").success());
    assert_eq!(purge(&mut app, &room.project)["finished"], true);
    check_gone(&mut app, &dir, &full.canaries());
}

/// An agent, the assistant and a connected tool write without a pause while the
/// user closes the project and deletes it. What arrives after that writes
/// nothing: no version, no change that waits and no new document.
#[test]
fn nothing_comes_back_after_a_project_purge() {
    let engine = start();
    let mut app = Follower::enter(&engine);
    let (room, ana) = room(&mut app);
    let (project, session) = (room.project.as_str(), room.session.as_str());
    let dir = engine.data_dir();
    let tool = app.pair("change", json!([project]));
    let canary = Canary::new();
    let text = format!("{}\n", canary.text);
    let made = app.begin_by(&ana, session, &text);
    let gone = AtomicBool::new(false);
    std::thread::scope(|scope| {
        let threads: Vec<_> = [&ana, &assistant(), &tool]
            .into_iter()
            .cloned()
            .map(|by| {
                let (engine, made, gone, text) = (&engine, &made, &gone, &text);
                scope.spawn(move || {
                    let mut own = Follower::enter(engine);
                    let (mut done, mut version) = (0_u32, 1_u64);
                    loop {
                        let was_gone = gone.load(Ordering::SeqCst);
                        let new = json!({
                            "by": by, "session": session, "title": "Another", "text": text,
                        });
                        let edit = json!({
                            "by": by, "id": made["id"], "base_version": version,
                            "edits": [{"append": text}],
                        });
                        let mut refused = 0;
                        for (method, params) in
                            [("test.docs_create", new), ("test.docs_edit", edit)]
                        {
                            let answer = own.ask(method, params);
                            match answer["error"]["code"].as_str() {
                                None => {
                                    assert!(!was_gone, "{method} wrote after the purge");
                                    done += 1;
                                }
                                Some("document_changed") => version += 1,
                                Some("too_many_by_others" | "too_many_documents") => {}
                                Some("project_closed" | "document_not_found") => refused += 1,
                                Some(code) => panic!("{method}: {code}"),
                            }
                        }
                        if was_gone {
                            assert_eq!(refused, 2);
                            return done;
                        }
                    }
                })
            })
            .collect();
        // Once there is something to lose of all of them.
        let waits = "SELECT count(*) FROM plan_document_proposal WHERE state = 'waiting'";
        let _at_last = GoneAtLast(&gone);
        common::wait_for("versions and a change that waits", || {
            let versions = app.document(&made)["version"].as_u64();
            (versions >= Some(6) && app.number(waits) > 0).then_some(())
        });
        app.value("project.close", json!({"id": project}));
        let purged = purge(&mut app, project);
        gone.store(true, Ordering::SeqCst);
        assert_eq!(purged["finished"], true);
        for thread in threads {
            assert!(thread.join().expect("no panic") > 0);
        }
    });
    check_gone(&mut app, &dir, &[&canary]);
    assert_eq!(app.number(TEXTS), 0);
    let left = "SELECT count(*) FROM plan_document_proposal WHERE state = 'waiting'";
    assert_eq!(app.number(left), 0);
}
