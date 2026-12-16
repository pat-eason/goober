//! Removing purged text from the files.
//!
//! A purge has two halves.
//!
//! **In the command's transaction** ([`WriteTx::purge`](crate::WriteTx::purge)):
//! the search entries, every copy in a projection, every digest and the content
//! rows go, a `content.purged` event is appended, and a row in `purge_pending`
//! says that the files still have to be cleaned. The connection overwrites freed
//! space with zeros, so the new pages are clean. After the commit the
//! write-ahead log is flushed to the drive. From then on no query can return the
//! text, whatever happens next.
//!
//! **After it**, because words can still be in parts of the search index and old
//! pages in three places:
//!
//! 1. What is left to do in the index is done (see the `words` module). With a
//!    large index that takes many short transactions, and other commands run
//!    between them.
//! 2. The backup from before the last migration is deleted ([`finish`]).
//! 3. Reads are paused, and a truncating checkpoint copies the clean pages over
//!    the old ones in the database file and empties the write-ahead log.
//! 4. Only when the log is seen to be empty is the `purge_pending` row removed.
//!
//! Every step can be repeated, and a crash between any two of them leaves the
//! row, so the next start does the second half again before anyone can use the
//! store. Another process that is reading the database keeps the log from
//! being emptied. Then the answer is [`PurgeOutcome::NotFinished`] and the
//! store keeps trying.

use std::time::{Duration, Instant};

use rusqlite::{Connection, OptionalExtension};

use crate::connection::BUSY_TIMEOUT;
use crate::error::{Result, StoreError};
use crate::files::Files;
use crate::readers::Readers;
use crate::words;

/// Whether purged text is gone from Goober's files.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[must_use = "a purge may not be finished, and the user has to be told"]
pub enum PurgeOutcome {
    /// The text is in none of Goober's files.
    Finished,
    /// Nothing in Goober can show the text any more, but a file still holds
    /// some of it. The store tries again by itself, and at the next start.
    NotFinished(PurgeBlock),
}

/// What kept a purge from finishing.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PurgeBlock {
    /// Another program is reading the database.
    InUse,
    /// Words of it are still being taken out of the search index.
    Index,
    /// The backup could not be deleted.
    Backup,
    /// Writing to the database failed, for example on a full disk.
    Database,
}

impl PurgeBlock {
    /// Stable machine-readable code.
    pub fn code(self) -> &'static str {
        match self {
            Self::InUse => "database_in_use",
            Self::Index => "search_index_not_clean",
            Self::Backup => "backup_not_deleted",
            Self::Database => "database_write_failed",
        }
    }
}

/// The newest purge whose bytes may still be in a file.
pub(crate) fn pending(db: &Connection) -> Result<Option<i64>> {
    Ok(db
        .query_row("SELECT max(seq) FROM purge_pending", [], |row| {
            row.get::<_, Option<i64>>(0)
        })
        .optional()?
        .flatten())
}

/// The second half of a purge that the last engine did not finish, before anyone
/// can use the store.
pub(crate) fn finish_at_start(
    db: &Connection,
    files: &Files,
    version: i64,
    patience: Duration,
) -> PurgeOutcome {
    // Earlier versions have nothing to do in the index.
    if version >= words::SINCE && matches!(pending(db), Ok(Some(_))) {
        loop {
            match words::clean_alone(db, words::STEP, || ()) {
                Ok(false) => {}
                Ok(true) => break,
                Err(_) => return PurgeOutcome::NotFinished(PurgeBlock::Database),
            }
        }
        return finish(db, files, None, patience);
    }
    finish_files(db, files, None, patience)
}

/// The second half of a purge, once the index is clean. Waits up to `patience`
/// for readers and then ends those of the store itself, which can take a moment
/// longer.
pub(crate) fn finish(
    db: &Connection,
    files: &Files,
    readers: Option<&Readers>,
    patience: Duration,
) -> PurgeOutcome {
    match words::is_clean(db) {
        Ok(true) => finish_files(db, files, readers, patience),
        Ok(false) => PurgeOutcome::NotFinished(PurgeBlock::Index),
        Err(_) => PurgeOutcome::NotFinished(PurgeBlock::Database),
    }
}

fn finish_files(
    db: &Connection,
    files: &Files,
    readers: Option<&Readers>,
    patience: Duration,
) -> PurgeOutcome {
    let newest = match pending(db) {
        Ok(None) => return PurgeOutcome::Finished,
        Ok(Some(seq)) => seq,
        Err(_) => return PurgeOutcome::NotFinished(PurgeBlock::Database),
    };
    if files.remove_backups().is_err() {
        return PurgeOutcome::NotFinished(PurgeBlock::Backup);
    }
    let started = Instant::now();
    let paused = readers.map(|readers| readers.pause(patience));
    let emptied = empty_log(db, files, patience.saturating_sub(started.elapsed()));
    drop(paused);
    match emptied {
        Ok(true) => {}
        Ok(false) => return PurgeOutcome::NotFinished(PurgeBlock::InUse),
        Err(_) => return PurgeOutcome::NotFinished(PurgeBlock::Database),
    }
    // Writes to the log again, but only pages that are already clean.
    match db.execute("DELETE FROM purge_pending WHERE seq <= ?1", [newest]) {
        Ok(_) => PurgeOutcome::Finished,
        Err(_) => PurgeOutcome::NotFinished(PurgeBlock::Database),
    }
}

/// Copy the whole log into the database and cut it to nothing. False when a
/// reader was in the way for all of `patience`.
pub(crate) fn empty_log(db: &Connection, files: &Files, patience: Duration) -> Result<bool> {
    let deadline = Instant::now() + patience;
    // Waiting is done here, where there is a limit to it.
    db.busy_timeout(Duration::from_millis(20))?;
    let emptied = loop {
        let busy = db.query_row("PRAGMA wal_checkpoint(TRUNCATE)", [], |row| {
            row.get::<_, i64>(0)
        });
        match busy {
            // Believed only when the file agrees.
            Ok(0) => break files.wal_is_empty(),
            Ok(_) if Instant::now() < deadline => {
                std::thread::sleep(Duration::from_millis(20));
            }
            Ok(_) => break Ok(false),
            Err(err) => break Err(StoreError::from(err)),
        }
    };
    db.busy_timeout(BUSY_TIMEOUT)?;
    emptied
}
