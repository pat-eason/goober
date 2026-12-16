//! Making the index again from what is in the projections.
//!
//! It is done in many small transactions while everything else goes on. Each of
//! them takes a few rows, reads their texts and writes their documents, so at no
//! moment is there a document in the index that the projections do not have. A
//! purge in the middle finds every document it has to find, and a text that it
//! deleted cannot come back, because nothing is carried from one transaction to
//! the next but the id of the last row.
//!
//! When the index may have lost something, only what is missing or wrong is
//! written, and everything else is found all the time. When somebody asks for a
//! new one, when this build makes other words out of a text, or when the index is
//! damaged, it is emptied first. What is searched meanwhile finds what has been
//! written so far, the newest first. Taking each document out and putting it in
//! again would find all of them, but takes many times as long.
//!
//! The log says when a rebuild began and when it was done. If the last thing it
//! says is that one began, the engine died, and the next start begins again.

use std::time::{Duration, Instant};

use goober_store::{Actor, NewEvent, SearchDoc, Store, StoreError, WriteTx};

use crate::Rows;
use crate::docs::{SOURCES, Source, refresh};
use crate::files;

/// How much text one transaction may take, in bytes. Others wait until its words
/// are written. With less, many more pages are written in all: each transaction
/// writes the same few again.
const ROOM: usize = 24_000;

/// How long it may go on looking at documents when there is nothing to write.
const TIME: Duration = Duration::from_millis(10);

/// Whether a transaction that began at that moment has done its part.
pub(crate) fn is_full(tx: &WriteTx<'_>, started: Instant) -> bool {
    tx.to_be_indexed() >= ROOM || started.elapsed() > TIME
}

/// How many rows are looked up at once. [`is_full`] can end a step earlier.
const ROWS: i64 = 256;

/// Counted up when the same text gives other words than before. An index from
/// an earlier version is then made again at the next start.
const VERSION: i64 = 1;

/// The events, and what they are about.
const STARTED: &str = "search.rebuild_started";
const DONE: &str = "search.rebuilt";
const ENTITY: &str = "search_index";

/// Why the index is made again.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Reason {
    /// Somebody asked for it.
    Requested,
    /// This build makes other words out of the same text.
    OtherVersion,
    /// The database was changed by a migration.
    Migrated,
    /// The index does not have the documents it should.
    Differs,
    /// The index cannot be read or written. It is emptied first.
    Damaged,
}

impl Reason {
    const ALL: [Self; 5] = [
        Self::Requested,
        Self::OtherVersion,
        Self::Migrated,
        Self::Differs,
        Self::Damaged,
    ];

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Requested => "requested",
            Self::OtherVersion => "other_version",
            Self::Migrated => "migrated",
            Self::Differs => "differs",
            Self::Damaged => "damaged",
        }
    }

    /// Whether what is in the index is of no use any more.
    fn from_nothing(self) -> bool {
        match self {
            Self::Requested | Self::OtherVersion | Self::Damaged => true,
            Self::Migrated | Self::Differs => false,
        }
    }
}

/// Whether the index has to be made again, for the engine to ask at its start.
///
/// The numbers of documents are compared kind by kind, each in a read of its
/// own, so that none of them takes long.
pub fn needed(store: &Store) -> Result<Option<Reason>, StoreError> {
    if store.read(|r| is_damaged(r))? {
        return Ok(Some(Reason::Damaged));
    }
    let (last, events, newest) = store.read(|r| {
        let last = r.one(
            "SELECT kind, json_extract(payload, '$.data.version'),
               json_extract(payload, '$.data.reason')
             FROM events
             WHERE entity_type = ?1 AND entity_id = ?1 ORDER BY seq DESC LIMIT 1",
            [ENTITY],
            |row| {
                Ok((
                    row.get::<_, String>(0)?,
                    row.get::<_, i64>(1)?,
                    row.get::<_, Option<String>>(2)?,
                ))
            },
        )?;
        let events = r.one("SELECT 1 FROM events LIMIT 1", [], |_| Ok(()))?;
        let newest = r.one("SELECT max(version) FROM schema_version", [], |row| {
            row.get::<_, i64>(0)
        })?;
        Ok::<_, StoreError>((last, events.is_some(), newest.unwrap_or(0)))
    })?;
    if !events {
        // Nothing was ever said, and nothing can be indexed yet either.
        return Ok(None);
    }
    // An index that was never made again has been followed from the first event
    // on, by version 1.
    let version = last.as_ref().map_or(1, |(_, version, _)| *version);
    if version != VERSION {
        return Ok(Some(Reason::OtherVersion));
    }
    if let Some((kind, _, reason)) = last
        && kind == STARTED
    {
        // It was not finished, so the reason for it still stands.
        let reason = Reason::ALL
            .into_iter()
            .find(|it| Some(it.as_str()) == reason.as_deref());
        return Ok(Some(reason.unwrap_or(Reason::OtherVersion)));
    }
    let from = store.opened().from_version;
    if from > 0 && from < newest {
        return Ok(Some(Reason::Migrated));
    }
    for source in SOURCES.iter() {
        let (expected, found) = store.read(|r| source.count(r))?;
        if expected != found {
            return Ok(Some(Reason::Differs));
        }
    }
    // Words that belong to nothing, or the other way round. Nobody knows which
    // words those are, so the store cannot put it right document by document.
    let [documents, texts, with_words] = store.read(|r| counts(r))?;
    let matches = documents == texts && documents == with_words;
    Ok((!matches).then_some(Reason::Damaged))
}

/// Whether the store has given up on the index. Nothing is in it, as far as
/// anybody can tell, until it has been made again.
pub(crate) fn is_damaged(db: &impl Rows) -> Result<bool, StoreError> {
    let damaged = db.one("SELECT damaged FROM search_state", [], |row| row.get(0))?;
    Ok(damaged.unwrap_or(false))
}

/// How many documents there are, with those whose words are still to be taken
/// out, how many have a text, and how many have words.
fn counts(db: &impl Rows) -> Result<[i64; 3], StoreError> {
    let counts = db.one(
        "SELECT (SELECT count(*) FROM search_doc) + (SELECT count(*) FROM search_gone),
           (SELECT count(*) FROM search_text), (SELECT count(*) FROM search_fts_docsize)",
        [],
        |row| Ok([row.get(0)?, row.get(1)?, row.get(2)?]),
    )?;
    Ok(counts.unwrap_or_default())
}

/// What is left to do.
#[derive(Debug, Clone, PartialEq, Eq)]
enum Stage {
    /// Write the document of every row of a table, the newest first. It is the
    /// `at`-th of [`SOURCES`], and the rows from this id on are done.
    Rows {
        at: usize,
        before: String,
    },
    /// Look at the documents that were there before and have not been written
    /// since: those of files, and those of rows that are not there any more.
    Old {
        after: i64,
    },
    /// Say that it is done.
    Last,
    Nothing,
}

impl Stage {
    fn of_table(at: usize) -> Self {
        Self::Rows {
            at,
            // After every id, which are made of digits and capital letters.
            before: "~".to_owned(),
        }
    }
}

/// The next rows of a table.
fn rows_before(table: &str) -> String {
    format!("SELECT id FROM {table} WHERE id < ?1 ORDER BY id DESC LIMIT {ROWS}")
}

/// A rebuild that is under way. Only one at a time.
pub struct Rebuild {
    stage: Stage,
    /// The event that says so. Documents written since are of a later one.
    begun: i64,
}

impl Rebuild {
    /// Write down that it begins, and empty the index if that has to be.
    pub fn begin(store: &Store, actor: Actor, reason: Reason) -> Result<Self, StoreError> {
        let begun = store.write(move |tx| {
            tx.append(
                NewEvent::new(actor, STARTED, ENTITY, ENTITY)
                    .data("version", VERSION)
                    .data("reason", reason.as_str()),
            )
        })?;
        // After the event, so that after a crash in between it begins again.
        if reason.from_nothing() {
            store.empty_index()?;
        }
        Ok(Self {
            stage: Stage::of_table(0),
            begun: begun.value,
        })
    }

    pub fn is_done(&self) -> bool {
        self.stage == Stage::Nothing
    }

    /// Do a little of it, in one transaction. After an error the same step can
    /// be tried again, except after [`StoreError::Corrupt`]: then the index is
    /// damaged, and everything has to begin again with [`Reason::Damaged`].
    ///
    /// Returns how long to leave the store to others before the next one. They
    /// do not have to wait for the steps to come to an end either way, but
    /// somebody who writes one thing after the other would wait for a step each
    /// time.
    pub fn step(&mut self, store: &Store) -> Result<Duration, StoreError> {
        let started = Instant::now();
        let (stage, begun) = (self.stage.clone(), self.begun);
        let next = store.write(move |tx| {
            if stage == Stage::Last {
                return last(tx).map(Some);
            }
            tx.indexing(|tx| step(tx, stage, begun))
        })?;
        // Only here, so that the store remembers that the index is damaged.
        self.stage = next.value.ok_or(StoreError::Corrupt)?;
        Ok(started.elapsed() / 4)
    }

    /// Do all that is left without a pause.
    pub fn finish(mut self, store: &Store) -> Result<(), StoreError> {
        while !self.is_done() {
            self.step(store)?;
        }
        Ok(())
    }
}

fn step(tx: &mut WriteTx<'_>, stage: Stage, begun: i64) -> Result<Stage, StoreError> {
    let started = Instant::now();
    match stage {
        Stage::Rows { at, before } => {
            let Some(source) = SOURCES.get(at) else {
                return Ok(Stage::Old { after: 0 });
            };
            let ids = tx.rows(&rows_before(source.table), [before], |row| {
                row.get::<_, String>(0)
            })?;
            for id in &ids {
                refresh(tx, source, id)?;
                if is_full(tx, started) {
                    let before = id.clone();
                    return Ok(Stage::Rows { at, before });
                }
            }
            Ok(match ids.into_iter().next_back() {
                Some(before) => Stage::Rows { at, before },
                None => Stage::of_table(at + 1),
            })
        }
        Stage::Old { after } => {
            let docs = tx.rows(
                &format!(
                    "SELECT id, kind, ref_id, scope_id,
                       EXISTS (SELECT 1 FROM search_fts_docsize WHERE id = d.id)
                     FROM search_doc AS d
                     WHERE id > ?1 AND updated_seq < ?2 ORDER BY id LIMIT {ROWS}"
                ),
                [after, begun],
                |row| {
                    Ok(Old {
                        number: row.get(0)?,
                        kind: row.get(1)?,
                        ref_id: row.get(2)?,
                        scope: row.get(3)?,
                        has_words: row.get(4)?,
                    })
                },
            )?;
            let mut after = after;
            for doc in &docs {
                look_at(tx, doc)?;
                after = doc.number;
                if is_full(tx, started) {
                    return Ok(Stage::Old { after });
                }
            }
            Ok(match docs.is_empty() {
                true => Stage::Last,
                false => Stage::Old { after },
            })
        }
        Stage::Last | Stage::Nothing => Ok(stage),
    }
}

fn last(tx: &mut WriteTx<'_>) -> Result<Stage, StoreError> {
    let documents = tx.one("SELECT count(*) FROM search_doc", [], |row| {
        row.get::<_, i64>(0)
    })?;
    let documents = documents.unwrap_or(0);
    tx.append(
        NewEvent::new(Actor::System, DONE, ENTITY, ENTITY)
            .data("version", VERSION)
            .data("documents", documents),
    )?;
    Ok(Stage::Nothing)
}

/// A document that was there before the rebuild began.
struct Old {
    number: i64,
    kind: String,
    ref_id: String,
    scope: Option<String>,
    has_words: bool,
}

/// Keep it, write it again, or take it out.
fn look_at(tx: &mut WriteTx<'_>, doc: &Old) -> Result<(), StoreError> {
    if let Some(source) = Source::of_kind(&doc.kind) {
        return refresh(tx, source, &doc.ref_id);
    }
    let tree = doc.scope.as_deref().unwrap_or_default();
    match files::path_in(&doc.ref_id, tree) {
        Some(path) if doc.kind == SearchDoc::FILE && files::is_kept(tx, tree)? => {
            if !doc.has_words {
                files::index(tx, tree, path)?;
            }
            Ok(())
        }
        _ => tx.unindex(&doc.kind, &doc.ref_id),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A step begins where the one before ended. If it had to look through all
    /// the rows that are done, the last steps would take the longest, and
    /// everybody waits for each.
    #[test]
    fn a_step_does_not_look_at_rows_that_are_done() {
        let dir = tempfile::Builder::new()
            .prefix("goober.")
            .tempdir_in("/tmp")
            .expect("a temporary directory");
        let store = Store::open(dir.path()).expect("opens");
        for source in SOURCES.iter() {
            let sql = format!("EXPLAIN QUERY PLAN {}", rows_before(source.table));
            let plan = store.read(|r| r.query(&sql, ["~"], |row| row.get::<_, String>(3)));
            let plan = plan.expect("explains").join("; ");
            assert!(plan.contains("(id<?)"), "{}: {plan}", source.table);
        }
    }
}
