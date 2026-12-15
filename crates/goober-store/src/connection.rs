//! Opening connections, and what each one may do.
//!
//! Most settings that matter here belong to the connection and not to the
//! file, and SQLite ignores a setting it does not accept. So every connection
//! is configured in this module and then read back.

use std::collections::HashSet;
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::Duration;

use rusqlite::config::DbConfig;
use rusqlite::functions::FunctionFlags;
use rusqlite::hooks::{AuthAction, AuthContext, Authorization};
use rusqlite::{Connection, OpenFlags};

use crate::error::{Result, StoreError};

/// How long a statement waits for another process's lock.
pub(crate) const BUSY_TIMEOUT: Duration = Duration::from_secs(2);

/// Take a lock even if a thread panicked while holding it. Every value behind
/// one of this crate's locks is valid at each step, so there is nothing to
/// protect callers from.
pub(crate) fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Decides what the writing connection accepts at each moment. Shared with the
/// hooks SQLite calls, and reachable only inside this crate.
#[derive(Clone, Default)]
pub(crate) struct Guard {
    /// True while a caller's own SQL is compiled: then only reading is allowed.
    caller: Arc<AtomicBool>,
    /// The ids that the running purge may delete. Empty at all other times.
    purging: Arc<Mutex<HashSet<String>>>,
}

impl Guard {
    /// Run `f`, a caller's query, with nothing but reading allowed.
    pub(crate) fn as_caller<T>(&self, f: impl FnOnce() -> T) -> T {
        struct Reset<'a>(&'a AtomicBool);
        impl Drop for Reset<'_> {
            fn drop(&mut self) {
                self.0.store(false, Ordering::Relaxed);
            }
        }
        self.caller.store(true, Ordering::Relaxed);
        let _reset = Reset(&self.caller);
        f()
    }

    /// Run `f` with permission to delete exactly these content rows.
    pub(crate) fn while_purging<T>(&self, ids: &[String], f: impl FnOnce() -> T) -> T {
        struct Clear<'a>(&'a Mutex<HashSet<String>>);
        impl Drop for Clear<'_> {
            fn drop(&mut self) {
                lock(self.0).clear();
            }
        }
        lock(&self.purging).extend(ids.iter().cloned());
        let _clear = Clear(&self.purging);
        f()
    }

    fn may_purge(&self, id: &str) -> bool {
        lock(&self.purging).contains(id)
    }

    fn authorize(&self, context: AuthContext<'_>) -> Authorization {
        if !self.caller.load(Ordering::Relaxed) {
            return Authorization::Allow;
        }
        reading_only(context)
    }
}

/// Allows a statement to read and nothing else: no transaction control, no
/// attaching files, no settings.
fn reading_only(context: AuthContext<'_>) -> Authorization {
    match context.action {
        AuthAction::Select
        | AuthAction::Read { .. }
        | AuthAction::Function { .. }
        | AuthAction::Recursive => Authorization::Allow,
        // Full-text search asks this one itself to notice other writers.
        AuthAction::Pragma {
            pragma_name: "data_version",
            pragma_value: None,
        } => Authorization::Allow,
        _ => Authorization::Deny,
    }
}

/// The one connection that writes. The file must exist.
pub(crate) fn open_writer(file: &Path, guard: &Guard) -> Result<Connection> {
    let mut db = Connection::open_with_flags(
        file,
        OpenFlags::SQLITE_OPEN_READ_WRITE
            | OpenFlags::SQLITE_OPEN_NO_MUTEX
            | OpenFlags::SQLITE_OPEN_NOFOLLOW,
    )?;
    db.busy_timeout(BUSY_TIMEOUT)?;
    db.set_prepared_statement_cache_capacity(256);

    // Not marked deterministic: the answer depends on the moment. It has no
    // side effect, which is what "innocuous" asks for; without that, a trigger
    // may not call it while trusted_schema is off.
    let purging = guard.clone();
    db.create_scalar_function(
        "goober_may_purge",
        1,
        FunctionFlags::SQLITE_UTF8 | FunctionFlags::SQLITE_INNOCUOUS,
        move |context| Ok(purging.may_purge(&context.get::<String>(0)?)),
    )?;
    let authorizer = guard.clone();
    db.authorizer(Some(move |context: AuthContext<'_>| {
        authorizer.authorize(context)
    }))?;

    // Overwrites freed space with zeros. On from the first write, because it
    // does nothing about space that was freed while it was off.
    set(&db, "secure_delete", 1)?;
    let mode: String = db.pragma_update_and_check(None, "journal_mode", "WAL", |row| row.get(0))?;
    if mode != "wal" {
        return Err(StoreError::Setting("journal_mode"));
    }
    // NORMAL: a crash of the engine loses nothing; a power cut may lose the
    // last commits but never damages the file. Purges flush by themselves.
    set(&db, "synchronous", 1)?;
    // Ask the drive, not only the kernel, to write when the log is copied into
    // the database, so that overwritten text does not come back.
    set(&db, "checkpoint_fullfsync", 1)?;
    // So that a replaced row is seen by the delete triggers.
    set(&db, "recursive_triggers", 1)?;
    shared_settings(&db)?;
    Ok(db)
}

/// A connection that can only read.
pub(crate) fn open_reader(file: &Path, guard: &Guard) -> Result<Connection> {
    let mut db = Connection::open_with_flags(
        file,
        OpenFlags::SQLITE_OPEN_READ_ONLY
            | OpenFlags::SQLITE_OPEN_NO_MUTEX
            | OpenFlags::SQLITE_OPEN_NOFOLLOW,
    )?;
    db.busy_timeout(BUSY_TIMEOUT)?;
    let authorizer = guard.clone();
    db.authorizer(Some(move |context: AuthContext<'_>| {
        authorizer.authorize(context)
    }))?;
    set(&db, "query_only", 1)?;
    shared_settings(&db)?;
    Ok(db)
}

fn shared_settings(db: &Connection) -> Result<()> {
    // Off by default in SQLite, and per connection.
    set(db, "foreign_keys", 1)?;
    // 2 is MEMORY. A sort that does not fit the cache would otherwise write
    // text to a file outside the data directory.
    set(db, "temp_store", 2)?;
    set(db, "trusted_schema", 0)?;
    // Refuses direct writes to the search index's own tables and to the schema.
    if !db.set_db_config(DbConfig::SQLITE_DBCONFIG_DEFENSIVE, true)? {
        return Err(StoreError::Setting("defensive"));
    }
    Ok(())
}

/// Set a numeric pragma and check that it took.
fn set(db: &Connection, name: &'static str, value: i64) -> Result<()> {
    db.pragma_update(None, name, value)?;
    let now: i64 = db.pragma_query_value(None, name, |row| row.get(0))?;
    if now != value {
        return Err(StoreError::Setting(name));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pragma(db: &Connection, name: &str) -> i64 {
        db.pragma_query_value(None, name, |row| row.get(0))
            .expect("a number")
    }

    #[test]
    fn every_connection_has_its_settings() {
        let dir = crate::testing::data_dir();
        let file = dir.path().join("x.db");
        std::fs::write(&file, b"").expect("writes");
        let file = file.canonicalize().expect("exists");
        let guard = Guard::default();
        let writer = open_writer(&file, &guard).expect("opens");
        writer.execute_batch("CREATE TABLE t (x)").expect("writes");
        let reader = open_reader(&file, &Guard::default()).expect("opens");
        for (name, value) in [
            ("foreign_keys", 1),
            ("temp_store", 2),
            ("trusted_schema", 0),
        ] {
            assert_eq!(pragma(&writer, name), value, "writer {name}");
            assert_eq!(pragma(&reader, name), value, "reader {name}");
        }
        for (name, value) in [
            ("secure_delete", 1),
            ("synchronous", 1),
            ("checkpoint_fullfsync", 1),
            ("recursive_triggers", 1),
        ] {
            assert_eq!(pragma(&writer, name), value, "writer {name}");
        }
        assert_eq!(pragma(&reader, "query_only"), 1);
        assert!(reader.execute_batch("INSERT INTO t VALUES (1)").is_err());
    }

    #[test]
    fn a_refused_setting_is_an_error() {
        let db = Connection::open_in_memory().expect("opens");
        // An in-memory database keeps its own page size once it has content.
        db.execute_batch("CREATE TABLE t (x)").expect("writes");
        assert!(matches!(
            set(&db, "page_size", 8192),
            Err(StoreError::Setting("page_size"))
        ));
    }

    #[test]
    fn a_callers_query_can_only_read() {
        let dir = crate::testing::data_dir();
        let file = dir.path().join("x.db");
        std::fs::write(&file, b"").expect("writes");
        let file = file.canonicalize().expect("exists");
        let guard = Guard::default();
        let db = open_writer(&file, &guard).expect("opens");
        db.execute_batch("CREATE TABLE t (x)").expect("writes");
        for sql in [
            "INSERT INTO t VALUES (1)",
            "UPDATE t SET x = 1",
            "DELETE FROM t",
            "DROP TABLE t",
            "CREATE TEMP TABLE u (x)",
            "BEGIN",
            "COMMIT",
            "SAVEPOINT s",
            "ATTACH ':memory:' AS other",
            "PRAGMA secure_delete = 0",
            "PRAGMA foreign_keys = 0",
            "ANALYZE",
            "VACUUM",
        ] {
            let outcome = guard.as_caller(|| db.execute_batch(sql));
            assert!(outcome.is_err(), "{sql}");
        }
        guard
            .as_caller(|| db.execute_batch("SELECT count(*) FROM t"))
            .expect("reading is allowed");
        db.execute_batch("INSERT INTO t VALUES (1)")
            .expect("the store itself may write");
    }
}
