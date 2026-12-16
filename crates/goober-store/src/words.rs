//! Getting words out of the search index for good.
//!
//! What [`put_in`] puts into the index it also keeps in `search_text`, and
//! [`take_out`] goes by that. So the words that are taken out are always those
//! that were put in, and the schema refuses to delete any of it in another order.
//!
//! **Taking out much at once.** SQLite can take the words of a document out of
//! every page they are in. That is quick for one message and would keep
//! everybody waiting for thousands of files. So when a command removes more than
//! [`AT_ONCE`], its documents are only marked as removed, and `leftovers` says
//! that their words are still there. They are gone once all of the index has
//! been written again, which the next purge does.
//!
//! **Writing it again a little at a time.** [`clean`] does that in short
//! transactions, with everybody else's commands between them. It is also needed
//! after a small removal. SQLite merges parts of the index by itself, a few
//! pages with each write. While such a merge is half done, the parts it reads
//! from keep a few beginnings of words that have moved on to the new part, and
//! taking the words out does not reach those. They go when the merge is done.
//!
//! How far that is is in `search_state`, so a crash only interrupts it.

use std::time::{Duration, Instant};

use rusqlite::{Connection, OptionalExtension};

use crate::error::{Result, StoreError};

/// The version of the database since which all of this is there.
pub(crate) const SINCE: i64 = 3;

/// How much text, in bytes, one command takes out of the index word by word.
/// Two long messages fit.
pub(crate) const AT_ONCE: i64 = 10_000;

/// How long one step of [`clean`] may go on starting more work. Everybody else
/// waits for a step.
pub(crate) const STEP: Duration = Duration::from_millis(5);

/// How many pages SQLite writes before the clock is looked at again.
const PAGES: i64 = 32;

/// Whether the index is damaged and waits to be emptied.
pub(crate) fn is_damaged(db: &Connection) -> Result<bool> {
    state(db, "damaged = 1")
}

/// Whether documents were removed whose words are still there.
pub(crate) fn has_leftovers(db: &Connection) -> Result<bool> {
    state(db, "leftovers = 1")
}

/// Whether nothing that was removed before the last purge is left in the index.
pub(crate) fn is_clean(db: &Connection) -> Result<bool> {
    state(db, "cleaning = 'no'")
}

fn state(db: &Connection, what: &str) -> Result<bool> {
    let sql = format!("SELECT {what} FROM search_state");
    Ok(db.prepare_cached(&sql)?.query_row([], |row| row.get(0))?)
}

/// Index the document with this number.
pub(crate) fn put_in(db: &Connection, id: i64, title: &str, body: &str) -> Result<()> {
    for sql in [
        "INSERT INTO search_text (id, title, body) VALUES (?1, ?2, ?3)",
        "INSERT INTO search_fts (rowid, title, body) VALUES (?1, ?2, ?3)",
    ] {
        db.prepare_cached(sql)?.execute((id, title, body))?;
    }
    Ok(())
}

/// How much text it has in the index, in bytes.
pub(crate) fn size(db: &Connection, id: i64) -> Result<i64> {
    let size = db
        .prepare_cached(
            "SELECT octet_length(title) + octet_length(body) FROM search_text WHERE id = ?1",
        )?
        .query_row([id], |row| row.get(0))
        .optional()?;
    Ok(size.unwrap_or(0))
}

/// Take it out again, with the words it was put in with.
///
/// The index knows the length of each document it has. If it has one without a
/// text or the other way round, nobody knows which words are in it, and it is as
/// good as damaged.
pub(crate) fn take_out(db: &Connection, id: i64) -> Result<()> {
    let kept = db
        .prepare_cached("SELECT title, body FROM search_text WHERE id = ?1")?
        .query_row([id], |row| {
            Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?))
        })
        .optional()?;
    let is_indexed: bool = db
        .prepare_cached("SELECT EXISTS (SELECT 1 FROM search_fts_docsize WHERE id = ?1)")?
        .query_row([id], |row| row.get(0))?;
    let Some((title, body)) = kept.filter(|_| is_indexed) else {
        return Err(StoreError::Corrupt);
    };
    // Not one statement that selects the text itself: SQLite would write all
    // that the index has in memory before it, for every single document.
    db.prepare_cached(
        "INSERT INTO search_fts (search_fts, rowid, title, body) VALUES ('delete', ?1, ?2, ?3)",
    )?
    .execute((id, title, body))?;
    db.prepare_cached("DELETE FROM search_text WHERE id = ?1")?
        .execute([id])?;
    Ok(())
}

/// From here on, and until [`take_out_words`], removed documents are only
/// marked.
pub(crate) fn only_mark(db: &Connection) -> Result<()> {
    set(db, "secure-delete", 0)?;
    db.execute("UPDATE search_state SET leftovers = 1", [])?;
    Ok(())
}

pub(crate) fn take_out_words(db: &Connection) -> Result<()> {
    set(db, "secure-delete", 1)
}

fn set(db: &Connection, name: &str, value: i64) -> Result<()> {
    db.prepare_cached("INSERT INTO search_fts (search_fts, rank) VALUES (?1, ?2)")?
        .execute((name, value))?;
    Ok(())
}

/// Write what the index still has in memory. Damage is often noticed only then,
/// and without this that would be during the commit, which would fail.
pub(crate) fn settle(db: &Connection) -> Result<()> {
    Ok(db.execute_batch("SAVEPOINT settled; RELEASE settled")?)
}

/// Note, in the transaction of a purge, that the index has to be cleaned.
pub(crate) fn needs_cleaning(db: &Connection) -> Result<()> {
    db.execute(
        "UPDATE search_state SET leftovers = 0, cleaning =
           CASE WHEN leftovers = 1 OR cleaning = 'begin' THEN 'begin' ELSE 'merge' END",
        [],
    )?;
    Ok(())
}

/// Do some of the cleaning, within the open transaction. True when none is left.
pub(crate) fn clean(db: &Connection, room: Duration) -> Result<bool> {
    let started = Instant::now();
    if is_damaged(db)? {
        empty(db)?;
        return Ok(true);
    }
    if state(db, "cleaning = 'begin'")? {
        // Less than nothing asks for all parts to become one.
        set(db, "merge", -PAGES)?;
        db.execute("UPDATE search_state SET cleaning = 'merge'", [])?;
    }
    while !is_clean(db)? {
        let before = changes(db)?;
        set(db, "merge", PAGES)?;
        // This is how SQLite's documentation tells that there was nothing left.
        if changes(db)? - before < 2 {
            db.execute("UPDATE search_state SET cleaning = 'no'", [])?;
        }
        if started.elapsed() >= room {
            break;
        }
    }
    is_clean(db)
}

fn changes(db: &Connection) -> Result<i64> {
    let mut sql = db.prepare_cached("SELECT total_changes()")?;
    Ok(sql.query_row([], |row| row.get(0))?)
}

/// Give up on the index as it is. From here on it is left alone.
pub(crate) fn give_up(db: &Connection) -> Result<()> {
    db.execute("UPDATE search_state SET damaged = 1", [])?;
    Ok(())
}

/// Throw everything out, words and documents. It works on a damaged index too.
pub(crate) fn empty(db: &Connection) -> Result<()> {
    db.execute(
        "INSERT INTO search_fts (search_fts) VALUES ('delete-all')",
        [],
    )?;
    db.execute("DELETE FROM search_text", [])?;
    db.execute("DELETE FROM search_doc", [])?;
    take_out_words(db)?;
    db.execute(
        "UPDATE search_state SET leftovers = 0, cleaning = 'no', damaged = 0",
        [],
    )?;
    Ok(())
}

/// Run `work` in a transaction of its own. The store's commands have more to
/// do; this is for the index alone.
pub(crate) fn alone<T>(db: &Connection, work: impl FnOnce(&Connection) -> Result<T>) -> Result<T> {
    let transaction = db.unchecked_transaction()?;
    let done = work(&transaction)?;
    transaction.commit()?;
    Ok(done)
}

/// One step of the cleaning after a purge, for when no command is under way.
/// True when none is left. An index that turns out to be damaged is emptied
/// instead, and `damaged` is called.
pub(crate) fn clean_alone(db: &Connection, room: Duration, damaged: impl FnOnce()) -> Result<bool> {
    match alone(db, |db| clean(db, room)) {
        // If it was known to be damaged, then emptying it failed.
        Err(StoreError::Corrupt) if !is_damaged(db)? => {
            alone(db, give_up)?;
            damaged();
            Ok(false)
        }
        done => done,
    }
}
