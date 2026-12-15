//! One command: its text, its events and the rows they change, in one
//! transaction.

use std::collections::{BTreeMap, BTreeSet};

use rusqlite::{Connection, Params, Row};
use serde_json::json;

use crate::connection::Guard;
use crate::error::{Result, StoreError};
use crate::event::{Actor, ContentId, ContentKind, Id, NewEvent, PAYLOAD_VERSION, Value, now_ms};
use crate::projection::{At, Catalog, Change, PURGED, PURGED_IDS, apply, body, forget};
use crate::readers;

/// Told about the rows each command changed, inside its transaction. The
/// search index is kept up to date this way.
///
/// A search document that a purge removed is reported as a change to
/// `search_doc`, so that what remains of it can be indexed again.
pub trait Sink: Send {
    fn changed(&mut self, tx: &mut WriteTx<'_>, changes: &[Change]) -> Result<()>;
}

/// A command in progress. Everything it does is kept, or nothing is.
pub struct WriteTx<'a> {
    db: &'a Connection,
    guard: &'a Guard,
    catalog: &'a Catalog,
    /// Text that no event has referred to yet.
    staged: Vec<(ContentId, ContentKind, String)>,
    changes: Vec<Change>,
    pub(crate) last_seq: i64,
    pub(crate) purged: bool,
}

impl<'a> WriteTx<'a> {
    pub(crate) fn new(db: &'a Connection, guard: &'a Guard, catalog: &'a Catalog) -> Self {
        Self {
            db,
            guard,
            catalog,
            staged: Vec::new(),
            changes: Vec::new(),
            last_seq: 0,
            purged: false,
        }
    }

    /// Put a piece of text aside and get its id. It is stored with the first
    /// event that refers to it, and cannot be read before that. A command that
    /// leaves text without an event fails, because nothing could ever find
    /// that text to purge it.
    pub fn text(&mut self, kind: ContentKind, text: impl Into<String>) -> ContentId {
        let id = ContentId(Id::new());
        self.staged.push((id.clone(), kind, text.into()));
        id
    }

    /// Append an event and apply the rows it describes. Returns its number.
    pub fn append(&mut self, event: NewEvent) -> Result<i64> {
        if event.kind == PURGED {
            return Err(StoreError::invalid("use purge"));
        }
        self.append_any(event)
    }

    fn append_any(&mut self, event: NewEvent) -> Result<i64> {
        let payload = event.payload()?;
        let ts = now_ms();
        self.db
            .prepare_cached(
                "INSERT INTO events (id, ts, actor, kind, entity_type, entity_id, payload, v)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)",
            )?
            .execute((
                Id::new().as_str(),
                ts,
                event.actor.as_str(),
                event.kind,
                event.entity_type,
                &event.entity_id,
                &payload,
                PAYLOAD_VERSION,
            ))?;
        let seq = self.db.last_insert_rowid();
        let staged = std::mem::take(&mut self.staged);
        for (id, kind, text) in staged {
            if !payload.contains(id.as_str()) {
                self.staged.push((id, kind, text));
                continue;
            }
            self.db
                .prepare_cached(
                    "INSERT INTO content (id, kind, body, created_seq) VALUES (?1, ?2, ?3, ?4)",
                )?
                .execute((id.as_str(), kind.0, text, seq))?;
        }
        let at = At {
            seq,
            ts,
            replay: false,
        };
        self.changes
            .extend(apply(self.db, self.catalog, at, &payload)?);
        self.last_seq = seq;
        Ok(seq)
    }

    /// Delete text for good. Returns how many of the ids still had text.
    ///
    /// In this transaction the text, every copy of it and its entries in the
    /// search index become unreachable. Once the command is committed the
    /// store also removes what is left of it in its files; see
    /// [`PurgeOutcome`](crate::PurgeOutcome) for whether that was possible.
    ///
    /// That second part is done even when no id had text left, or none was
    /// given: the files can still hold words of documents that were taken out
    /// of the search index, such as the paths of a workspace that went away.
    pub fn purge<'i>(
        &mut self,
        actor: Actor,
        ids: impl IntoIterator<Item = &'i ContentId>,
    ) -> Result<usize> {
        self.purged = true;
        let mut present = BTreeSet::new();
        for id in ids {
            if body(self.db, id.as_str())?.is_some() {
                present.insert(id.clone());
            }
        }
        let Some(first) = present.first() else {
            // Without any event there is no text and no index either.
            if let Some(seq) = self.newest_event()? {
                self.clean_files_after(seq)?;
            }
            return Ok(0);
        };
        let event = NewEvent::new(actor, PURGED, "content", &first.0)
            .data(PURGED_IDS, Value::content_ids(&present));
        let seq = self.append_any(event)?;

        let list: Vec<String> = present.iter().map(ContentId::to_string).collect();
        let ids = json!(list).to_string();
        forget(self.db, self.catalog, &ids)?;
        self.remove_docs(
            "title_content_id IN (SELECT value FROM json_each(?1))
             OR body_content_id IN (SELECT value FROM json_each(?1))",
            [&ids],
        )?;
        let deleted = self.guard.while_purging(&list, || {
            self.db.execute(
                "DELETE FROM content WHERE id IN (SELECT value FROM json_each(?1))",
                [&ids],
            )
        })?;
        if deleted != present.len() {
            return Err(StoreError::invalid("a purge missed text"));
        }
        self.clean_files_after(seq)?;
        Ok(deleted)
    }

    /// Note, in this transaction, that the files have to be cleaned after it.
    fn clean_files_after(&self, seq: i64) -> Result<()> {
        // An earlier purge that has not finished may have noted the same event.
        self.db.execute(
            "INSERT INTO purge_pending (seq) VALUES (?1) ON CONFLICT DO NOTHING",
            [seq],
        )?;
        Ok(())
    }

    fn newest_event(&self) -> Result<Option<i64>> {
        Ok(self
            .db
            .query_row("SELECT max(seq) FROM events", [], |row| row.get(0))?)
    }

    /// Run a query. It sees what this command has written so far, and can only
    /// read: rows change through events.
    pub fn query<T>(
        &self,
        sql: &str,
        params: impl Params,
        map: impl FnMut(&Row<'_>) -> rusqlite::Result<T>,
    ) -> Result<Vec<T>> {
        readers::query(self.db, self.guard, sql, params, map)
    }

    /// The text with this id, or None when it was purged.
    pub fn content(&self, id: &ContentId) -> Result<Option<String>> {
        body(self.db, id.as_str())
    }

    /// Put a document into the search index, replacing the one with the same
    /// kind and id.
    pub fn index(&mut self, doc: &SearchDoc<'_>) -> Result<()> {
        // Text without its id could not be found again by a purge.
        let unowned = (!doc.title.is_empty() && doc.title_content_id.is_none())
            || (!doc.body.is_empty() && doc.body_content_id.is_none());
        if unowned && doc.kind != SearchDoc::FILE {
            return Err(StoreError::invalid("indexed text needs its content id"));
        }
        if doc.kind == SearchDoc::FILE {
            let path = doc
                .scope_id
                .and_then(|scope| doc.ref_id.strip_prefix(scope)?.strip_prefix('/'));
            if path.is_none_or(str::is_empty) {
                return Err(StoreError::invalid(
                    "a file's ref_id is its workspace's id (its scope_id), a slash and its path",
                ));
            }
        }
        // A purge cleans the index on behalf of an event, so there has to be
        // one before there are words to clean.
        let newest = self
            .newest_event()?
            .ok_or_else(|| StoreError::invalid("nothing to index before the first event"))?;
        self.unindex(doc.kind, doc.ref_id)?;
        self.db
            .prepare_cached(
                "INSERT INTO search_doc
                   (kind, ref_id, scope_id, title_content_id, body_content_id, updated_seq)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
            )?
            .execute((
                doc.kind,
                doc.ref_id,
                doc.scope_id,
                doc.title_content_id.map(ContentId::as_str),
                doc.body_content_id.map(ContentId::as_str),
                newest,
            ))?;
        let rowid = self.db.last_insert_rowid();
        self.db
            .prepare_cached("INSERT INTO search_fts (rowid, title, body) VALUES (?1, ?2, ?3)")?
            .execute((rowid, doc.title, doc.body))?;
        Ok(())
    }

    /// Take a document out of the search index. Its words can stay in the
    /// index's file until the next purge.
    pub fn unindex(&mut self, kind: &str, ref_id: &str) -> Result<()> {
        self.remove_docs("kind = ?1 AND ref_id = ?2", [kind, ref_id])
            .map(drop)
    }

    /// Take every document of one kind in one scope out of the search index.
    pub fn unindex_scope(&mut self, kind: &str, scope_id: &str) -> Result<()> {
        self.remove_docs("scope_id = ?2 AND kind = ?1", [kind, scope_id])
            .map(drop)
    }

    fn remove_docs(&mut self, filter: &str, params: impl Params) -> Result<()> {
        let docs: Vec<(i64, String, String)> = self
            .db
            .prepare_cached(&format!(
                "SELECT id, kind, ref_id FROM search_doc WHERE {filter}"
            ))?
            .query_map(params, |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)))?
            .collect::<rusqlite::Result<_>>()?;
        for (id, kind, ref_id) in docs {
            self.db
                .prepare_cached("DELETE FROM search_fts WHERE rowid = ?1")?
                .execute([id])?;
            self.db
                .prepare_cached("DELETE FROM search_doc WHERE id = ?1")?
                .execute([id])?;
            self.changes.push(Change {
                table: "search_doc".to_owned(),
                key: BTreeMap::from([
                    ("kind".to_owned(), json!(kind)),
                    ("ref_id".to_owned(), json!(ref_id)),
                ]),
            });
        }
        Ok(())
    }

    /// The last steps before the commit.
    pub(crate) fn finish(&mut self, sinks: &mut [Box<dyn Sink>]) -> Result<()> {
        let changes = std::mem::take(&mut self.changes);
        for sink in sinks {
            sink.changed(self, &changes)?;
        }
        if !self.staged.is_empty() {
            return Err(StoreError::invalid("text that no event refers to"));
        }
        if self.purged {
            self.clean_indexes()?;
        }
        Ok(())
    }

    /// Deleting a document only marks it: its words stay in the index until
    /// the index's parts are merged. Merging all of them is the one operation
    /// that leaves nothing behind. It does nothing when nothing was deleted;
    /// otherwise it rewrites the index, which takes longer the larger it is.
    fn clean_indexes(&self) -> Result<()> {
        self.db.execute(
            "INSERT INTO search_fts (search_fts) VALUES ('optimize')",
            [],
        )?;
        // Goober never runs ANALYZE, but if someone did, this table holds
        // samples of indexed values, paths among them.
        let sampled: bool = self.db.query_row(
            "SELECT EXISTS (SELECT 1 FROM sqlite_schema WHERE name = 'sqlite_stat4')",
            [],
            |row| row.get(0),
        )?;
        if sampled {
            self.db.execute("DELETE FROM sqlite_stat4", [])?;
        }
        Ok(())
    }
}

/// What to put into the search index. The index keeps no copy of the text.
#[derive(Debug, Clone, Copy)]
pub struct SearchDoc<'a> {
    pub kind: &'a str,
    /// The id of what it describes. A file's ref_id is its workspace's id, a
    /// slash and its path, and its `scope_id` is the workspace's id. The same
    /// path in two workspaces is two documents.
    pub ref_id: &'a str,
    /// Where it belongs, for narrowing a search and for removing many at once.
    pub scope_id: Option<&'a str>,
    /// The content row that `title` came from.
    pub title_content_id: Option<&'a ContentId>,
    pub title: &'a str,
    /// The content row that `body` came from.
    pub body_content_id: Option<&'a ContentId>,
    pub body: &'a str,
}

impl SearchDoc<'_> {
    /// The one kind whose text has no content row: the path of a file in a
    /// workspace. Whoever indexes files removes them with
    /// [`WriteTx::unindex_scope`] when the workspace goes.
    pub const FILE: &'static str = "file";
}
