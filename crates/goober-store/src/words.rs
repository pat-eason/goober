//! Getting words out of the search index for good.
//!
//! What [`put_in`] puts into the index it also keeps in `search_text`, and
//! [`take_out`] goes by that. So the words that are taken out are always those
//! that were put in. The schema refuses to lose a text whose words are still
//! there.
//!
//! **Taking out much.** SQLite takes the words of a document out of every page
//! they are in. That is quick for one message and would keep everybody waiting
//! for thousands of files. So when a command removes more than [`AT_ONCE`], only
//! the documents go. Nothing finds them any more, and `search_gone` lists them.
//! [`clean`] takes their words out later, a few documents at a time, with
//! everybody else's commands in between.
//!
//! **Merges.** SQLite merges parts of the index by itself, a few pages with each
//! write. While such a merge is half done, the parts it reads from keep a few
//! beginnings of words that have moved on to the new part, and taking the words
//! out does not reach those. They go when the merge is done, so a purge sees to
//! that as well.
//!
//! Marking many documents as removed and then merging everything would be
//! quicker, and is wrong. The marks have the words in them, and SQLite removes
//! marks only when it knows that it writes the oldest part. After some merges it
//! does not know that any more.
//!
//! What is left to do is in the database, so a crash only interrupts it.

use std::time::{Duration, Instant};

use rusqlite::Connection;

use crate::error::{Result, StoreError};

/// The version of the database since which all of this is there.
pub(crate) const SINCE: i64 = 3;

/// How much text, in bytes, a command takes out of the index itself. One long
/// message fits.
pub(crate) const AT_ONCE: i64 = 5_000;

/// How long one step of [`clean`] may go on starting more work. Everybody else
/// waits for a step.
pub(crate) const STEP: Duration = Duration::from_millis(5);

/// How long whoever purged something waits for the last step. Then the answer is
/// that it is not finished, and the steps go on.
pub(crate) const WAIT: Duration = Duration::from_secs(10);

/// How much text is taken out before the clock is looked at again. More at a time
/// writes fewer pages in all and keeps everybody waiting much longer.
const BYTES: i64 = 500;

/// How many pages SQLite merges before the clock is looked at again.
const PAGES: i64 = 32;

/// Whether the index is damaged and waits to be emptied.
pub(crate) fn is_damaged(db: &Connection) -> Result<bool> {
    ask(db, "SELECT damaged FROM search_state")
}

/// Whether documents are gone whose words are still there.
pub(crate) fn has_gone(db: &Connection) -> Result<bool> {
    ask(db, "SELECT EXISTS (SELECT 1 FROM search_gone)")
}

/// Whether nothing that was removed before the last purge is left in the index.
pub(crate) fn is_clean(db: &Connection) -> Result<bool> {
    Ok(!ask(db, "SELECT merging FROM search_state")? && !has_gone(db)?)
}

fn ask(db: &Connection, sql: &str) -> Result<bool> {
    Ok(db.prepare_cached(sql)?.query_row([], |row| row.get(0))?)
}

/// A number for a new document. Not one whose words are still in the index.
pub(crate) fn next_number(db: &Connection) -> Result<i64> {
    let sql = "SELECT max(coalesce((SELECT max(id) FROM search_doc), 0),
                          coalesce((SELECT max(id) FROM search_text), 0)) + 1";
    Ok(db.prepare_cached(sql)?.query_row([], |row| row.get(0))?)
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

/// How much text it has in the index, in bytes. None when it is not in it.
///
/// The index knows the length of each document it has. If it has one without a
/// text or the other way round, nobody knows which words are in it, and it is as
/// good as damaged.
pub(crate) fn size(db: &Connection, id: i64) -> Result<Option<i64>> {
    let (size, is_indexed): (Option<i64>, bool) = db
        .prepare_cached(
            "SELECT (SELECT octet_length(title) + octet_length(body) FROM search_text WHERE id = ?1),
               EXISTS (SELECT 1 FROM search_fts_docsize WHERE id = ?1)",
        )?
        .query_row([id], |row| Ok((row.get(0)?, row.get(1)?)))?;
    match size.is_some() == is_indexed {
        true => Ok(size),
        false => Err(StoreError::Corrupt),
    }
}

/// Take it out again, with the words it was put in with.
pub(crate) fn take_out(db: &Connection, id: i64) -> Result<()> {
    if size(db, id)?.is_none() {
        return Ok(());
    }
    let (title, body): (String, String) = db
        .prepare_cached("SELECT title, body FROM search_text WHERE id = ?1")?
        .query_row([id], |row| Ok((row.get(0)?, row.get(1)?)))?;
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

/// Write what the index still has in memory. Damage is often noticed only then,
/// and without this that would be during the commit, which would fail.
pub(crate) fn settle(db: &Connection) -> Result<()> {
    Ok(db.execute_batch("SAVEPOINT settled; RELEASE settled")?)
}

/// Note, in the transaction of a purge, that merges have to come to an end.
pub(crate) fn finish_merges(db: &Connection) -> Result<()> {
    db.execute("UPDATE search_state SET merging = 1", [])?;
    Ok(())
}

/// Do some of the cleaning, within the open transaction. True when none is left.
pub(crate) fn clean(db: &Connection, room: Duration) -> Result<bool> {
    let started = Instant::now();
    if is_damaged(db)? {
        empty(db)?;
        return Ok(true);
    }
    while !is_clean(db)? {
        if has_gone(db)? {
            take_out_some(db)?;
        } else {
            let before = changes(db)?;
            db.prepare_cached("INSERT INTO search_fts (search_fts, rank) VALUES ('merge', ?1)")?
                .execute([PAGES])?;
            // This is how SQLite's documentation tells that nothing was left.
            if changes(db)? - before < 2 {
                db.execute("UPDATE search_state SET merging = 0", [])?;
            }
        }
        if started.elapsed() >= room {
            break;
        }
    }
    is_clean(db)
}

/// Take out the words of some documents that are gone, in the order of their
/// numbers, so that the index is written once.
fn take_out_some(db: &Connection) -> Result<()> {
    let gone: Vec<i64> = db
        .prepare_cached("SELECT id FROM search_gone ORDER BY id LIMIT 50")?
        .query_map([], |row| row.get(0))?
        .collect::<rusqlite::Result<_>>()?;
    let (mut done, mut bytes) = (Vec::new(), 0);
    for id in gone {
        bytes += size(db, id)?.unwrap_or(0);
        take_out(db, id)?;
        done.push(id);
        if bytes >= BYTES {
            break;
        }
    }
    settle(db)?;
    for id in done {
        db.prepare_cached("DELETE FROM search_gone WHERE id = ?1")?
            .execute([id])?;
    }
    Ok(())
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

/// Throw all words out, and all documents but those of files, which nothing else
/// in the database knows. It works on a damaged index too.
pub(crate) fn empty(db: &Connection) -> Result<()> {
    for sql in [
        "INSERT INTO search_fts (search_fts) VALUES ('delete-all')",
        "DELETE FROM search_text",
        "DELETE FROM search_gone",
        "DELETE FROM search_doc WHERE kind <> 'file'",
        "UPDATE search_state SET merging = 0, damaged = 0",
    ] {
        db.execute(sql, [])?;
    }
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

/// One step of the cleaning, for when no command is under way. True when none is
/// left. An index that turns out to be damaged is emptied instead, and `damaged`
/// is called.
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
