//! Purged text is gone from every file, or the store says that it is not.
//!
//! Each test first shows that the scan finds the text, so that it can fail.

mod common;

use std::io::{BufRead, BufReader};
use std::path::Path;
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

use common::{Canary, World, data_dir, database, projections, raw, read_raw, seed, seed_first};
use goober_store::{
    Actor, Change, ContentId, ContentKind, Id, NewEvent, PurgeBlock, PurgeOutcome, RowChange,
    SearchDoc, Sink, Store, StoreError, StoreOptions, Value, WriteTx,
};

const FINISHED: PurgeOutcome = PurgeOutcome::Finished;

/// What a migration would have left beside the database.
fn back_up(dir: &Path) {
    let copy = dir.join("goober.db.bak");
    raw(dir)
        .execute("VACUUM INTO ?1", [copy.to_str().expect("UTF-8")])
        .expect("copies");
}

fn names(found: &[(String, usize)]) -> Vec<&str> {
    found.iter().map(|(name, _)| name.as_str()).collect()
}

fn column(dir: &Path, sql: &str, id: &Id) -> Option<String> {
    raw(dir)
        .query_row(sql, [id.as_str()], |row| row.get(0))
        .expect("reads")
}

/// Add one message per text to the seeded session.
fn messages(store: &Store, world: &World, texts: Vec<String>) -> Vec<ContentId> {
    let session = world.id("session").clone();
    store
        .write(move |tx| {
            texts
                .into_iter()
                .map(|text| {
                    let body = tx.text(ContentKind::MESSAGE, text);
                    let id = Id::new();
                    let row = RowChange::insert(
                        "message",
                        [("id", (&id).into())],
                        [
                            ("session_id", (&session).into()),
                            ("kind", "chat".into()),
                            ("author", "user".into()),
                            ("body_content_id", (&body).into()),
                            ("state", "complete".into()),
                            ("created_seq", Value::SEQ),
                            ("placed_seq", Value::SEQ),
                        ],
                    );
                    let event = NewEvent::new(Actor::User, "message.created", "message", &id);
                    tx.append(event.row(row))?;
                    Ok::<_, StoreError>(body)
                })
                .collect()
        })
        .expect("writes")
        .value
}

#[test]
fn purge() {
    let dir = data_dir();
    let store = Store::open(dir.path()).expect("opens");
    let world = seed(&store);
    // Far more than a page, so it is spread over a chain of them.
    let long = Canary::with_words(3_000);
    let long_id = messages(&store, &world, vec![long.text.clone()]).remove(0);
    back_up(dir.path());

    let mut purged = vec!["message", "thread message", "session title"];
    let mut ids = world.contents(&purged);
    ids.push(long_id);
    for canary in purged.iter().map(|name| world.canary(name)).chain([&long]) {
        let found = canary.files(dir.path());
        assert!(names(&found).contains(&"goober.db-wal"), "{found:?}");
        assert!(names(&found).contains(&"goober.db.bak"), "{found:?}");
    }
    assert_eq!(store.purge(Actor::User, &ids).expect("purges"), FINISHED);
    for canary in purged.iter().map(|name| world.canary(name)).chain([&long]) {
        assert_eq!(canary.files(dir.path()), []);
    }
    assert!(!dir.path().join("goober.db.bak").exists());

    // A closed project's names: the copies go in the same transaction.
    let project = world.id("folder project");
    let folder = world.id("folder");
    let name_of = "SELECT name FROM project WHERE id = ?1";
    let path_of = "SELECT path FROM workspace WHERE id = ?1";
    let claim_of = "SELECT max(path) FROM path_claim WHERE owner_id = ?1";
    for (sql, id) in [(name_of, project), (path_of, folder), (claim_of, folder)] {
        assert!(column(dir.path(), sql, id).is_some(), "{sql}");
    }
    let closed = ["folder project name", "folder name", "folder path"];
    raw(dir.path())
        .execute_batch(
            "CREATE TRIGGER fault BEFORE INSERT ON purge_pending
             BEGIN SELECT RAISE(ABORT, 'injected'); END",
        )
        .expect("creates");
    let failed = store.purge(Actor::User, &world.contents(&closed));
    assert!(matches!(failed, Err(StoreError::Constraint(_))));
    for (sql, id) in [(name_of, project), (path_of, folder), (claim_of, folder)] {
        assert!(column(dir.path(), sql, id).is_some(), "{sql}");
    }
    raw(dir.path())
        .execute_batch("DROP TRIGGER fault")
        .expect("drops");
    let outcome = store.purge(Actor::User, &world.contents(&closed));
    assert_eq!(outcome.expect("purges"), FINISHED);
    for (sql, id) in [(name_of, project), (path_of, folder), (claim_of, folder)] {
        assert_eq!(column(dir.path(), sql, id), None, "{sql}");
    }

    // A worktree project also has a branch. Its name was changed once, and
    // the first name goes too.
    let worktree = [
        "project first name",
        "project name",
        "workspace name",
        "workspace path",
        "workspace branch",
        "workspace base ref",
    ];
    let outcome = store.purge(Actor::User, &world.contents(&worktree));
    assert_eq!(outcome.expect("purges"), FINISHED);
    let branch_of = "SELECT branch FROM workspace WHERE id = ?1";
    assert_eq!(column(dir.path(), branch_of, world.id("workspace")), None);
    purged.extend(closed);
    purged.extend(worktree);
    for name in &purged {
        assert_eq!(world.canary(name).files(dir.path()), [], "{name}");
    }

    // Everything else is still there, and still rebuilds.
    assert!(!world.canary("reply").files(dir.path()).is_empty());
    let before = projections(dir.path());
    store.rebuild_projections().expect("rebuilds");
    assert!(projections(dir.path()) == before);

    // Nothing came back with the closing checkpoint.
    store.close().expect("closes");
    for name in &purged {
        assert_eq!(world.canary(name).files(dir.path()), [], "{name}");
    }
}

/// Every kind of text in turn, so that no column is forgotten.
#[test]
fn purge_reaches_every_kind_of_text() {
    let dir = data_dir();
    let store = Store::open(dir.path()).expect("opens");
    let world = seed(&store);
    let digests = || -> Vec<String> {
        raw(dir.path())
            .prepare(
                "SELECT args_digest FROM assistant_approval UNION ALL
                 SELECT card_digest FROM assistant_approval UNION ALL
                 SELECT args_digest FROM assistant_action",
            )
            .expect("prepares")
            .query_map([], |row| row.get::<_, Option<String>>(0))
            .expect("runs")
            .filter_map(|digest| digest.expect("reads"))
            .collect()
    };
    let before = digests();
    assert_eq!(before.len(), 4);
    for (name, id, canary) in world.texts() {
        assert!(!canary.files(dir.path()).is_empty(), "{name}");
        let outcome = store.purge(Actor::User, std::slice::from_ref(id));
        assert_eq!(outcome.expect("purges"), FINISHED, "{name}");
        assert_eq!(canary.files(dir.path()), [], "{name}");
    }
    // A hash of short text can be guessed, so it has to go as well.
    assert!(digests().is_empty());
    let file = read_raw(&database(dir.path()));
    for digest in before {
        let found = file.windows(64).any(|window| window == digest.as_bytes());
        assert!(!found, "a digest is still in the file");
    }
}

/// Pages split, merge and move text around while rows come and go. Each of
/// those leaves old bytes behind unless SQLite clears them.
#[test]
fn purge_leaves_nothing_after_pages_were_rearranged() {
    let dir = data_dir();
    let store = Store::open(dir.path()).expect("opens");
    // There are letters for so many canaries and no more.
    let world = seed_first(&store);
    let mut live: Vec<(ContentId, Canary)> = Vec::new();
    let mut gone: Vec<Canary> = Vec::new();
    for round in 0..7usize {
        // From a few words to several pages, in an order that mixes them.
        let canaries: Vec<Canary> = (0..20)
            .map(|n| Canary::with_words([1, 40, 3, 150, 7, 400, 2, 90][(n * 5 + round) % 8]))
            .collect();
        let texts = canaries.iter().map(|canary| canary.text.clone()).collect();
        let ids = messages(&store, &world, texts);
        live.extend(ids.into_iter().zip(canaries));

        let mut ids = Vec::new();
        for index in (0..live.len()).rev().filter(|n| (n + round) % 3 == 0) {
            let (id, canary) = live.swap_remove(index);
            ids.push(id);
            gone.push(canary);
        }
        let last = Canary::any_of(gone.iter().rev().take(ids.len()));
        assert!(!last.files(dir.path()).is_empty());
        assert_eq!(store.purge(Actor::User, &ids).expect("purges"), FINISHED);
        assert_eq!(Canary::any_of(&gone).files(dir.path()), [], "round {round}");
    }
    assert!(gone.len() > 50 && live.len() > 20);
    for (id, canary) in &live {
        let text = store.read(|r| r.content(id)).expect("reads");
        assert_eq!(text.as_ref(), Some(&canary.text), "the rest is unharmed");
    }
}

#[test]
fn purge_busy() {
    let dir = data_dir();
    let options = StoreOptions {
        purge_patience: Duration::from_millis(150),
        // Not during this test: it retries by hand.
        purge_retry: Duration::from_secs(3600),
        ..StoreOptions::default()
    };
    let store = Store::open_with(dir.path(), options).expect("opens");
    let world = seed(&store);
    let canary = world.canary("message");

    // Another program in the middle of a read.
    let other = raw(dir.path());
    other.execute_batch("BEGIN").expect("begins");
    let count = || -> i64 {
        other
            .query_row("SELECT count(*) FROM content", [], |row| row.get(0))
            .expect("reads")
    };
    let before = count();

    let blocked = PurgeOutcome::NotFinished(PurgeBlock::InUse);
    let started = Instant::now();
    let outcome = store.purge(Actor::User, &world.contents(&["message"]));
    assert_eq!(outcome.expect("the row is deleted"), blocked);
    assert!(
        started.elapsed() >= Duration::from_millis(150),
        "it retried"
    );
    assert_eq!(store.finish_purges().expect("runs"), blocked);
    assert!(!canary.files(dir.path()).is_empty(), "and it is the truth");
    let text = store.read(|r| r.content(world.content("message")));
    assert_eq!(text.expect("reads"), None, "but nothing shows it");
    // Writing goes on, and a second purge does not hide the first.
    let outcome = store.purge(Actor::User, &world.contents(&["recap"]));
    assert_eq!(outcome.expect("purges"), blocked);
    let outcome = store.purge(Actor::User, &world.contents(&["message"]));
    assert_eq!(outcome.expect("nothing left to delete"), blocked);
    assert_eq!(count(), before, "the other program kept its view");

    other.execute_batch("COMMIT").expect("ends");
    assert_eq!(store.finish_purges().expect("runs"), FINISHED);
    assert_eq!(canary.files(dir.path()), []);
    assert_eq!(world.canary("recap").files(dir.path()), []);
}

#[test]
fn purge_busy_is_retried_without_being_asked() {
    let dir = data_dir();
    let options = StoreOptions {
        purge_patience: Duration::ZERO,
        purge_retry: Duration::from_millis(20),
        ..StoreOptions::default()
    };
    let store = Store::open_with(dir.path(), options).expect("opens");
    let world = seed(&store);
    let canary = world.canary("message");
    let other = raw(dir.path());
    other
        .execute_batch("BEGIN; SELECT count(*) FROM content;")
        .expect("reads");
    let outcome = store.purge(Actor::User, &world.contents(&["message"]));
    assert_ne!(outcome.expect("purges"), FINISHED);
    // Trying again does not cut off reads in Goober itself.
    let count = |r: &goober_store::Reader<'_>| {
        r.query("SELECT count(*) FROM content", [], |row| {
            row.get::<_, i64>(0)
        })
    };
    let read = store.read(|r| {
        let before = count(r)?;
        std::thread::sleep(Duration::from_millis(200));
        Ok::<_, StoreError>((before, count(r)?))
    });
    let (before, after) = read.expect("the read was left alone");
    assert_eq!(before, after);
    assert!(!canary.files(dir.path()).is_empty());

    drop(other);
    // Writes arrive faster than the time between two tries.
    let deadline = Instant::now() + Duration::from_secs(20);
    while !canary.files(dir.path()).is_empty() {
        assert!(Instant::now() < deadline, "it was never retried");
        for _ in 0..20 {
            store
                .write(|tx| tx.append(NewEvent::new(Actor::System, "test.counted", "x", "x")))
                .expect("writes");
        }
    }
}

fn shadow_tables(dir: &Path) -> Vec<(&'static str, Vec<u8>)> {
    let db = raw(dir);
    [
        (
            "search_fts_data",
            "SELECT CAST(block AS BLOB) FROM search_fts_data",
        ),
        (
            "search_fts_idx",
            "SELECT CAST(term AS BLOB) FROM search_fts_idx",
        ),
        (
            "search_fts_docsize",
            "SELECT CAST(sz AS BLOB) FROM search_fts_docsize",
        ),
        (
            "search_fts_config",
            "SELECT CAST(v AS BLOB) FROM search_fts_config",
        ),
        (
            "search_doc",
            "SELECT CAST(concat_ws('|', kind, ref_id, scope_id, title_content_id,
               body_content_id) AS BLOB) FROM search_doc",
        ),
        (
            "search_text",
            "SELECT CAST(title || '|' || body AS BLOB) FROM search_text",
        ),
    ]
    .into_iter()
    .map(|(table, sql)| {
        let rows: Vec<Vec<u8>> = db
            .prepare(sql)
            .expect("prepares")
            .query_map([], |row| row.get(0))
            .expect("runs")
            .collect::<Result<_, _>>()
            .expect("reads");
        (table, rows.concat())
    })
    .collect()
}

fn found_by(dir: &Path, word: &str) -> Vec<String> {
    raw(dir)
        .prepare(
            "SELECT d.kind FROM search_fts AS f JOIN search_doc AS d ON d.id = f.rowid
             WHERE f.search_fts MATCH ?1 ORDER BY d.kind",
        )
        .expect("prepares")
        .query_map([format!("\"{word}\"")], |row| row.get(0))
        .expect("runs")
        .collect::<Result<_, _>>()
        .expect("reads")
}

fn first_word(canary: &Canary) -> &str {
    canary.text.split(' ').next().expect("a word")
}

#[test]
fn search_purge() {
    let dir = data_dir();
    let store = Store::open(dir.path()).expect("opens");
    let world = seed(&store);
    let db = raw(dir.path());
    // Several small parts, as single writes over time would leave.
    for (kind, text, in_body) in [
        ("message", "message", true),
        ("thread", "thread title", false),
        ("session", "session title", false),
        ("message", "reply", true),
        ("project", "project name", false),
        ("agent", "sage name", false),
    ] {
        let (title, body) = if in_body {
            (None, Some(world.content(text).as_str()))
        } else {
            (Some(world.content(text).as_str()), None)
        };
        db.execute(
            "INSERT INTO search_doc (kind, ref_id, title_content_id, body_content_id, updated_seq)
             VALUES (?1, ?2, ?3, ?4, 1)",
            (kind, text, title, body),
        )
        .expect("inserts");
        let words = world.canary(text).text.as_str();
        let id = db.last_insert_rowid();
        let (title, body) = if in_body { ("", words) } else { (words, "") };
        for sql in [
            "INSERT INTO search_text (id, title, body) VALUES (?1, ?2, ?3)",
            "INSERT INTO search_fts (rowid, title, body) VALUES (?1, ?2, ?3)",
        ] {
            db.execute(sql, (id, title, body)).expect("inserts");
        }
    }
    drop(db);
    back_up(dir.path());

    let purged = ["message", "session title", "project name"];
    for name in purged {
        let canary = world.canary(name);
        let tables = shadow_tables(dir.path());
        assert!(canary.pieces_in(&tables[0].1) > 10, "{name} is indexed");
        assert_eq!(found_by(dir.path(), first_word(canary)).len(), 1);
        assert!(names(&canary.files(dir.path())).contains(&"goober.db.bak"));
    }
    let outcome = store.purge(Actor::User, &world.contents(&purged));
    assert_eq!(outcome.expect("purges"), FINISHED);
    for name in purged {
        let canary = world.canary(name);
        for (table, bytes) in shadow_tables(dir.path()) {
            assert_eq!(canary.letters_in(&bytes), 0, "{name} in {table}");
            assert_eq!(canary.pieces_in(&bytes), 0, "{name} in {table}");
        }
        assert!(found_by(dir.path(), first_word(canary)).is_empty());
        assert_eq!(canary.files(dir.path()), [], "{name}");
        let file = read_raw(&database(dir.path()));
        assert_eq!(canary.letters_in(&file), 0, "{name}");
    }
    let left: Vec<String> = ["thread title", "reply", "sage name"]
        .iter()
        .flat_map(|name| found_by(dir.path(), first_word(world.canary(name))))
        .collect();
    assert_eq!(
        left,
        ["thread", "message", "agent"],
        "the rest is still found"
    );
    raw(dir.path())
        .execute_batch("INSERT INTO search_fts (search_fts) VALUES ('integrity-check')")
        .expect("the index is sound");
}

/// Keeps a document per message, as the search service will.
struct Indexer {
    removed: std::sync::mpsc::Sender<String>,
}

impl Sink for Indexer {
    fn changed(&mut self, tx: &mut WriteTx<'_>, changes: &[Change]) -> Result<(), StoreError> {
        for change in changes {
            if change.table == "search_doc" {
                let _ = self.removed.send(change.key["ref_id"].to_string());
            }
            if change.table != "message" {
                continue;
            }
            let id = change.key["id"].as_str().expect("an id").to_owned();
            let bodies = tx.query(
                "SELECT body_content_id FROM message WHERE id = ?1",
                [&id],
                |row| row.get::<_, Option<String>>(0),
            )?;
            let Some(Some(body_id)) = bodies.into_iter().next() else {
                continue;
            };
            let body_id = ContentId::parse(&body_id)?;
            let body = tx.content(&body_id)?.unwrap_or_default();
            tx.index(&SearchDoc {
                kind: "message",
                ref_id: &id,
                scope_id: None,
                title_content_id: None,
                title: "",
                body_content_id: Some(&body_id),
                body: &body,
            })?;
        }
        Ok(())
    }
}

/// The index as it is kept in use: filled by commands, with documents that
/// were replaced and removed before the purge, whose words are still in it.
#[test]
fn search_purge_after_the_index_changed() {
    let dir = data_dir();
    let (removed, reports) = std::sync::mpsc::channel();
    let options = StoreOptions {
        sinks: vec![Box::new(Indexer { removed })],
        ..StoreOptions::default()
    };
    let store = Store::open_with(dir.path(), options).expect("opens");
    let world = seed(&store);
    let canaries: Vec<Canary> = (0..40).map(|n| Canary::with_words(1 + n * 3)).collect();
    let mut ids = Vec::new();
    for canary in &canaries {
        ids.extend(messages(&store, &world, vec![canary.text.clone()]));
    }
    let message = world.canary("message");
    assert_eq!(found_by(dir.path(), first_word(message)), ["message"]);

    // A file's path has no content row; its scope takes it away.
    let path = Canary::new();
    let text = path.text.clone();
    let indexed = store.write(move |tx| {
        tx.index(&SearchDoc {
            kind: SearchDoc::FILE,
            ref_id: "a workspace/a file",
            scope_id: Some("a workspace"),
            title_content_id: None,
            title: &text,
            body_content_id: None,
            body: "",
        })
    });
    indexed.expect("indexes");
    let nameless = store.write(|tx| {
        tx.index(&SearchDoc {
            kind: "message",
            ref_id: "x",
            scope_id: None,
            title_content_id: None,
            title: "text that no purge could find",
            body_content_id: None,
            body: "",
        })
    });
    assert!(matches!(nameless, Err(StoreError::Invalid(_))));
    store
        .write(|tx| tx.unindex_scope(SearchDoc::FILE, "a workspace"))
        .expect("removes");
    assert!(found_by(dir.path(), first_word(&path)).is_empty());
    assert!(!path.files(dir.path()).is_empty(), "its words are left");

    ids.truncate(30);
    assert_eq!(store.purge(Actor::User, &ids).expect("purges"), FINISHED);
    let gone = Canary::any_of(canaries[..30].iter().chain([&path]));
    assert_eq!(gone.files(dir.path()), []);
    assert_eq!(
        reports
            .try_iter()
            .filter(|id| id != "\"a workspace/a file\"")
            .count(),
        30
    );
    for canary in &canaries[30..] {
        assert_eq!(found_by(dir.path(), first_word(canary)), ["message"]);
    }
    // Purging the same texts again is fine.
    assert_eq!(store.purge(Actor::User, &ids).expect("purges"), FINISHED);
}

fn index_file(store: &Store, workspace: &str, path: &str) -> Result<(), StoreError> {
    let (scope, path) = (workspace.to_owned(), path.to_owned());
    let done = store.write(move |tx| {
        tx.index(&SearchDoc {
            kind: SearchDoc::FILE,
            ref_id: &format!("{scope}/{path}"),
            scope_id: Some(&scope),
            title_content_id: None,
            title: &path,
            body_content_id: None,
            body: "",
        })
    });
    done.map(|_| ())
}

/// A workspace's file paths are in the search index and nowhere in `content`,
/// so a purge has no text to delete. It still has to clean the files, or say
/// that it could not.
#[test]
fn purge_with_nothing_left_still_cleans_the_files() {
    let dir = data_dir();
    let options = StoreOptions {
        purge_patience: Duration::from_millis(50),
        purge_retry: Duration::from_secs(3600),
        ..StoreOptions::default()
    };
    let store = Store::open_with(dir.path(), options).expect("opens");
    let world = seed(&store);
    let message = world.contents(&["message"]);
    assert_eq!(store.purge(Actor::User, &message).expect("works"), FINISHED);

    // With no ids, and with one whose text is already gone.
    for ids in [vec![], message] {
        let path = Canary::new();
        index_file(&store, "a workspace", &path.text).expect("indexes");
        store
            .write(|tx| tx.unindex_scope(SearchDoc::FILE, "a workspace"))
            .expect("removes");
        assert!(!path.files(dir.path()).is_empty(), "the scan finds it");

        let other = raw(dir.path());
        other
            .execute_batch("BEGIN; SELECT count(*) FROM content;")
            .expect("reads");
        let outcome = store.purge(Actor::User, &ids).expect("works");
        assert_eq!(outcome, PurgeOutcome::NotFinished(PurgeBlock::InUse));
        assert!(!path.files(dir.path()).is_empty(), "and it is the truth");
        drop(other);

        assert_eq!(store.purge(Actor::User, &ids).expect("works"), FINISHED);
        assert_eq!(path.files(dir.path()), []);
    }

    // Before the first event there is nothing to clean, and nothing that could
    // need it can be stored.
    let empty = data_dir();
    let store = Store::open(empty.path()).expect("opens");
    assert_eq!(store.purge(Actor::User, &[]).expect("works"), FINISHED);
    let early = index_file(&store, "a workspace", "src/main.rs");
    assert!(matches!(early, Err(StoreError::Invalid(_))));
}

#[test]
fn a_file_is_indexed_once_per_workspace() {
    let dir = data_dir();
    let store = Store::open(dir.path()).expect("opens");
    let world = seed(&store);
    let (one, two) = (world.id("workspace"), world.id("folder"));
    for workspace in [one, two, one] {
        index_file(&store, workspace.as_str(), "src/main.rs").expect("indexes");
    }
    let scopes = || -> Vec<String> {
        raw(dir.path())
            .prepare("SELECT scope_id FROM search_doc WHERE kind = 'file' ORDER BY id")
            .expect("prepares")
            .query_map([], |row| row.get(0))
            .expect("runs")
            .collect::<Result<_, _>>()
            .expect("reads")
    };
    assert_eq!(
        scopes(),
        [one.as_str(), two.as_str()],
        "each once, and both where they were"
    );
    assert_eq!(found_by(dir.path(), "main"), ["file", "file"]);

    // A caller that gets it wrong is told what is wrong, not what the schema
    // is called, and the error does not repeat the path.
    let wrong = [
        ("src/main.rs", Some("a workspace")),
        ("a workspace", Some("a workspace")),
        ("a workspace/", Some("a workspace")),
        ("a workspace 2/src/main.rs", Some("a workspace")),
        ("a workspace/src/main.rs", None),
    ];
    for (ref_id, scope_id) in wrong {
        let refused = store.write(move |tx| {
            tx.index(&SearchDoc {
                kind: SearchDoc::FILE,
                ref_id,
                scope_id,
                title_content_id: None,
                title: "main",
                body_content_id: None,
                body: "",
            })
        });
        match refused {
            Err(StoreError::Invalid(why)) => {
                assert!(why.contains("a slash and its path"), "{why}");
                assert!(!why.contains("main.rs"), "{why}");
            }
            other => panic!("{ref_id}: {other:?}"),
        }
    }
    // And the schema holds whoever writes to it.
    let db = raw(dir.path());
    for (ref_id, scope_id) in [("src/main.rs", Some("w")), ("w/src/main.rs", None)] {
        let refused = db.execute(
            "INSERT INTO search_doc (kind, ref_id, scope_id, updated_seq)
             VALUES ('file', ?1, ?2, 1)",
            (ref_id, scope_id),
        );
        let why = refused.expect_err("is refused").to_string();
        assert!(why.contains("CHECK"), "{why}");
    }
}

/// SQLite keeps samples of indexed values if someone asks it to ANALYZE.
#[test]
fn purge_reaches_planner_statistics() {
    let dir = data_dir();
    let store = Store::open(dir.path()).expect("opens");
    let world = seed(&store);
    let db = raw(dir.path());
    db.execute_batch("ANALYZE").expect("analyzes");
    let canary = world.canary("workspace path");
    let samples: Vec<Vec<u8>> = db
        .prepare("SELECT sample FROM sqlite_stat4")
        .expect("prepares")
        .query_map([], |row| row.get(0))
        .expect("runs")
        .collect::<Result<_, _>>()
        .expect("reads");
    assert!(canary.pieces_in(&samples.concat()) > 0);
    drop(db);
    let outcome = store.purge(Actor::User, &world.contents(&["workspace path"]));
    assert_eq!(outcome.expect("purges"), FINISHED);
    assert_eq!(canary.files(dir.path()), []);
}

/// Replacing a text and purging the old one is one command.
#[test]
fn purge_is_part_of_a_command() {
    let dir = data_dir();
    let store = Store::open(dir.path()).expect("opens");
    let world = seed(&store);
    let old = world.content("repository setup command").clone();
    let repository = world.id("repository").clone();
    let change = move |fail: bool| {
        let (old, repository) = (old.clone(), repository.clone());
        move |tx: &mut WriteTx<'_>| {
            let new = tx.text(ContentKind::SETUP_COMMAND, "make");
            let event = NewEvent::new(Actor::User, "repository.changed", "repository", &repository);
            tx.append(event.row(RowChange::update(
                "repository",
                [("id", (&repository).into())],
                [
                    ("setup_content_id", (&new).into()),
                    ("updated_seq", Value::SEQ),
                ],
            )))?;
            assert_eq!(tx.purge(Actor::User, [&old, &old])?, 1);
            if fail {
                return Err(StoreError::Closed);
            }
            Ok(())
        }
    };
    let canary = world.canary("repository setup command");
    assert!(store.write(change(true)).is_err());
    let kept = store.read(|r| r.content(world.content("repository setup command")));
    assert_eq!(kept.expect("reads"), Some(canary.text.clone()));
    let done = store.write(change(false)).expect("works");
    assert_eq!(done.purge, Some(FINISHED));
    assert_eq!(canary.files(dir.path()), []);
}

const CHILD_DIR: &str = "GOOBER_TEST_PURGE_DIR";
const CHILD_IDS: &str = "GOOBER_TEST_PURGE_IDS";

/// Not a test of its own: the other half of the next one, in a process that
/// gets killed.
#[test]
fn purge_child() {
    let (Some(dir), Some(ids)) = (std::env::var_os(CHILD_DIR), std::env::var(CHILD_IDS).ok())
    else {
        return;
    };
    let store = Store::open(Path::new(&dir)).expect("opens");
    println!("\nready");
    for id in ids.split(',') {
        let id = ContentId::parse(id).expect("an id");
        let outcome = store.purge(Actor::User, std::slice::from_ref(&id));
        if outcome.expect("purges") == FINISHED {
            println!("\npurged {id}");
        }
    }
}

/// `kill -9` at many moments. Whatever the moment, each text is either whole
/// or gone from every file after the next start, and one that was reported as
/// purged is gone before it.
#[test]
fn purge_survives_kill() {
    let mut whole = 0;
    let mut gone = 0;
    for round in 0..16u64 {
        let dir = data_dir();
        let store = Store::open(dir.path()).expect("opens");
        let world = seed(&store);
        let canaries: Vec<Canary> = (0..6).map(|_| Canary::with_words(250)).collect();
        let texts = canaries.iter().map(|canary| canary.text.clone()).collect();
        let ids = messages(&store, &world, texts);
        store.close().expect("closes");
        back_up(dir.path());

        let list: Vec<&str> = ids.iter().map(ContentId::as_str).collect();
        let mut child = Command::new(std::env::current_exe().expect("this test"))
            .args(["purge_child", "--exact", "--nocapture"])
            .env(CHILD_DIR, dir.path())
            .env(CHILD_IDS, list.join(","))
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
            .expect("starts");
        let mut lines = BufReader::new(child.stdout.take().expect("a pipe")).lines();
        let ready = lines.by_ref().any(|line| line.expect("reads") == "ready");
        assert!(ready);
        std::thread::sleep(Duration::from_millis(round * 3));
        child.kill().expect("kills the process this test started");
        child.wait().expect("ends");
        let reported: Vec<String> = lines
            .map_while(Result::ok)
            .filter_map(|line| line.strip_prefix("purged ").map(str::to_owned))
            .collect();

        for (id, canary) in ids.iter().zip(&canaries) {
            if reported.iter().any(|line| line == id.as_str()) {
                assert_eq!(canary.files(dir.path()), [], "round {round}");
            }
        }
        let store = Store::open(dir.path()).expect("opens after a kill");
        assert_eq!(store.opened().purge, FINISHED);
        for (id, canary) in ids.iter().zip(&canaries) {
            match store.read(|r| r.content(id)).expect("reads") {
                Some(text) => {
                    assert!(text == canary.text, "round {round}");
                    whole += 1;
                }
                None => {
                    assert_eq!(canary.files(dir.path()), [], "round {round}");
                    gone += 1;
                }
            }
        }
        Canary::start_over();
    }
    println!("{whole} texts whole, {gone} gone");
}
