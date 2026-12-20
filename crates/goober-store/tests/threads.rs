//! One writer, several readers, opening and closing.

mod common;

use std::sync::{Arc, Barrier, mpsc};
use std::time::Duration;

use common::{crash_copy, data_dir, seed};
use goober_store::{
    Actor, NewEvent, PurgeOutcome, Reader, Store, StoreError, StoreOptions, WriteTx,
};

fn count_one(tx: &mut WriteTx<'_>) -> Result<i64, StoreError> {
    tx.append(NewEvent::new(
        Actor::System,
        "test.counted",
        "counter",
        "counter",
    ))
}

fn events(r: &Reader<'_>) -> Result<i64, StoreError> {
    let counts = r.query("SELECT count(*) FROM events", [], |row| row.get(0))?;
    Ok(counts[0])
}

#[test]
fn writes_from_many_threads_are_kept_in_order() {
    let dir = data_dir();
    let store = Store::open(dir.path()).expect("opens");
    let mut seqs: Vec<i64> = std::thread::scope(|scope| {
        let threads: Vec<_> = (0..8)
            .map(|_| {
                scope.spawn(|| -> Vec<i64> {
                    (0..25)
                        .map(|_| store.write(count_one).expect("writes").value)
                        .collect()
                })
            })
            .collect();
        threads
            .into_iter()
            .flat_map(|thread| {
                let seqs = thread.join().expect("ends");
                assert!(seqs.is_sorted(), "one thread's writes keep their order");
                seqs
            })
            .collect()
    });
    seqs.sort_unstable();
    assert_eq!(seqs, (1..=200).collect::<Vec<_>>());
    assert_eq!(store.read(events).expect("reads"), 200);
}

#[test]
fn close_finishes_what_was_asked_for() {
    let dir = data_dir();
    let store = Store::open(dir.path()).expect("opens");
    let kept = std::thread::scope(|scope| {
        let start = Arc::new(Barrier::new(5));
        let threads: Vec<_> = (0..4)
            .map(|_| {
                let start = Arc::clone(&start);
                let store = &store;
                scope.spawn(move || {
                    start.wait();
                    let mut kept = 0;
                    loop {
                        match store.write(count_one) {
                            Ok(_) => kept += 1,
                            Err(StoreError::Closed) => return kept,
                            Err(err) => panic!("{err}"),
                        }
                    }
                })
            })
            .collect();
        start.wait();
        std::thread::sleep(Duration::from_millis(30));
        store.close().expect("closes");
        threads
            .into_iter()
            .map(|thread| thread.join().expect("ends"))
            .sum::<i64>()
    });
    assert!(kept > 0);
    store.close().expect("closing again is fine");
    assert!(matches!(store.read(events), Err(StoreError::Closed)));
    assert!(matches!(store.write(count_one), Err(StoreError::Closed)));
    assert!(matches!(store.finish_purges(), Err(StoreError::Closed)));
    let left: Vec<_> = std::fs::read_dir(dir.path())
        .expect("lists")
        .map(|entry| entry.expect("an entry").file_name())
        .collect();
    assert_eq!(left, ["goober.db"], "the log was copied and removed");

    let store = Store::open(dir.path()).expect("opens");
    assert!(!store.opened().checked);
    assert_eq!(store.read(events).expect("reads"), kept);
}

#[test]
fn a_crash_is_noticed_at_the_next_start() {
    let (dir, copy) = (data_dir(), data_dir());
    let store = Store::open(dir.path()).expect("opens");
    assert_eq!(store.opened().from_version, 0);
    assert!(!store.opened().checked);
    seed(&store);
    let before = store.read(events).expect("reads");
    crash_copy(dir.path(), copy.path());

    let after = Store::open(copy.path()).expect("opens");
    assert!(after.opened().checked);
    assert!(after.opened().from_version > 0);
    assert_eq!(after.read(events).expect("reads"), before);
}

#[test]
fn a_damaged_database_is_not_opened_after_a_crash() {
    let (dir, copy) = (data_dir(), data_dir());
    let store = Store::open(dir.path()).expect("opens");
    seed(&store);
    store.close().expect("closes");
    crash_copy(dir.path(), copy.path());
    let file = copy.path().join("goober.db");
    let mut bytes = common::read_raw(&file);
    // Everything after the first pages, which hold the schema.
    for page in bytes.chunks_mut(4096).skip(8) {
        page[..64].fill(0x5A);
    }
    std::fs::write(&file, bytes).expect("writes");
    std::fs::write(copy.path().join("goober.db-wal"), b"").expect("looks like a crash");
    let opened = Store::open(copy.path()).map(|_| ());
    assert!(matches!(opened, Err(StoreError::Corrupt)), "{opened:?}");
}

#[test]
fn a_write_inside_a_write_is_an_error() {
    let dir = data_dir();
    let store = Arc::new(Store::open(dir.path()).expect("opens"));
    let inner = Arc::clone(&store);
    let nested = store
        .write(move |tx| {
            let nested = inner.write(count_one).map(|_| ());
            let closed = inner.close();
            count_one(tx)?;
            Ok::<_, StoreError>((nested, closed))
        })
        .expect("the outer one works")
        .value;
    assert!(matches!(
        nested,
        (Err(StoreError::Nested), Err(StoreError::Nested))
    ));
    assert_eq!(store.read(events).expect("reads"), 1);
}

#[test]
fn a_command_can_fail_with_its_own_error() {
    #[derive(Debug, PartialEq)]
    enum Refused {
        ProjectOpen,
        Store(&'static str),
    }
    impl From<StoreError> for Refused {
        fn from(err: StoreError) -> Self {
            Self::Store(err.code())
        }
    }
    let dir = data_dir();
    let store = Store::open(dir.path()).expect("opens");
    let refused = store.write(|tx| {
        count_one(tx)?;
        Err::<(), _>(Refused::ProjectOpen)
    });
    assert_eq!(refused.map(|_| ()), Err(Refused::ProjectOpen));
    let refused = store.read(|r| {
        r.query("SELECT nothing FROM events", [], |_| Ok(()))?;
        Ok::<_, Refused>(())
    });
    assert_eq!(refused, Err(Refused::Store("database")));
    assert_eq!(store.read(events).expect("reads"), 0);
}

#[test]
fn a_read_sees_one_moment() {
    let dir = data_dir();
    let store = Store::open(dir.path()).expect("opens");
    store.write(count_one).expect("writes");
    let (before, after) = store
        .read(|r| {
            let before = events(r)?;
            // Waits for the writer, which does not wait for this read.
            store.write(count_one)?;
            Ok::<_, StoreError>((before, events(r)?))
        })
        .expect("reads");
    assert_eq!((before, after), (1, 1));
    assert_eq!(store.read(events).expect("reads"), 2);
}

/// A read that forgot to end. Purging does not wait for it for ever, and the
/// answer is still the truth.
#[test]
fn a_purge_ends_reads_that_are_in_the_way() {
    let dir = data_dir();
    let options = StoreOptions {
        purge_patience: Duration::from_millis(100),
        purge_retry: Duration::from_secs(3600),
        // Nothing but the purge ends a read here.
        read_limit: Duration::from_secs(3600),
        ..StoreOptions::default()
    };
    let store = Store::open_with(dir.path(), options).expect("opens");
    let world = seed(&store);
    for endless in [false, true] {
        let name = if endless { "recap" } else { "message" };
        let (started, wait) = mpsc::channel();
        let (release, released) = mpsc::channel();
        let store = &store;
        std::thread::scope(|scope| {
            // Dropped when an assertion fails, so that the reader ends too.
            let release = release;
            let reader = scope.spawn(move || {
                store.read(|r| {
                    events(r)?;
                    started.send(()).expect("waits");
                    if endless {
                        // Busy in SQLite, so it has to be interrupted.
                        r.query(
                            "WITH RECURSIVE n (i) AS (SELECT 1 UNION ALL SELECT i + 1 FROM n)
                             SELECT count(*) FROM n, events",
                            [],
                            |_| Ok(()),
                        )?;
                    } else {
                        // Doing something else while its transaction is open.
                        released.recv().expect("waits");
                    }
                    events(r)
                })
            });
            wait.recv().expect("starts");
            // The reader goes on until it is ended, so a purge that waited for
            // it would never come back as finished.
            let outcome = store.purge(Actor::User, &world.contents(&[name]));
            assert_eq!(outcome.expect("purges"), PurgeOutcome::Finished);
            let _ = release.send(());
            let ended = reader.join().expect("ends");
            assert!(matches!(ended, Err(StoreError::ReadExpired)), "{ended:?}");
        });
        assert_eq!(world.canary(name).files(dir.path()), []);
        store.read(events).expect("the reader works again");
    }
}

/// Without a purge too: the log could not be emptied while a read is open.
#[test]
fn a_read_has_a_time_limit() {
    let dir = data_dir();
    let options = StoreOptions {
        readers: 1,
        read_limit: Duration::from_millis(50),
        ..StoreOptions::default()
    };
    let store = Store::open_with(dir.path(), options).expect("opens");
    store.write(count_one).expect("writes");
    let late = store.read(|r| {
        events(r)?;
        std::thread::sleep(Duration::from_millis(80));
        store.write(count_one)?;
        events(r)
    });
    assert!(matches!(late, Err(StoreError::ReadExpired)), "{late:?}");
    assert_eq!(store.read(events).expect("reads"), 2);
}

#[test]
fn a_panic_in_a_read_gives_the_reader_back() {
    let dir = data_dir();
    let options = StoreOptions {
        readers: 1,
        ..StoreOptions::default()
    };
    let store = Store::open_with(dir.path(), options).expect("opens");
    std::thread::scope(|scope| {
        let panicked = scope
            .spawn(|| store.read(|_| -> Result<(), StoreError> { panic!("a fault in a read") }))
            .join();
        assert!(panicked.is_err());
    });
    assert_eq!(store.read(events).expect("reads"), 0);
}

#[test]
fn development_builds_refuse_the_real_directory() {
    let home = std::env::var_os("HOME").expect("set");
    let live = goober_paths::live_data_dir(home.as_ref());
    if cfg!(debug_assertions) {
        let refused = Store::open(&live).map(|_| ());
        assert!(matches!(refused, Err(StoreError::DataDir(_))));
    }
    let refused = Store::open("relative".as_ref()).map(|_| ());
    assert!(matches!(refused, Err(StoreError::DataDir(_))));
}

#[test]
fn errors_do_not_carry_data() {
    let dir = data_dir();
    let store = Store::open(dir.path()).expect("opens");
    let world = seed(&store);
    let canary = world.canary("message").text.clone();
    // A search whose text is not a valid query: SQLite's message quotes it.
    let err = store
        .read(|r| {
            let words = format!("\"{canary}");
            r.query(
                "SELECT rowid FROM search_fts WHERE search_fts MATCH ?1",
                [words],
                |_| Ok(()),
            )
        })
        .expect_err("not a query");
    assert!(!format!("{err} {err:?}").contains(&canary[..9]), "{err:?}");
    // A value of the wrong type.
    let err = store
        .read(|r| r.query("SELECT body FROM content", [], |row| row.get::<_, i64>(0)))
        .expect_err("not a number");
    assert!(!format!("{err} {err:?}").contains(&canary[..9]), "{err:?}");
}
