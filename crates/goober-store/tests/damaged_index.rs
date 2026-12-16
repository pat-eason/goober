//! A search index that is damaged stops nobody from writing, and a purge reaches
//! its words all the same.

mod common;

use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Duration;

use common::testing::{Canary, crash_copy, data_dir};
use common::{World, raw, seed};
use goober_store::{
    Actor, Change, ContentId, ContentKind, Id, NewEvent, PurgeOutcome, RowChange, SearchDoc, Sink,
    Store, StoreError, StoreOptions, Value, WriteTx,
};

/// What can be wrong with the index, and SQL that makes it so. Other programs
/// can do that, and so can a drive.
const DAMAGE: [(&str, &str); 7] = [
    (
        "no list of its parts",
        "DELETE FROM search_fts_data WHERE id = 10",
    ),
    (
        "a list of its parts that makes no sense",
        "UPDATE search_fts_data SET block = x'00000001ffffffffffffffff' WHERE id = 10",
    ),
    (
        "totals that make no sense",
        "UPDATE search_fts_data SET block = x'ffffffffffffffffffffffffffff' WHERE id = 1",
    ),
    (
        "pages that make no sense",
        "UPDATE search_fts_data SET block = x'ffffffffffffffffffffffffffff' WHERE id > 1000",
    ),
    (
        "pages cut short",
        "UPDATE search_fts_data SET block = substr(block, 1, 9) WHERE id > 1000",
    ),
    ("no pages", "DELETE FROM search_fts_data WHERE id > 1000"),
    ("no lengths", "DELETE FROM search_fts_docsize"),
];

/// Keeps a document per profile text.
struct Indexer;

impl Sink for Indexer {
    fn changed(&mut self, tx: &mut WriteTx<'_>, changes: &[Change]) -> Result<(), StoreError> {
        for change in changes.iter().filter(|change| change.table == "profile") {
            let id = change.key["id"].as_str().expect("an id");
            let text = tx.query(
                "SELECT about_content_id FROM profile WHERE id = ?1",
                [id],
                |row| row.get::<_, String>(0),
            )?;
            let text = ContentId::parse(&text[0])?;
            if let Some(body) = tx.content(&text)? {
                tx.index(&SearchDoc {
                    kind: "profile",
                    ref_id: id,
                    scope_id: None,
                    title_content_id: None,
                    title: "",
                    body_content_id: Some(&text),
                    body: &body,
                })?;
            }
        }
        Ok(())
    }
}

struct Desk {
    dir: tempfile::TempDir,
    store: Store,
    world: World,
    told: Arc<AtomicUsize>,
}

fn options(told: &Arc<AtomicUsize>) -> StoreOptions {
    let told = Arc::clone(told);
    StoreOptions {
        sinks: vec![Box::new(Indexer)],
        on_index_damaged: Some(Box::new(move || {
            told.fetch_add(1, Ordering::SeqCst);
        })),
        purge_retry: Duration::from_secs(3600),
        ..StoreOptions::default()
    }
}

impl Desk {
    fn new() -> Self {
        let dir = data_dir();
        let told = Arc::new(AtomicUsize::new(0));
        let store = Store::open_with(dir.path(), options(&told)).expect("opens");
        let world = seed(&store);
        Self {
            dir,
            store,
            world,
            told,
        }
    }

    fn write(&self, canary: &Canary) -> ContentId {
        let text = canary.text.clone();
        let written = self.store.write(move |tx| {
            let about = tx.text(ContentKind::PROFILE, text);
            let id = Id::new();
            let row = RowChange::insert(
                "profile",
                [("id", (&id).into())],
                [
                    ("about_content_id", (&about).into()),
                    ("updated_seq", Value::SEQ),
                ],
            );
            tx.append(NewEvent::new(Actor::User, "profile.created", "profile", &id).row(row))?;
            Ok::<_, StoreError>(about)
        });
        written.expect("a person can write").value
    }

    fn count(&self, sql: &str) -> i64 {
        let found = self.store.read(|r| r.query(sql, [], |row| row.get(0)));
        found.expect("counts")[0]
    }

    fn damage(&self, sql: &str) {
        let db = raw(self.dir.path());
        // What another program frees without this is out of anybody's reach.
        db.execute_batch("PRAGMA secure_delete = 1").expect("sets");
        db.execute_batch(sql).expect("breaks it");
    }

    fn finds(&self, canary: &Canary) -> bool {
        let word = canary.text.split(' ').next().expect("a word");
        let found = self.store.read(|r| {
            r.query(
                "SELECT 1 FROM search_fts WHERE search_fts MATCH ?1",
                [format!("\"{word}\"")],
                |_| Ok(()),
            )
        });
        found.expect("searches").len() == 1
    }
}

#[test]
fn a_damaged_index_stops_no_command() {
    for (what, sql) in DAMAGE {
        let desk = Desk::new();
        let texts: Vec<Canary> = (0..12).map(|_| Canary::with_words(20)).collect();
        let before: Vec<ContentId> = texts[..10].iter().map(|text| desk.write(text)).collect();
        desk.damage(sql);

        // Writing goes on, and so does everything else that a command does.
        let events = desk.count("SELECT count(*) FROM events");
        let after: Vec<ContentId> = texts[10..].iter().map(|text| desk.write(text)).collect();
        assert_eq!(
            desk.count("SELECT count(*) FROM events"),
            events + 2,
            "{what}"
        );
        for (id, text) in after.iter().zip(&texts[10..]) {
            let kept = desk.store.read(|r| r.content(id)).expect("reads");
            assert_eq!(kept.as_ref(), Some(&text.text), "{what}");
        }

        // A text that was in the index before, and one that never got there.
        for (id, text) in [(&before[3], &texts[3]), (&after[0], &texts[10])] {
            let done = desk.store.purge(Actor::User, std::slice::from_ref(id));
            assert_eq!(done.expect("purges"), PurgeOutcome::Finished, "{what}");
            assert_eq!(text.files(desk.dir.path()), [], "{what}");
        }
        // Whoever fills the index is told, once for each time it is damaged.
        assert_eq!(desk.told.load(Ordering::SeqCst), 1, "{what}");

        desk.store.empty_index().expect("empties");
        assert_eq!(desk.count("SELECT count(*) FROM search_doc"), 0, "{what}");
        let last = Canary::with_words(20);
        let id = desk.write(&last);
        assert!(desk.finds(&last), "{what}: and from then on it works again");
        raw(desk.dir.path())
            .execute_batch("INSERT INTO search_fts (search_fts) VALUES ('integrity-check')")
            .expect("the index is sound");
        let done = desk.store.purge(Actor::User, &[id]);
        assert_eq!(done.expect("purges"), PurgeOutcome::Finished);
        assert!(!desk.finds(&last));
        assert_eq!(last.files(desk.dir.path()), [], "{what}");
        Canary::start_over();
    }
}

/// The engine was killed, so the next start checks the whole database. It goes
/// on if only the index is damaged, also when a purge has to be finished.
#[test]
fn a_damaged_index_stops_no_start() {
    for (what, sql) in DAMAGE {
        let desk = Desk::new();
        let text = Canary::with_words(20);
        let id = desk.write(&text);
        desk.damage(sql);
        let crashed = data_dir();
        crash_copy(desk.dir.path(), crashed.path());
        let told = Arc::new(AtomicUsize::new(0));
        let store = Store::open_with(crashed.path(), options(&told));
        let store = store.unwrap_or_else(|err| panic!("{what}: {err}"));
        assert!(store.opened().checked);
        assert_eq!(
            store.read(|r| r.content(&id)).expect("reads").as_ref(),
            Some(&text.text),
            "{what}"
        );
        let outcome = store.purge(Actor::User, std::slice::from_ref(&id));
        assert_eq!(outcome.expect("purges"), PurgeOutcome::Finished, "{what}");
        assert_eq!(text.files(crashed.path()), [], "{what}");
        drop(desk);
        Canary::start_over();
    }

    // Anything else that is damaged is still an error.
    let desk = Desk::new();
    desk.damage(
        "PRAGMA writable_schema = 1;
         UPDATE sqlite_schema SET rootpage = (SELECT rootpage FROM sqlite_schema WHERE name = 'events')
           WHERE name = 'project';",
    );
    let crashed = data_dir();
    crash_copy(desk.dir.path(), crashed.path());
    let refused = Store::open(crashed.path()).map(|_| ());
    assert!(matches!(refused, Err(StoreError::Corrupt)), "{refused:?}");
    let _ = &desk.world;
}

/// The damage is only noticed while words are being taken out, after the purge
/// was committed.
#[test]
fn damage_that_is_found_while_cleaning() {
    let desk = Desk::new();
    let text = Canary::with_words(20);
    let id = desk.write(&text);
    for _ in 0..3 {
        desk.write(&Canary::with_words(20));
    }
    // Another program reads, so the purge is not finished at once.
    let other = raw(desk.dir.path());
    other
        .execute_batch("BEGIN; SELECT count(*) FROM events;")
        .expect("reads");
    let outcome = desk.store.purge(Actor::User, &[id]).expect("purges");
    assert!(matches!(outcome, PurgeOutcome::NotFinished(_)));
    drop(other);
    desk.damage(
        "UPDATE search_state SET merging = 1;
         UPDATE search_fts_data SET block = x'00000001ffffffffffffffff' WHERE id = 10",
    );
    let outcome = desk.store.finish_purges().expect("goes on");
    assert_eq!(outcome, PurgeOutcome::Finished);
    assert_eq!(text.files(desk.dir.path()), []);
    assert_eq!(desk.told.load(Ordering::SeqCst), 1);
    assert_eq!(desk.count("SELECT count(*) FROM search_doc"), 0);
    let next = Canary::with_words(20);
    desk.write(&next);
    assert!(desk.finds(&next));
}

/// Breaks the rule that work on the index appends no events.
struct Loud;

impl Sink for Loud {
    fn changed(&mut self, tx: &mut WriteTx<'_>, changes: &[Change]) -> Result<(), StoreError> {
        let id = Id::new();
        tx.append(NewEvent::new(Actor::System, "test.said", "test", &id))?;
        Indexer.changed(tx, changes)
    }
}

/// Undoing the work on the index would undo its event as well, and the number of
/// that event would be told to everybody. So the whole command fails.
#[test]
fn an_event_is_never_undone_behind_anybodys_back() {
    let desk = Desk::new();
    desk.write(&Canary::with_words(20));
    let Desk {
        dir, store, told, ..
    } = desk;
    store.close().expect("closes");
    let (_, damage) = DAMAGE[0];
    raw(dir.path()).execute_batch(damage).expect("breaks it");
    let mut options = options(&told);
    options.sinks = vec![Box::new(Loud)];
    let store = Store::open_with(dir.path(), options).expect("opens");
    let count = || store.read(|r| r.query("SELECT max(seq) FROM events", [], |row| row.get(0)));
    let before: Vec<i64> = count().expect("reads");
    let refused = store.write(|tx| {
        let about = tx.text(ContentKind::PROFILE, "some words");
        let id = Id::new();
        let set = [
            ("about_content_id", (&about).into()),
            ("updated_seq", Value::SEQ),
        ];
        let row = RowChange::insert("profile", [("id", (&id).into())], set);
        tx.append(NewEvent::new(Actor::User, "profile.created", "profile", &id).row(row))
    });
    assert!(matches!(refused, Err(StoreError::Corrupt)), "{refused:?}");
    assert_eq!(count().expect("reads"), before);
}

/// Other errors are not taken for a damaged index, and then nothing is kept.
#[test]
fn other_errors_still_stop_a_command() {
    let desk = Desk::new();
    desk.damage(
        "CREATE TRIGGER fault BEFORE INSERT ON search_doc
         BEGIN SELECT RAISE(ABORT, 'out of order'); END;",
    );
    let events = desk.count("SELECT count(*) FROM events");
    let refused = desk.store.write(|tx| {
        let about = tx.text(ContentKind::PROFILE, "some words");
        let id = Id::new();
        let row = RowChange::insert(
            "profile",
            [("id", (&id).into())],
            [
                ("about_content_id", (&about).into()),
                ("updated_seq", Value::SEQ),
            ],
        );
        tx.append(NewEvent::new(Actor::User, "profile.created", "profile", &id).row(row))
    });
    assert!(matches!(refused, Err(StoreError::Constraint(_))));
    assert_eq!(desk.count("SELECT count(*) FROM events"), events);
    assert_eq!(desk.count("SELECT damaged FROM search_state"), 0);
    assert_eq!(desk.told.load(Ordering::SeqCst), 0);
}
