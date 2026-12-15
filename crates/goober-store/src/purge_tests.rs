//! What a crash leaves at each step of a purge.
//!
//! A crash of the engine leaves the files as they were at that moment, so each
//! test stops the work at one step, copies the files, and opens the copy.

use rusqlite::Connection;
use tempfile::TempDir;

use super::*;
use crate::event::{ContentKind, Id, NewEvent, RowChange, Value};
use crate::purge::PurgeBlock;
use crate::testing::{Canary, crash_copy, data_dir, read_raw};

/// A database with one profile text and a backup that also holds it.
struct Scene {
    dir: TempDir,
    store: Store,
    text: ContentId,
    canary: Canary,
}

fn scene() -> Scene {
    let dir = data_dir();
    let store = Store::open(dir.path()).expect("opens");
    // Long enough to fill several pages.
    let canary = Canary::with_words(600);
    let text = canary.text.clone();
    let id = store
        .write(move |tx| {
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
        })
        .expect("writes")
        .value;
    store
        .run(|writer| writer.files.back_up(&writer.db))
        .expect("backs up");
    Scene {
        dir,
        store,
        text: id,
        canary,
    }
}

fn crash(from: &TempDir) -> TempDir {
    let to = data_dir();
    crash_copy(from.path(), to.path());
    to
}

fn text_of(store: &Store, id: &ContentId) -> Option<String> {
    store.read(|r| r.content(id)).expect("reads")
}

/// Do a purge by hand, stopping at every step to copy what a crash would leave.
fn purge_in_steps(scene: &Scene) -> Vec<(&'static str, TempDir)> {
    let Scene { store, text, .. } = scene;
    let at = |name, step: &dyn Fn()| {
        step();
        (name, crash(&scene.dir))
    };
    let run = |job: fn(&mut Writer, &ContentId) -> Result<()>| {
        let text = text.clone();
        store.run(move |writer| job(writer, &text)).expect("works");
    };
    vec![
        at("before the commit", &|| {
            run(|writer, text| {
                writer.db.execute_batch("BEGIN IMMEDIATE")?;
                let mut tx = WriteTx::new(&writer.db, &writer.guard, &writer.catalog);
                tx.purge(Actor::User, [text])?;
                tx.finish(&mut [])?;
                // Changed pages that go to the log without a commit, as they
                // do when a transaction outgrows the cache.
                writer.db.cache_flush()?;
                crash_point(writer)
            });
        }),
        at("after the commit", &|| {
            run(|writer, text| {
                writer.db.execute_batch("BEGIN IMMEDIATE")?;
                let mut tx = WriteTx::new(&writer.db, &writer.guard, &writer.catalog);
                tx.purge(Actor::User, [text])?;
                tx.finish(&mut [])?;
                Ok(writer.db.execute_batch("COMMIT")?)
            });
        }),
        at("after the backup is gone", &|| {
            run(|writer, _| writer.files.remove_backups());
        }),
        at("after the log is empty", &|| {
            run(|writer, _| {
                assert!(empty_log(&writer.db, &writer.files, Duration::ZERO)?);
                Ok(())
            });
        }),
        at("after the last step", &|| {
            run(|writer, _| {
                let outcome = writer.finish_purges(Duration::ZERO);
                assert_eq!(outcome, PurgeOutcome::Finished);
                Ok(())
            });
        }),
    ]
}

/// The copy of an open transaction has to be taken while it is open, and the
/// store rolls back what a job leaves open. So this one is copied here.
fn crash_point(writer: &Writer) -> Result<()> {
    let from = writer.files.database();
    let from = from.parent().expect("a directory");
    let to = from.join("open-transaction");
    std::fs::create_dir(&to)?;
    for name in ["goober.db", "goober.db-wal", "goober.db.bak"] {
        std::fs::write(to.join(name), read_raw(&from.join(name)))?;
    }
    Ok(())
}

#[test]
fn purge_survives_a_crash_at_every_step() {
    let scene = scene();
    assert_eq!(
        scene
            .canary
            .files(scene.dir.path())
            .iter()
            .map(|(name, _)| name.as_str())
            .collect::<Vec<_>>(),
        ["goober.db-wal", "goober.db.bak"],
        "the scan finds it before the purge"
    );
    let steps = purge_in_steps(&scene);

    // With its transaction open: nothing has happened.
    let open = scene.dir.path().join("open-transaction");
    let store = Store::open(&open).expect("opens");
    assert_eq!(store.opened().purge, PurgeOutcome::Finished);
    assert_eq!(
        text_of(&store, &scene.text),
        Some(scene.canary.text.clone())
    );
    assert!(open.join("goober.db.bak").exists());
    let outcome = store
        .purge(Actor::User, std::slice::from_ref(&scene.text))
        .expect("purges");
    assert_eq!(outcome, PurgeOutcome::Finished);
    assert_eq!(scene.canary.files(&open), []);

    for (name, dir) in &steps[1..] {
        let left = scene.canary.files(dir.path());
        let still_there = *name == "after the commit" || *name == "after the backup is gone";
        assert_eq!(!left.is_empty(), still_there, "{name}: {left:?}");

        let store = Store::open(dir.path()).expect("opens");
        assert!(store.opened().checked, "{name}: a crash is noticed");
        assert_eq!(store.opened().purge, PurgeOutcome::Finished, "{name}");
        assert_eq!(text_of(&store, &scene.text), None, "{name}");
        assert_eq!(scene.canary.files(dir.path()), [], "{name}");
        let pending = store
            .run(|writer| purge::pending(&writer.db))
            .expect("reads");
        assert_eq!(pending, None, "{name}");
        store.rebuild_projections().expect("rebuilds");
    }
}

/// The next start cannot finish it either, and says so.
#[test]
fn purge_stays_unfinished_across_a_start() {
    let scene = scene();
    let steps = purge_in_steps(&scene);
    let (name, dir) = &steps[1];
    assert_eq!(*name, "after the commit");
    // Another program reads the old state: from the log, which is not empty.
    let other = Connection::open(dir.path().join("goober.db")).expect("opens");
    other
        .execute_batch("BEGIN; SELECT count(*) FROM events;")
        .expect("reads");

    let options = || StoreOptions {
        purge_patience: Duration::from_millis(50),
        purge_retry: Duration::from_secs(3600),
        ..StoreOptions::default()
    };
    let store = Store::open_with(dir.path(), options()).expect("opens");
    let blocked = PurgeOutcome::NotFinished(PurgeBlock::InUse);
    assert_eq!(store.opened().purge, blocked);
    assert_eq!(text_of(&store, &scene.text), None, "but nothing shows it");
    store.close().expect("closes");
    assert!(!scene.canary.files(dir.path()).is_empty());

    drop(other);
    let store = Store::open_with(dir.path(), options()).expect("opens");
    assert_eq!(store.opened().purge, PurgeOutcome::Finished);
    assert_eq!(scene.canary.files(dir.path()), []);
}

#[test]
fn purge_reports_a_backup_it_cannot_delete() {
    let scene = scene();
    // A directory with the backup's name cannot be removed as a file.
    let stuck = scene.dir.path().join("goober.db.bak.stuck");
    std::fs::create_dir(&stuck).expect("creates");
    let outcome = scene
        .store
        .purge(Actor::User, std::slice::from_ref(&scene.text))
        .expect("the text itself is deleted");
    assert_eq!(outcome, PurgeOutcome::NotFinished(PurgeBlock::Backup));
    assert_eq!(text_of(&scene.store, &scene.text), None);

    std::fs::remove_dir(&stuck).expect("removes");
    let outcome = scene.store.finish_purges().expect("runs");
    assert_eq!(outcome, PurgeOutcome::Finished);
    assert_eq!(scene.canary.files(scene.dir.path()), []);
}

/// The trigger lets a purge through, but only for its own ids, only while it
/// runs, and only on this connection.
#[test]
fn immutable_on_the_writing_connection() {
    let scene = scene();
    let text = scene.text.to_string();
    scene
        .store
        .run(move |writer| {
            let delete = |db: &Connection| {
                db.execute("DELETE FROM content WHERE id = ?1", [&text])
                    .map_err(StoreError::from)
            };
            let refused = |outcome: Result<usize>| {
                matches!(outcome, Err(StoreError::Constraint(why))
                    if why == "content is deleted only by a purge")
            };
            assert!(refused(delete(&writer.db)));
            let other = [Id::new().to_string()];
            let outcome = writer.guard.while_purging(&other, || delete(&writer.db));
            assert!(refused(outcome), "permission for another id");
            assert!(refused(delete(&writer.db)), "permission has ended");
            let replaced = writer.db.execute(
                "UPDATE OR REPLACE content SET body = 'x' WHERE id = ?1",
                [&text],
            );
            assert!(replaced.is_err());
            let events = writer.db.execute("DELETE FROM events", []);
            assert!(events.is_err());
            Ok::<_, StoreError>(())
        })
        .expect("runs");
    assert!(text_of(&scene.store, &scene.text).is_some());
}
