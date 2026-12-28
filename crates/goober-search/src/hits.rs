//! What an answer says about each thing that was found.
//!
//! All of it is read from the projections and the texts themselves, in the read
//! that found it. A document whose text is not there any more is no result.

use std::collections::BTreeMap;

use goober_protocol::search::{SearchHit, SearchKind};
use goober_protocol::workspace::StoredText;
use goober_store::{Row, StoreError};
use serde_json::json;

use crate::Rows;
use crate::docs::indexed;
use crate::files::name_in;

/// A result whose text has no marks yet.
pub(crate) struct Raw {
    pub hit: SearchHit,
    pub title: Option<String>,
    pub body: Option<String>,
}

/// The results with these ids, in the same order.
pub(crate) fn read(
    db: &impl Rows,
    kind: SearchKind,
    ids: &[String],
) -> Result<Vec<Raw>, StoreError> {
    if ids.is_empty() {
        return Ok(Vec::new());
    }
    // Which columns a query has: id, title, body, state, channel, project,
    // session, the session's title by its id and by its text, thread, author,
    // agent, when.
    let sql = match kind {
        SearchKind::File => return files(db, ids),
        SearchKind::Session => {
            "SELECT o.id, t.body, NULL, o.state, p.channel_id, o.project_id, NULL, NULL, NULL,
               NULL, NULL, NULL, e.ts
             FROM session AS o JOIN content AS t ON t.id = o.title_content_id
               LEFT JOIN project AS p ON p.id = o.project_id"
        }
        SearchKind::Thread => {
            "SELECT o.id, t.body, NULL, o.status, p.channel_id, s.project_id, s.id,
               s.title_content_id, n.body, NULL, NULL, NULL, e.ts
             FROM thread AS o JOIN content AS t ON t.id = o.title_content_id
               JOIN session AS s ON s.id = o.session_id
               LEFT JOIN content AS n ON n.id = s.title_content_id
               LEFT JOIN project AS p ON p.id = s.project_id"
        }
        SearchKind::Message => {
            "SELECT o.id, NULL, b.body, o.state, p.channel_id, s.project_id, s.id,
               s.title_content_id, n.body, o.thread_id, o.author, o.agent_id, e.ts
             FROM message AS o JOIN content AS b ON b.id = o.body_content_id
               JOIN session AS s ON s.id = o.session_id
               LEFT JOIN content AS n ON n.id = s.title_content_id
               LEFT JOIN project AS p ON p.id = s.project_id"
        }
        SearchKind::Project => {
            "SELECT o.id, t.body, b.body, o.state, o.channel_id, NULL, NULL, NULL, NULL, NULL,
               NULL, NULL, e.ts
             FROM project AS o LEFT JOIN content AS t ON t.id = o.name_content_id
               LEFT JOIN content AS b ON b.id = o.purpose_content_id"
        }
        SearchKind::Channel => {
            "SELECT o.id, t.body, b.body, iif(o.archived, 'archived', 'open'), NULL, NULL, NULL,
               NULL, NULL, NULL, NULL, NULL, e.ts
             FROM channel AS o LEFT JOIN content AS t ON t.id = o.name_content_id
               LEFT JOIN content AS b ON b.id = o.purpose_content_id"
        }
        SearchKind::Agent => {
            "SELECT o.id, t.body, b.body, iif(o.archived, 'archived', 'open'), NULL, NULL, NULL,
               NULL, NULL, NULL, NULL, NULL, e.ts
             FROM agent AS o LEFT JOIN content AS t ON t.id = o.name_content_id
               LEFT JOIN content AS b ON b.id = o.handle_content_id"
        }
        SearchKind::PlanDocument => {
            "SELECT o.id, t.body, b.body, o.state, p.channel_id, o.project_id, s.id,
               s.title_content_id, n.body, NULL, v.written_by, v.agent_id, e.ts
             FROM plan_document AS o
               JOIN plan_document_version AS v
                 ON v.document_id = o.id AND v.version = o.current_version
               LEFT JOIN content AS t ON t.id = v.title_content_id
               LEFT JOIN content AS b ON b.id = v.body_content_id
               LEFT JOIN session AS s ON s.id = o.plan_session_id
               LEFT JOIN content AS n ON n.id = s.title_content_id
               LEFT JOIN project AS p ON p.id = o.project_id"
        }
    };
    let sql = format!(
        "{sql} JOIN events AS e ON e.seq = o.created_seq
         WHERE o.id IN (SELECT value FROM json_each(?1))"
    );
    let found = db.rows(&sql, [json!(ids).to_string()], |row| raw(kind, row))?;
    let found = found.into_iter().filter(|raw| {
        // Purged since it was indexed, which cannot be. But an index that is
        // wrong must not bring an empty result.
        raw.title.is_some() || raw.body.is_some()
    });
    let mut found: BTreeMap<_, _> = found.map(|raw| (raw.hit.id.clone(), raw)).collect();
    Ok(ids.iter().filter_map(|id| found.remove(id)).collect())
}

fn raw(kind: SearchKind, row: &Row<'_>) -> rusqlite::Result<Raw> {
    let body = row.get_ref(2)?.as_str_or_null()?;
    let body = body.map(|body| indexed(kind, body).to_owned());
    let session_title: Option<String> = row.get(7)?;
    let session_text: Option<String> = row.get(8)?;
    Ok(Raw {
        hit: SearchHit {
            id: row.get(0)?,
            title: None,
            excerpt: None,
            state: row.get(3)?,
            channel_id: row.get(4)?,
            project_id: row.get(5)?,
            session_id: row.get(6)?,
            session_title: session_title
                .map(|_| session_text.map_or(StoredText::Purged, StoredText::Text)),
            // Something that was said, so it is not for everybody who searches.
            session_first_words: None,
            thread_id: row.get(9)?,
            author: row.get(10)?,
            agent_id: row.get(11)?,
            created_at: row.get(12)?,
        },
        title: row.get(1)?,
        body,
    })
}

/// A file has no row but the one in the index. Its folder has.
fn files(db: &impl Rows, ids: &[String]) -> Result<Vec<Raw>, StoreError> {
    let trees: BTreeMap<String, (String, String, String)> = db
        .rows(
            "WITH tree (id, state, project_id) AS (
               SELECT id, state, project_id FROM workspace
               UNION ALL SELECT id, state, project_id FROM build_worktree)
             SELECT t.id, t.state, t.project_id, p.channel_id
             FROM tree AS t JOIN project AS p ON p.id = t.project_id
             WHERE t.id IN (SELECT substr(value, 1, 26) FROM json_each(?1))",
            [json!(ids).to_string()],
            |row| Ok((row.get(0)?, (row.get(1)?, row.get(2)?, row.get(3)?))),
        )?
        .into_iter()
        .collect();
    let found = ids.iter().filter_map(|id| {
        let (tree, path) = id.split_once('/')?;
        let (state, project, channel) = trees.get(tree)?;
        Some(Raw {
            hit: SearchHit {
                id: id.clone(),
                title: None,
                excerpt: None,
                state: state.clone(),
                channel_id: Some(channel.clone()),
                project_id: Some(project.clone()),
                session_id: None,
                session_title: None,
                session_first_words: None,
                thread_id: None,
                author: None,
                agent_id: None,
                created_at: None,
            },
            title: Some(name_in(path).to_owned()),
            body: Some(path.to_owned()),
        })
    });
    Ok(found.collect())
}
