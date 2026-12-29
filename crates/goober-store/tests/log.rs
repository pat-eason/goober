//! The event log and the tables made from it.

mod common;

use std::collections::BTreeSet;

use common::{BLOB, Canary, data_dir, database, projections, raw, read_raw, seed, seed_first};
use goober_store::{
    Actor, ContentKind, Id, NewEvent, PurgeOutcome, RowChange, Store, StoreError, StoreOptions,
    Value,
};

fn counts(dir: &std::path::Path) -> (i64, i64, i64) {
    let count = |table: &str| {
        raw(dir)
            .query_row(&format!("SELECT count(*) FROM {table}"), [], |row| {
                row.get(0)
            })
            .expect("counts")
    };
    (count("events"), count("content"), count("profile"))
}

/// An event that is fine, and a row that depends on it.
fn profile_event(tx: &mut goober_store::WriteTx<'_>) -> Result<i64, StoreError> {
    let name = tx.text(ContentKind::PROFILE, "Robin");
    let id = Id::new();
    tx.append(
        NewEvent::new(Actor::User, "profile.created", "profile", &id).row(RowChange::insert(
            "profile",
            [("id", (&id).into())],
            [
                ("name_content_id", (&name).into()),
                ("updated_seq", Value::SEQ),
            ],
        )),
    )
}

#[test]
fn atomic() {
    let dir = data_dir();
    let store = Store::open(dir.path()).expect("opens");
    store.write(profile_event).expect("works");
    assert_eq!(counts(dir.path()), (1, 1, 1));

    // Between the event, which succeeds, and the row, which does not.
    raw(dir.path())
        .execute_batch(
            "CREATE TRIGGER fault BEFORE INSERT ON profile
             BEGIN SELECT RAISE(ABORT, 'injected'); END",
        )
        .expect("creates");
    let failed = store.write(profile_event);
    assert!(matches!(&failed, Err(StoreError::Constraint(why)) if why == "injected"));
    assert_eq!(counts(dir.path()), (1, 1, 1), "neither is visible");

    raw(dir.path())
        .execute_batch("DROP TRIGGER fault")
        .expect("drops");
    // After both, by an error and by a panic.
    let failed = store.write(|tx| {
        profile_event(tx)?;
        Err::<(), _>(StoreError::Closed)
    });
    assert!(matches!(failed, Err(StoreError::Closed)));
    let failed = store.write(|tx| {
        let seq = profile_event(tx)?;
        if seq > 0 {
            panic!("a fault in a command");
        }
        Ok::<_, StoreError>(())
    });
    assert!(matches!(failed, Err(StoreError::Panicked)));
    assert_eq!(counts(dir.path()), (1, 1, 1));

    let done = store.write(profile_event).expect("the writer still works");
    assert_eq!(done.last_seq, done.value);
    assert_eq!(counts(dir.path()), (2, 2, 2));
}

/// A read that starts when a commit is announced finds it, and nothing is
/// announced that was undone or wrote no event.
#[test]
fn commits_are_announced_once_they_can_be_read() {
    let dir = data_dir();
    let (announce, announced) = std::sync::mpsc::channel();
    let path = dir.path().to_owned();
    let options = StoreOptions {
        on_commit: Some(Box::new(move |seq| {
            let newest: i64 = raw(&path)
                .query_row("SELECT max(seq) FROM events", [], |row| row.get(0))
                .expect("reads");
            announce.send((seq, newest)).expect("the test listens");
            assert!(seq != 3, "a fault in there changes nothing");
        })),
        ..StoreOptions::default()
    };
    let store = Store::open_with(dir.path(), options).expect("opens");
    store.write(profile_event).expect("works");
    store
        .write(|tx| {
            profile_event(tx)?;
            Err::<(), _>(StoreError::Closed)
        })
        .expect_err("undone");
    store
        .write(|tx| tx.query("SELECT 1", [], |_| Ok(())))
        .expect("reads only");
    let both = store.write(|tx| {
        profile_event(tx)?;
        profile_event(tx)
    });
    assert_eq!(both.expect("works").last_seq, 3);
    let id = store.write(|tx| {
        let text = tx.text(ContentKind::PROFILE, "Robin");
        tx.append(NewEvent::new(Actor::User, "test.text", "test", &Id::new()).data("text", &text))?;
        Ok::<_, StoreError>(text)
    });
    let outcome = store.purge(Actor::User, &[id.expect("works").value]);
    assert_eq!(outcome.expect("works"), PurgeOutcome::Finished);
    drop(store);
    let announced: Vec<_> = announced.iter().collect();
    assert_eq!(announced, [(1, 1), (3, 3), (4, 4), (5, 5)]);
}

#[test]
fn rebuild() {
    let dir = data_dir();
    let store = Store::open(dir.path()).expect("opens");
    seed(&store);
    let before = projections(dir.path());
    let empty: Vec<&String> = before
        .iter()
        .filter(|(_, rows)| rows.is_empty())
        .map(|(table, _)| table)
        .collect();
    assert!(empty.is_empty(), "the history leaves out {empty:?}");
    assert!(before.len() >= 30, "{} tables", before.len());

    // Damage that a rebuild has to repair, done behind the store's back.
    raw(dir.path())
        .execute_batch(
            "UPDATE project SET name = 'wrong', state = 'closed';
             DELETE FROM usage_event;
             DELETE FROM attention;",
        )
        .expect("damages");
    assert!(projections(dir.path()) != before);

    store.rebuild_projections().expect("rebuilds");
    assert!(projections(dir.path()) == before);
    store.rebuild_projections().expect("rebuilds again");
    assert!(projections(dir.path()) == before);
}

#[test]
fn rebuild_after_purge() {
    let dir = data_dir();
    let store = Store::open(dir.path()).expect("opens");
    let world = seed(&store);
    for names in [
        vec!["message", "session title"],
        vec!["folder project name", "folder name", "folder path"],
        vec!["assistant arguments", "sage handle", "workspace branch"],
        // Everything that is left, so every column that can be cleared is.
        world.texts().map(|(name, ..)| name).collect(),
    ] {
        let outcome = store
            .purge(Actor::User, &world.contents(&names))
            .expect("purges");
        assert_eq!(outcome, goober_store::PurgeOutcome::Finished);
        let before = projections(dir.path());
        store.rebuild_projections().expect("rebuilds");
        let after = projections(dir.path());
        for (table, rows) in &before {
            assert_eq!(rows, &after[table], "{table} after purging {names:?}");
        }
    }
    let left: i64 = raw(dir.path())
        .query_row("SELECT count(*) FROM content", [], |row| row.get(0))
        .expect("counts");
    assert_eq!(left, 0);
}

#[test]
fn events_no_content() {
    let dir = data_dir();
    let store = Store::open(dir.path()).expect("opens");
    let world = seed(&store);
    // The sends and the purge events come last.
    let _ = store
        .purge(Actor::User, &world.contents(&["project first name"]))
        .expect("purges");
    store.close().expect("closes");

    let db = raw(dir.path());
    let rows: Vec<String> = db
        .prepare(
            "SELECT concat_ws('|', id, actor, kind, entity_type, entity_id, payload) FROM events",
        )
        .expect("prepares")
        .query_map([], |row| row.get(0))
        .expect("runs")
        .collect::<Result<_, _>>()
        .expect("reads");
    assert!(rows.len() > 40);

    // Which pages of the file belong to the log and which to the text.
    let pages = |tables: &str| -> BTreeSet<usize> {
        db.prepare(&format!(
            "SELECT pageno FROM dbstat WHERE name IN
             (SELECT name FROM sqlite_schema WHERE tbl_name IN ({tables}))"
        ))
        .expect("prepares")
        .query_map([], |row| row.get::<_, i64>(0))
        .expect("runs")
        .map(|page| page.expect("reads") as usize)
        .collect()
    };
    let (log, text) = (pages("'events'"), pages("'content'"));
    assert!(!log.is_empty() && !text.is_empty() && log.is_disjoint(&text));
    let file = read_raw(&database(dir.path()));
    let bytes = |pages: &BTreeSet<usize>| -> Vec<u8> {
        pages
            .iter()
            .flat_map(|page| file[(page - 1) * 4096..page * 4096].to_vec())
            .collect()
    };
    let (log, text) = (bytes(&log), bytes(&text));

    for (name, _, canary) in world.texts() {
        if name != "project first name" {
            assert!(
                canary.pieces_in(&text) > 0,
                "{name} is not where it belongs"
            );
        }
        assert_eq!(canary.pieces_in(&log), 0, "{name} is in the log's pages");
        for row in &rows {
            assert_eq!(canary.pieces_in(row.as_bytes()), 0, "{name} is in {row}");
        }
    }
    let has_blob = |bytes: &[u8]| bytes.windows(BLOB.len()).any(|w| w == BLOB.as_bytes());
    assert!(has_blob(&text), "the scan can find the blob id");
    assert!(!has_blob(&log));

    // And no hash of text: the digest an approval is bound to is kept, but not
    // in the log.
    let digest: String = db
        .query_row(
            "SELECT args_digest FROM assistant_approval WHERE args_digest IS NOT NULL",
            [],
            |row| row.get(0),
        )
        .expect("a digest");
    assert_eq!(digest.len(), 64);
    assert!(!rows.iter().any(|row| row.contains(&digest)));
}

#[test]
fn an_event_cannot_break_the_rules() {
    let dir = data_dir();
    let store = Store::open(dir.path()).expect("opens");
    let change = |row: RowChange| {
        store
            .write(move |tx| {
                let event = NewEvent::new(Actor::User, "test.changed", "project", &Id::new());
                tx.append(event.row(row))
            })
            .map(|_| ())
    };
    let id = || [("id", (&Id::new()).into())];
    let cases = [
        (
            "a table that is not a projection",
            RowChange::delete("events", id()),
        ),
        ("no such table", RowChange::delete("nothing", id())),
        (
            "no such column",
            RowChange::delete("project", [("x", 1i64.into())]),
        ),
        ("no key", RowChange::delete("project", [])),
        (
            "no such row",
            RowChange::update("project", id(), [("state", "closed".into())]),
        ),
        (
            "a copy of text",
            RowChange::update("project", id(), [("name", "x".into())]),
        ),
        (
            "text that does not exist",
            RowChange::upsert(
                "profile",
                id(),
                [
                    ("name_content_id", (&Id::new()).into()),
                    ("updated_seq", Value::SEQ),
                ],
            ),
        ),
    ];
    for (what, row) in cases {
        let refused = change(row);
        assert!(matches!(refused, Err(StoreError::Invalid(_))), "{what}");
    }

    let orphan = store.write(|tx| {
        tx.text(ContentKind::MESSAGE, "nobody refers to this");
        tx.append(NewEvent::new(Actor::User, "test.changed", "x", "x"))
    });
    assert!(matches!(orphan, Err(StoreError::Invalid(_))));
    let forged =
        store.write(|tx| tx.append(NewEvent::new(Actor::User, "content.purged", "content", "x")));
    assert!(matches!(forged, Err(StoreError::Invalid(_))));
    assert_eq!(counts(dir.path()), (0, 0, 0));
}

#[test]
fn events_are_read_back_in_order() {
    let dir = data_dir();
    let store = Store::open(dir.path()).expect("opens");
    for number in 0..5i64 {
        store
            .write(move |tx| {
                let event = NewEvent::new(Actor::Agent, "test.counted", "counter", "counter");
                tx.append(event.data("number", number))
            })
            .expect("appends");
    }
    let events = store.read(|r| r.events_since(2, 2)).expect("reads");
    let seen: Vec<_> = events
        .iter()
        .map(|event| {
            (
                event.seq,
                event.data["number"].as_i64(),
                event.actor.as_str(),
            )
        })
        .collect();
    assert_eq!(seen, [(3, Some(2), "agent"), (4, Some(3), "agent")]);
}

#[test]
fn recover_orphans_marks_what_was_running() {
    let dir = data_dir();
    let store = Store::open(dir.path()).expect("opens");
    seed(&store);
    let first = store.recover_orphans().expect("recovers");
    assert_eq!((first.terminals, first.coding_runs), (1, 1));
    let again = store.recover_orphans().expect("recovers");
    assert_eq!((again.terminals, again.coding_runs), (0, 0));

    let states = || -> Vec<String> {
        store
            .read(|r| {
                r.query(
                    "SELECT state FROM terminal UNION ALL SELECT state FROM coding_run
                     ORDER BY 1 DESC",
                    [],
                    |row| row.get(0),
                )
            })
            .expect("reads")
    };
    // What had ended before stays that.
    assert_eq!(states(), ["lost", "lost", "ended", "ended"]);
    store.rebuild_projections().expect("rebuilds");
    assert_eq!(states(), ["lost", "lost", "ended", "ended"]);
}

/// A message typed during a burst belongs after the replies it waited for, and
/// one that still waits belongs nowhere yet.
#[test]
fn messages_are_read_in_the_order_they_were_placed() {
    let dir = data_dir();
    let store = Store::open(dir.path()).expect("opens");
    let world = seed_first(&store);
    let read = |sql: &'static str| -> Vec<String> {
        let session = world.id("session").to_string();
        store
            .read(|r| r.query(sql, [&session], |row| row.get(0)))
            .expect("reads")
    };
    let ids = |names: &[&str]| -> Vec<String> {
        names
            .iter()
            .map(|name| world.id(name).to_string())
            .collect()
    };
    let conversation = "SELECT id FROM message WHERE session_id = ?1 AND thread_id IS NULL
         AND placed_seq IS NOT NULL ORDER BY placed_seq, created_seq";
    let waiting = "SELECT id FROM message WHERE session_id = ?1 AND thread_id IS NULL
         AND placed_seq IS NULL ORDER BY created_seq";
    for _ in 0..2 {
        assert_eq!(
            read(conversation),
            ids(&["message", "reply", "follow-up", "recap", "handoff note"])
        );
        assert_eq!(read(waiting), ids(&["waiting message"]));
        // The same after a rebuild.
        store.rebuild_projections().expect("rebuilds");
    }
    let written = "SELECT id FROM message WHERE session_id = ?1 AND thread_id IS NULL
         ORDER BY created_seq LIMIT 3";
    assert_eq!(
        read(written),
        ids(&["message", "follow-up", "reply"]),
        "which is not the order they were written in"
    );
    let plan: String = raw(dir.path())
        .query_row(
            &format!("EXPLAIN QUERY PLAN {conversation}"),
            [world.id("session").as_str()],
            |row| row.get(3),
        )
        .expect("explains");
    // With its last column, so that the order comes from the index too.
    assert!(
        plan.contains("message_order") && plan.contains("placed_seq"),
        "{plan}"
    );
}

/// Adding a repository again after it was removed makes a new one. What came
/// from the old one still refers to the old one.
#[test]
fn a_removed_repository_can_be_added_again() {
    const DIR: &str = "/tmp/example/.git";
    let dir = data_dir();
    let store = Store::open(dir.path()).expect("opens");
    let world = seed(&store);
    let add = || {
        store.write(|tx| {
            let git_dir = tx.text(ContentKind::PATH, DIR);
            let path = tx.text(ContentKind::PATH, "/tmp/example");
            let name = tx.text(ContentKind::NAME, "example");
            let id = Id::new();
            let row = RowChange::insert(
                "repository",
                [("id", (&id).into())],
                [
                    ("git_common_dir_content_id", (&git_dir).into()),
                    ("main_path_content_id", (&path).into()),
                    ("name_content_id", (&name).into()),
                    ("created_seq", Value::SEQ),
                    ("updated_seq", Value::SEQ),
                ],
            );
            let event = NewEvent::new(Actor::User, "repository.added", "repository", &id);
            tx.append(event.row(row))?;
            Ok::<_, StoreError>((id, vec![git_dir, path, name]))
        })
    };
    let (first, texts) = add().expect("adds").value;
    let again = add().map(|_| ());
    assert!(matches!(&again, Err(StoreError::Constraint(why))
        if why == "UNIQUE constraint failed: repository.git_common_dir"));

    // A workspace came from it and was forgotten, so the row has to stay.
    let (workspace, from) = (world.id("workspace").clone(), first.clone());
    store
        .write(move |tx| {
            let row = RowChange::update(
                "workspace",
                [("id", (&workspace).into())],
                [
                    ("repository_id", (&from).into()),
                    ("state", "forgotten".into()),
                    ("updated_seq", Value::SEQ),
                ],
            );
            tx.append(
                NewEvent::new(Actor::User, "workspace.forgotten", "workspace", &workspace).row(row),
            )
        })
        .expect("forgets");
    let removed = first.clone();
    let done = store
        .write(move |tx| {
            let row = RowChange::update(
                "repository",
                [("id", (&removed).into())],
                [("removed_seq", Value::SEQ), ("updated_seq", Value::SEQ)],
            );
            tx.append(
                NewEvent::new(Actor::User, "repository.removed", "repository", &removed).row(row),
            )?;
            tx.purge(Actor::User, &texts)
        })
        .expect("removes");
    assert_eq!(done.purge, Some(goober_store::PurgeOutcome::Finished));

    let (second, _) = add().expect("adds it again").value;
    assert_ne!(first, second);
    let rows = || -> Vec<(String, bool, Option<String>)> {
        store
            .read(|r| {
                r.query(
                    "SELECT id, removed_seq IS NOT NULL, git_common_dir FROM repository
                     WHERE id IN (?1, ?2) ORDER BY created_seq",
                    [first.as_str(), second.as_str()],
                    |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
                )
            })
            .expect("reads")
    };
    let expected = [
        (first.to_string(), true, None),
        (second.to_string(), false, Some(DIR.to_owned())),
    ];
    assert_eq!(rows(), expected);
    let before = projections(dir.path());
    store.rebuild_projections().expect("rebuilds");
    assert!(projections(dir.path()) == before);
}

/// Whatever an outside program calls a tool that does not exist, its words do
/// not get into the log, the files or the error.
#[test]
fn an_unknown_tool_name_is_not_kept() {
    // Letters and underscores, so the schema alone would take it.
    const ASKED: &str = "read_the_diary_of_robin";
    let dir = data_dir();
    let store = Store::open(dir.path()).expect("opens");
    let world = seed(&store);
    let before = counts(dir.path());
    let session = world.id("assistant session").clone();
    for (column, other) in [("tool", "group_id"), ("group_id", "tool")] {
        let session = session.clone();
        let refused = store.write(move |tx| {
            let args = tx.text(ContentKind::ASSISTANT_ARGS, "{}");
            let id = Id::new();
            let row = RowChange::insert(
                "assistant_action",
                [("id", (&id).into())],
                [
                    ("session_id", (&session).into()),
                    ("principal", "assistant".into()),
                    (column, Value::token(ASKED)?),
                    (other, "find".into()),
                    ("tier", "read".into()),
                    ("args_content_id", (&args).into()),
                    ("state", "failed".into()),
                    ("created_seq", Value::SEQ),
                ],
            );
            let event = NewEvent::new(Actor::Mcp, "assistant.refused", "assistant_action", &id);
            tx.append(event.row(row))
        });
        let err = refused.map(|_| ()).expect_err("is refused");
        assert!(matches!(err, StoreError::Invalid(_)));
        assert!(!format!("{err} {err:?}").contains(ASKED), "{err:?}");
    }
    // Nor as a detail of the event.
    let refused = store.write(|tx| {
        let event = NewEvent::new(Actor::Mcp, "assistant.refused", "assistant_action", "x");
        tx.append(event.data("tool", Value::token(ASKED)?))
    });
    assert!(matches!(refused, Err(StoreError::Invalid(_))));

    assert_eq!(counts(dir.path()), before);
    for file in ["goober.db", "goober.db-wal"] {
        let bytes = read_raw(&dir.path().join(file));
        let found = bytes
            .windows(ASKED.len())
            .any(|window| window == ASKED.as_bytes());
        assert!(!found, "{file}");
    }
}

#[test]
fn text_is_read_back_until_it_is_purged() {
    let dir = data_dir();
    let store = Store::open(dir.path()).expect("opens");
    let world = seed(&store);
    let read = |name: &str| {
        store
            .read(|r| r.content(world.content(name)))
            .expect("reads")
    };
    assert_eq!(read("message"), Some(world.canary("message").text.clone()));
    let _ = store
        .purge(Actor::User, &world.contents(&["message"]))
        .expect("purges");
    assert_eq!(read("message"), None);
    let purged: Vec<(i64, bool)> = store
        .read(|r| {
            r.query(
                "SELECT purged, body_content_id IS NOT NULL FROM message WHERE id = ?1",
                [world.id("message").as_str()],
                |row| Ok((row.get(0)?, row.get(1)?)),
            )
        })
        .expect("reads");
    assert_eq!(purged, [(1, true)], "a reader can tell it was purged");
    // Not used here, but every canary has to be findable in pieces.
    assert!(Canary::new().piece_count() > 30);
}
