//! Reading beside the writer.
//!
//! A read transaction pins the write-ahead log: while one is open, the log
//! cannot be emptied, and an old copy of purged text may still be in it. So a
//! reader belongs to the store, not to its user. The store can refuse new
//! reads for a moment and can end a read that has had its time, even if the
//! code that started it is not running SQL at that moment.

use std::collections::BTreeMap;
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Condvar, Mutex, TryLockError};
use std::time::{Duration, Instant};

use rusqlite::{Connection, InterruptHandle, Params, Row};
use serde_json::Value as Json;

use crate::connection::{Guard, lock, open_reader};
use crate::error::{Result, StoreError};
use crate::event::{ContentId, EventRecord};
use crate::projection;

/// How long a caller waits for a free reader.
const WAIT: Duration = Duration::from_secs(10);
/// How long ending a read may take once it has been interrupted.
const END: Duration = Duration::from_secs(1);

pub(crate) struct Readers {
    slots: Vec<Slot>,
    state: Mutex<State>,
    changed: Condvar,
}

struct Slot {
    /// None once the store is closed.
    db: Mutex<Option<Connection>>,
    guard: Guard,
    interrupt: InterruptHandle,
    /// The store ended this read; its user has not noticed yet.
    expired: AtomicBool,
}

#[derive(Default)]
struct State {
    free: Vec<usize>,
    /// Reads in progress, and when each began.
    active: BTreeMap<usize, Instant>,
    paused: bool,
    closed: bool,
}

impl Readers {
    pub(crate) fn open(file: &Path, count: usize) -> Result<Self> {
        let slots = (0..count.max(1))
            .map(|_| {
                let guard = Guard::default();
                let db = open_reader(file, &guard)?;
                Ok(Slot {
                    interrupt: db.get_interrupt_handle(),
                    db: Mutex::new(Some(db)),
                    guard,
                    expired: AtomicBool::new(false),
                })
            })
            .collect::<Result<Vec<_>>>()?;
        let state = State {
            free: (0..slots.len()).collect(),
            ..State::default()
        };
        Ok(Self {
            slots,
            state: Mutex::new(state),
            changed: Condvar::new(),
        })
    }

    /// Run `f` on the calling thread. All its queries see the same moment.
    pub(crate) fn read<T, E: From<StoreError>>(
        &self,
        f: impl FnOnce(&Reader<'_>) -> Result<T, E>,
    ) -> Result<T, E> {
        let lease = self.lease()?;
        let slot = &self.slots[lease.index];
        slot.with(|db| Ok(db.execute_batch("BEGIN")?))?;
        f(&Reader { slot })
    }

    fn lease(&self) -> Result<Lease<'_>> {
        let state = lock(&self.state);
        let (mut state, _) = self
            .changed
            .wait_timeout_while(state, WAIT, |state| {
                !state.closed && (state.paused || state.free.is_empty())
            })
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        if state.closed {
            return Err(StoreError::Closed);
        }
        if state.paused {
            return Err(StoreError::ReadersBusy);
        }
        let index = state.free.pop().ok_or(StoreError::ReadersBusy)?;
        state.active.insert(index, Instant::now());
        self.slots[index].expired.store(false, Ordering::Release);
        Ok(Lease {
            readers: self,
            index,
        })
    }

    /// Stop new reads, give those in progress `patience` to end, and then end
    /// them. Reads start again when the result is dropped.
    pub(crate) fn pause(&self, patience: Duration) -> Pause<'_> {
        let mut state = lock(&self.state);
        state.paused = true;
        let (state, _) = self
            .changed
            .wait_timeout_while(state, patience, |state| !state.active.is_empty())
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        let left: Vec<usize> = state.active.keys().copied().collect();
        drop(state);
        for index in left {
            self.slots[index].end(END);
        }
        Pause { readers: self }
    }

    /// End every read that has run for longer than `limit`, so that a reader
    /// that was forgotten cannot make the log grow without end.
    pub(crate) fn end_older_than(&self, limit: Duration) {
        let old: Vec<usize> = lock(&self.state)
            .active
            .iter()
            .filter(|(_, began)| began.elapsed() > limit)
            .map(|(index, _)| *index)
            .collect();
        for index in old {
            // No waiting: this runs before every write, and the next one tries
            // again.
            self.slots[index].end(Duration::ZERO);
        }
    }

    /// Refuse all further reads and close the connections.
    pub(crate) fn close(&self, patience: Duration) {
        lock(&self.state).closed = true;
        self.changed.notify_all();
        drop(self.pause(patience));
        for slot in &self.slots {
            // A connection that is still in use closes when its user returns.
            if let Ok(mut db) = slot.db.try_lock() {
                db.take();
            }
        }
    }
}

pub(crate) struct Pause<'a> {
    readers: &'a Readers,
}

impl Drop for Pause<'_> {
    fn drop(&mut self) {
        lock(&self.readers.state).paused = false;
        self.readers.changed.notify_all();
    }
}

struct Lease<'a> {
    readers: &'a Readers,
    index: usize,
}

impl Drop for Lease<'_> {
    fn drop(&mut self) {
        let closed = lock(&self.readers.state).closed;
        let slot = &self.readers.slots[self.index];
        let mut db = lock(&slot.db);
        if closed {
            db.take();
        } else if let Some(db) = db.as_ref() {
            roll_back(db);
        }
        drop(db);
        let mut state = lock(&self.readers.state);
        state.active.remove(&self.index);
        state.free.push(self.index);
        drop(state);
        self.readers.changed.notify_all();
    }
}

fn roll_back(db: &Connection) {
    // Fails only when no transaction is open, which is the state we want.
    if !db.is_autocommit() {
        let _ = db.execute_batch("ROLLBACK");
    }
}

impl Slot {
    fn with<T>(&self, f: impl FnOnce(&Connection) -> Result<T>) -> Result<T> {
        let db = lock(&self.db);
        let db = db.as_ref().ok_or(StoreError::Closed)?;
        // Looked at under the lock, because `end` sets it before it takes one.
        if self.expired.load(Ordering::Acquire) {
            return Err(StoreError::ReadExpired);
        }
        f(db)
    }

    /// End the read in this slot from outside, trying for as long as `wait`.
    fn end(&self, wait: Duration) {
        self.expired.store(true, Ordering::Release);
        let deadline = Instant::now() + wait;
        loop {
            let free = match self.db.try_lock() {
                Ok(db) => Some(db),
                Err(TryLockError::Poisoned(db)) => Some(db.into_inner()),
                Err(TryLockError::WouldBlock) => None,
            };
            if let Some(db) = free {
                if let Some(db) = db.as_ref() {
                    roll_back(db);
                }
                return;
            }
            // A statement is running. An interrupt that arrives between two
            // statements has no effect, so it is repeated.
            self.interrupt.interrupt();
            if Instant::now() > deadline {
                return;
            }
            std::thread::sleep(Duration::from_millis(1));
        }
    }
}

/// Reads the database as it was at one moment.
///
/// Dropped when the closure given to [`Store::read`](crate::Store::read)
/// returns. The store may end it earlier; queries then fail with
/// [`StoreError::ReadExpired`], and the read can be tried again.
pub struct Reader<'a> {
    slot: &'a Slot,
}

impl Reader<'_> {
    /// Run a query and collect its rows. Keep `map` short: it holds the reader.
    ///
    /// `sql` is code. Pass values as parameters.
    pub fn query<T>(
        &self,
        sql: &str,
        params: impl Params,
        map: impl FnMut(&Row<'_>) -> rusqlite::Result<T>,
    ) -> Result<Vec<T>> {
        self.slot
            .with(|db| query(db, &self.slot.guard, sql, params, map))
    }

    /// The text with this id, or None when it was purged.
    pub fn content(&self, id: &ContentId) -> Result<Option<String>> {
        self.slot.with(|db| projection::body(db, id.as_str()))
    }

    /// Up to `limit` events after `seq`, oldest first.
    pub fn events_since(&self, seq: i64, limit: usize) -> Result<Vec<EventRecord>> {
        self.slot
            .with(|db| events_since(db, &self.slot.guard, seq, limit))
    }
}

pub(crate) fn query<T>(
    db: &Connection,
    guard: &Guard,
    sql: &str,
    params: impl Params,
    map: impl FnMut(&Row<'_>) -> rusqlite::Result<T>,
) -> Result<Vec<T>> {
    guard.as_caller(|| {
        // Not cached: a cached statement would skip the authorizer.
        let mut statement = db.prepare(sql)?;
        if !statement.readonly() {
            return Err(StoreError::invalid("a query may only read"));
        }
        let rows = statement.query_map(params, map)?;
        Ok(rows.collect::<rusqlite::Result<Vec<T>>>()?)
    })
}

pub(crate) fn events_since(
    db: &Connection,
    guard: &Guard,
    seq: i64,
    limit: usize,
) -> Result<Vec<EventRecord>> {
    let rows = query(
        db,
        guard,
        "SELECT seq, id, ts, actor, kind, entity_type, entity_id, payload FROM events
         WHERE seq > ?1 ORDER BY seq LIMIT ?2",
        (seq, i64::try_from(limit).unwrap_or(i64::MAX)),
        |row| {
            let payload: String = row.get(7)?;
            let record = EventRecord {
                seq: row.get(0)?,
                id: row.get(1)?,
                ts: row.get(2)?,
                actor: row.get(3)?,
                kind: row.get(4)?,
                entity_type: row.get(5)?,
                entity_id: row.get(6)?,
                data: BTreeMap::new(),
            };
            Ok((record, payload))
        },
    )?;
    rows.into_iter()
        .map(|(record, payload)| {
            let payload: Json = serde_json::from_str(&payload)
                .map_err(|_| StoreError::invalid("payload is not JSON"))?;
            let data = payload.get("data").and_then(Json::as_object);
            Ok(EventRecord {
                data: data
                    .map(|data| data.clone().into_iter().collect())
                    .unwrap_or_default(),
                ..record
            })
        })
        .collect()
}
