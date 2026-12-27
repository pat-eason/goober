//! Which document a row of a projection has.
//!
//! [`refresh`] makes one document what it should be at this moment. The sink and
//! the rebuild both go through it and it looks at nothing but the projections,
//! which is why the two give the same index.

use std::sync::LazyLock;

use goober_protocol::search::SearchKind;
use goober_store::{ContentId, SearchDoc, StoreError, WriteTx};

use crate::Rows;
use crate::catalog::{MESSAGE_CHARS, MESSAGE_KINDS, SESSION_KINDS, found};
use crate::spread::Spread;

/// A table whose rows can be found.
pub(crate) struct Source {
    pub kind: SearchKind,
    pub table: &'static str,
    /// Selects each row that can have a document, as `id`, the `scope` it is
    /// in, and the ids of its `title` and `body` where there is such a text.
    documents: String,
}

/// Without files, which are in no table.
pub(crate) static SOURCES: LazyLock<[Source; 7]> = LazyLock::new(|| {
    let sessions = found(SESSION_KINDS);
    let messages = found(MESSAGE_KINDS);
    // A name and something more. Joined to the texts, because a column keeps
    // the id of a text that was purged.
    let named = |kind, table, scope: &str, body: &str| Source {
        kind,
        table,
        documents: format!(
            "SELECT o.id AS id, {scope} AS scope, t.id AS title, b.id AS body
             FROM {table} AS o LEFT JOIN content AS t ON t.id = o.name_content_id
               LEFT JOIN content AS b ON b.id = o.{body}"
        ),
    };
    [
        named(SearchKind::Agent, "agent", "NULL", "handle_content_id"),
        named(SearchKind::Channel, "channel", "o.id", "purpose_content_id"),
        named(SearchKind::Project, "project", "o.id", "purpose_content_id"),
        Source {
            kind: SearchKind::Session,
            table: "session",
            documents: format!(
                "SELECT s.id AS id, s.project_id AS scope, t.id AS title, NULL AS body
                 FROM session AS s JOIN content AS t ON t.id = s.title_content_id
                 WHERE s.kind IN ({sessions})"
            ),
        },
        Source {
            kind: SearchKind::Thread,
            table: "thread",
            documents: format!(
                "SELECT h.id AS id, s.project_id AS scope, t.id AS title, NULL AS body
                 FROM thread AS h JOIN session AS s ON s.id = h.session_id
                   JOIN content AS t ON t.id = h.title_content_id
                 WHERE s.kind IN ({sessions})"
            ),
        },
        Source {
            kind: SearchKind::Message,
            table: "message",
            documents: format!(
                "SELECT m.id AS id, s.project_id AS scope, NULL AS title, b.id AS body
                 FROM message AS m JOIN session AS s ON s.id = m.session_id
                   JOIN content AS b ON b.id = m.body_content_id
                 WHERE m.kind IN ({messages}) AND s.kind IN ({sessions})"
            ),
        },
        Source {
            // The newest version and no other. All of its text, because it has
            // an end that is not far.
            kind: SearchKind::PlanDocument,
            table: "plan_document",
            documents: "SELECT d.id AS id, d.project_id AS scope, t.id AS title, b.id AS body
                 FROM plan_document AS d
                   JOIN plan_document_version AS v
                     ON v.document_id = d.id AND v.version = d.current_version
                   LEFT JOIN content AS t ON t.id = v.title_content_id
                   LEFT JOIN content AS b ON b.id = v.body_content_id
                 WHERE d.state <> 'purged'"
                .to_owned(),
        },
    ]
});

impl Source {
    pub(crate) fn of_table(table: &str) -> Option<&'static Self> {
        SOURCES.iter().find(|source| source.table == table)
    }

    pub(crate) fn of_kind(kind: &str) -> Option<&'static Self> {
        SOURCES.iter().find(|source| source.kind.as_str() == kind)
    }

    /// How many documents there should be, and how many there are.
    pub(crate) fn count(&self, db: &impl Rows) -> Result<(i64, i64), StoreError> {
        let sql = format!(
            "SELECT
               (SELECT count(*) FROM ({}) WHERE title IS NOT NULL OR body IS NOT NULL),
               (SELECT count(*) FROM search_doc WHERE kind = ?1)",
            self.documents
        );
        let counts = db.one(&sql, [self.kind.as_str()], |row| {
            Ok((row.get(0)?, row.get(1)?))
        })?;
        Ok(counts.unwrap_or_default())
    }

    /// What the row with this id can be found by. None when there is no such
    /// row, or nothing of it can be.
    fn wanted(&self, db: &impl Rows, id: &str) -> Result<Option<Wanted>, StoreError> {
        let sql = format!(
            "SELECT scope, title, body FROM ({}) WHERE id = ?1",
            self.documents
        );
        let wanted = db.one(&sql, [id], Wanted::read)?;
        Ok(wanted.filter(|it| it.title.is_some() || it.body.is_some()))
    }
}

/// A document, by the ids of its texts. A text never changes under its id, so
/// two documents with the same ids have the same words.
#[derive(Debug, PartialEq, Eq)]
struct Wanted {
    scope: Option<String>,
    title: Option<String>,
    body: Option<String>,
}

impl Wanted {
    fn read(row: &goober_store::Row<'_>) -> rusqlite::Result<Self> {
        Ok(Self {
            scope: row.get(0)?,
            title: row.get(1)?,
            body: row.get(2)?,
        })
    }
}

/// Make the document of one row what it should be. Nothing is written if it is
/// that already and has its words: a row changes far more often than its texts.
pub(crate) fn refresh(tx: &mut WriteTx<'_>, source: &Source, id: &str) -> Result<(), StoreError> {
    let kind = source.kind.as_str();
    let Some(wanted) = source.wanted(tx, id)? else {
        return tx.unindex(kind, id);
    };
    let now = tx.one(
        "SELECT scope_id, title_content_id, body_content_id FROM search_doc AS d
         WHERE kind = ?1 AND ref_id = ?2
           AND EXISTS (SELECT 1 FROM search_fts_docsize WHERE id = d.id)",
        [kind, id],
        Wanted::read,
    )?;
    if now.as_ref() == Some(&wanted) {
        return Ok(());
    }
    let (title_id, title) = text(tx, wanted.title.as_deref())?;
    let (body_id, body) = text(tx, wanted.body.as_deref())?;
    let body = Spread::letters(indexed(source.kind, &body));
    tx.index(&SearchDoc {
        kind,
        ref_id: id,
        scope_id: wanted.scope.as_deref(),
        title_content_id: title_id.as_ref(),
        title: &Spread::letters(&title).text,
        body_content_id: body_id.as_ref(),
        body: &body.text,
    })
}

fn text(tx: &WriteTx<'_>, id: Option<&str>) -> Result<(Option<ContentId>, String), StoreError> {
    let Some(id) = id else {
        return Ok((None, String::new()));
    };
    let id = ContentId::parse(id)?;
    let text = tx.content(&id)?.unwrap_or_default();
    Ok((Some(id), text))
}

/// The part of a text that the index has. What is not in it can't match, so
/// nobody has to look at more.
pub(crate) fn indexed(kind: SearchKind, body: &str) -> &str {
    match kind {
        SearchKind::Message => first(body, MESSAGE_CHARS),
        _ => body,
    }
}

/// The beginning of a text, in code points.
pub(crate) fn first(text: &str, chars: usize) -> &str {
    text.char_indices()
        .nth(chars)
        .map_or(text, |(end, _)| &text[..end])
}
