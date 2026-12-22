//! A database from before every session had a plan of its own.

mod chat;
mod common;
mod delivery;
mod tasks;
mod workspace;

use std::fs;
use std::path::{Path, PathBuf};

use chat::Talk;
use common::data_dir;
use delivery::Follower;
use nix::sys::signal::Signal;
use rusqlite::Connection;
use serde_json::{Value, json};
use tasks::{Build, Plan, ids, in_review, line, room, start, start_in, with_list};
use workspace::{App, id};

/// The files of the migrations up to the one that gave every session a plan.
fn migrations_before() -> Vec<PathBuf> {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../goober-store/migrations");
    let files = fs::read_dir(dir).expect("lists");
    let mut files: Vec<_> = files.map(|it| it.expect("an entry").path()).collect();
    files.retain(|it| it.extension().is_some_and(|it| it == "sql"));
    files.sort();
    let mine = |it: &PathBuf| it.to_string_lossy().ends_with("_plan_session.sql");
    let at = files.iter().position(mine).expect("it is there");
    files.truncate(at);
    files
}

fn texts(db: &Connection, sql: &str) -> Vec<String> {
    let mut statement = db.prepare(sql).expect("prepares");
    let rows = statement.query_map([], |row| row.get(0)).expect("runs");
    rows.collect::<Result<_, _>>().expect("reads")
}

/// Write the database again as a build would have that knew of no plans: with its
/// tables, and without anything in the log that they have no place for.
fn make_old(dir: &Path) {
    let (now, old) = (dir.join("goober.db"), dir.join("old.db"));
    let db = Connection::open(&old).expect("opens");
    db.execute_batch("PRAGMA foreign_keys = OFF").expect("sets");
    let files = migrations_before();
    for file in &files {
        let sql = fs::read_to_string(file).expect("reads");
        db.execute_batch(&sql).expect("is made");
    }
    let triggers = "SELECT sql FROM main.sqlite_schema WHERE type = 'trigger'";
    let triggers = texts(&db, triggers);
    let names = "SELECT name FROM main.sqlite_schema WHERE type = 'trigger'";
    for name in texts(&db, names) {
        db.execute_batch(&format!("DROP TRIGGER {name}"))
            .expect("drops");
    }
    let path = now.to_str().expect("a path");
    db.execute("ATTACH ?1 AS now", [path]).expect("attaches");
    // The search is made again from the rest, and the list of copies is part of the
    // migrations.
    let tables = texts(
        &db,
        "SELECT name FROM main.sqlite_schema WHERE type = 'table'
           AND name NOT GLOB 'search_*' AND name NOT GLOB 'sqlite_*' AND name <> 'content_copy'",
    );
    assert!(tables.len() > 30, "{tables:?}");
    for table in tables {
        let columns =
            format!("SELECT '\"' || name || '\"' FROM pragma_table_info('{table}', 'main')");
        let columns = texts(&db, &columns).join(", ");
        let copy =
            format!("INSERT INTO main.{table} ({columns}) SELECT {columns} FROM now.{table}");
        db.execute_batch(&copy).expect(&table);
    }
    let versions = "SELECT sql FROM now.sqlite_schema WHERE name = 'schema_version'";
    db.execute_batch(&texts(&db, versions)[0]).expect("is made");
    let versions = format!(
        "INSERT INTO main.schema_version
         SELECT * FROM now.schema_version WHERE version <= {}",
        files.len()
    );
    db.execute_batch(&versions).expect("copies");

    let mut changed = 0;
    let events = "SELECT seq || ' ' || payload FROM main.events ORDER BY seq";
    for event in texts(&db, events) {
        let (seq, payload) = event.split_once(' ').expect("both");
        let mut payload: Value = serde_json::from_str(payload).expect("parses");
        let mut gone = 0;
        for row in payload["rows"].as_array_mut().into_iter().flatten() {
            let column = match row["table"].as_str() {
                Some("task") => "plan_session_id",
                Some("task_confirmation") => "session_id",
                _ => continue,
            };
            let set = row["set"].as_object_mut();
            gone += usize::from(set.is_some_and(|it| it.remove(column).is_some()));
        }
        if gone > 0 {
            let data = payload["data"].as_object_mut().expect("an object");
            data.remove("session_id");
            data.remove("plan_session_id");
            let new = (payload.to_string(), seq);
            db.execute("UPDATE main.events SET payload = ?1 WHERE seq = ?2", new)
                .expect("updates");
            changed += 1;
        }
    }
    assert!(changed > 0);
    let left = "SELECT count(*) || '' FROM main.events WHERE payload LIKE '%plan_session_id%'";
    assert_eq!(texts(&db, left), ["0"]);
    for trigger in triggers {
        db.execute_batch(&trigger).expect("is made");
    }
    db.execute_batch("DETACH now").expect("detaches");
    db.close().expect("closes");
    for beside in ["goober.db-wal", "goober.db-shm"] {
        let _ = fs::remove_file(dir.join(beside));
    }
    fs::rename(old, now).expect("moves");
}

const CONFIRMATIONS: &str = "SELECT id, state || coalesce(' ' || void_code, ''),
    coalesce(session_id, 'none') FROM task_confirmation ORDER BY created_seq";

/// What was confirmed then starts nothing now, and stands in nobody's way.
#[test]
fn old_confirmation_rows_safe() {
    let engine = start();
    let mut app = Follower::enter(&engine);
    let room = room(&mut app, &["ana"]);
    let (project, session) = (room.project.as_str(), room.session.as_str());
    let accept = |app: &mut Follower, title: &str| {
        app.says(session, None, &with_list(&[&line(title)]));
        let waits = tasks::first(app, project);
        id(&app.accept(&waits).expect("accepts"))
    };
    let asked = accept(&mut app, "Asked for");
    let used = app.confirmed(project);
    let begun = app.begin(project, Some(&used)).expect("starts");
    let read = accept(&mut app, "Read and confirmed");
    let replaced = app.confirmed(project);
    let confirmed = app.confirmed(project);
    let by_hand = id(&app.add_to(project, Some(session), "By hand"));
    let run = app.of_run(&begun["run"]);

    engine.signal(Signal::SIGKILL);
    let (_, dir) = engine.wait();
    make_old(&data_dir(&dir));

    // It starts, although it has to end the one that is still there.
    let engine = start_in(dir);
    let mut app = Follower::enter(&engine);
    let old = [
        [&*used, "used", "none"],
        [&*replaced, "void replaced", "none"],
        [&*confirmed, "void engine_restarted", "none"],
    ];
    assert_eq!(app.query(CONFIRMATIONS), old);

    // Every task is in the plan of the session that it came from.
    let of_session = app.list_in(project, &json!({"session": session}));
    assert_eq!(ids(&of_session["tasks"]), [&*asked, &read]);
    let of_none = app.list_in(project, &json!("none"));
    assert_eq!(ids(&of_none["tasks"]), [&*by_hand]);

    // No session's start gets anything of them.
    let empty = app.session(project);
    let runs = app.number("SELECT count(*) FROM coding_run");
    for [confirmation, ..] in old {
        for session in [session, &empty] {
            let begun = app.begin_of(project, session, Some(confirmation));
            assert_eq!(begun, Err("confirmation_other_session".to_owned()));
            let start = json!({
                "project": project, "session": session, "confirmation": confirmation,
                "was_shown": true,
            });
            assert_eq!(app.code("test.start", start), "confirmation_other_session");
        }
    }
    assert_eq!(app.number("SELECT count(*) FROM coding_run"), runs);
    assert_eq!(app.query(CONFIRMATIONS), old);

    // Nor does a review say that the user has read a task because of them.
    let review = app.review_of(project, session);
    assert_eq!(in_review(&review), [&*read]);
    let mark = |review: &Value| {
        let task = &review["tasks"][0];
        (task["since_last"].clone(), task["seen"].clone())
    };
    assert_eq!(mark(&review), (json!("new"), json!(false)));
    assert_eq!(app.call("test.rebuild", json!({})), true);
    assert_eq!(app.query(CONFIRMATIONS), old);

    // What was started then is still known, and all goes on from here.
    assert_eq!(app.of_run(&begun["run"]), run);
    let confirmation = app.confirmed_of(project, session);
    let again = app.review_of(project, session);
    assert_eq!(mark(&again), (json!("same"), json!(true)));
    assert_eq!(app.query(CONFIRMATIONS)[..3], old);
    let begun = app.begin_of(project, session, Some(&confirmation));
    begun.expect("starts");
    assert_eq!(app.call("test.rebuild", json!({})), true);
}
