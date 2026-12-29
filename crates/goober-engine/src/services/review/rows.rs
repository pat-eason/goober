//! Comments in the database.

use goober_protocol::changes::CompareWith;
use goober_protocol::review::{
    ReviewComment, ReviewInThread, ReviewLimits, ReviewLines, ReviewList, ReviewPlace, ReviewSend,
    ReviewSendState, ReviewSide, ReviewSource, ReviewState, ReviewVia,
};
use goober_store::{
    Actor, ContentId, ContentKind, Id, NewEvent, Row, RowChange, StoreError, Value, WriteTx,
};
use serde::{Deserialize, Serialize};

use crate::services::files::json_size;
use crate::services::workspace::{Rows, WorkspaceError};

use super::{NOT_LOOKED, refused};

/// The kinds of things that events here are about.
const COMMENT: &str = "review_comment";

/// Where a comment belongs, as it is stored.
#[derive(Serialize, Deserialize)]
struct Anchor {
    version: u32,
    path: String,
    old_path: Option<String>,
    side: ReviewSide,
    compare: Option<CompareWith>,
    start_line: u32,
    end_line: u32,
    /// What the lines said is not kept, because the file may contain secrets.
    without_quote: bool,
}

const VERSION: u32 = 1;

/// A folder that comments can be about.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct Folder {
    pub(super) id: Id,
    pub(super) project: Id,
    /// Where it is, as the drive spells it. None while it is being made, and once a
    /// purge has deleted that.
    pub(super) path: Option<String>,
    /// None for a folder that has none, and once a purge has deleted its name.
    pub(super) branch: Option<String>,
    /// One that a build has for itself, and not the workspace of the project.
    is_build: bool,
}

impl Folder {
    /// For a table that has one of the two.
    pub(super) fn columns(&self) -> [(&'static str, Value); 2] {
        let id = Value::from(&self.id);
        match self.is_build {
            true => [("workspace_id", Value::NULL), ("build_worktree_id", id)],
            false => [("workspace_id", id), ("build_worktree_id", Value::NULL)],
        }
    }
}

/// The folder with this id, unless it was given up. In what state it is does not
/// matter here.
pub(super) fn folder(db: &impl Rows, id: &str) -> Result<Folder, WorkspaceError> {
    let found = db.one(
        "SELECT id, project_id, 0, path, branch FROM workspace
           WHERE id = ?1 AND state <> 'forgotten'
         UNION ALL
         SELECT id, project_id, 1, path, branch FROM build_worktree
           WHERE id = ?1 AND state <> 'forgotten'",
        [id],
        |row| {
            Ok((
                row.get::<_, String>(0)?,
                row.get::<_, String>(1)?,
                row.get(2)?,
                row.get(3)?,
                row.get(4)?,
            ))
        },
    )?;
    let (id, project, is_build, path, branch) =
        found.ok_or_else(|| refused("workspace_not_found", "there is no such workspace"))?;
    Ok(Folder {
        id: Id::parse(&id)?,
        project: Id::parse(&project)?,
        path,
        branch,
        is_build,
    })
}

// Comments --------------------------------------------------------------------

/// One whose text was purged is not there any more for anybody. The last send of a
/// comment counts, unless the user has taken it back.
const COMMENTS: &str = "
    SELECT c.id, c.client_id, c.state, anchor.body, quote.body, body.body, c.updated_seq,
      made.ts, changed.ts,
      (SELECT s.id FROM review_send_comment AS i JOIN review_send AS s ON s.id = i.send_id
       WHERE i.comment_id = c.id AND s.state <> 'cancelled'
       ORDER BY s.created_seq DESC LIMIT 1),
      c.created_seq
    FROM review_comment AS c
      JOIN events AS made ON made.seq = c.created_seq
      JOIN events AS changed ON changed.seq = max(c.created_seq, c.updated_seq)
      JOIN content AS anchor ON anchor.id = c.anchor_content_id
      JOIN content AS body ON body.id = c.body_content_id
      LEFT JOIN content AS quote ON quote.id = c.quote_content_id";

fn comment(row: &Row<'_>) -> rusqlite::Result<ReviewComment> {
    let anchor: String = row.get(3)?;
    let anchor: Anchor = serde_json::from_str(&anchor).map_err(|err| {
        rusqlite::Error::FromSqlConversionFailure(3, rusqlite::types::Type::Text, err.into())
    })?;
    let quote: Option<String> = row.get(4)?;
    Ok(ReviewComment {
        id: row.get(0)?,
        client_id: row.get(1)?,
        state: state(&row.get::<_, String>(2)?),
        place: ReviewPlace {
            path: anchor.path,
            old_path: anchor.old_path,
            side: anchor.side,
            compare: anchor.compare,
            start_line: anchor.start_line,
            end_line: anchor.end_line,
        },
        quote: quote.filter(|_| !anchor.without_quote),
        body: row.get(5)?,
        lines: NOT_LOOKED,
        send_id: row.get(9)?,
        revision: row.get::<_, i64>(6)?.unsigned_abs(),
        created_at: row.get(7)?,
        changed_at: row.get(8)?,
    })
}

/// The schema has no other.
fn state(name: &str) -> ReviewState {
    match name {
        "queued" => ReviewState::Queued,
        "sent" => ReviewState::Sent,
        "answered" => ReviewState::Answered,
        "done" => ReviewState::Done,
        _ => ReviewState::Draft,
    }
}

fn name_of(state: ReviewState) -> &'static str {
    match state {
        ReviewState::Draft => "draft",
        ReviewState::Queued => "queued",
        ReviewState::Sent => "sent",
        ReviewState::Answered => "answered",
        ReviewState::Done => "done",
    }
}

/// Everything about a folder. Nobody has looked at the lines yet. When there is too
/// much for one answer, the comments that have been done for longest are not in it.
pub(super) fn list(db: &impl Rows, folder: &Folder) -> Result<ReviewList, StoreError> {
    let mut comments = db.rows(
        &format!(
            "{COMMENTS} WHERE c.workspace_id = ?1 OR c.build_worktree_id = ?1
             ORDER BY c.updated_seq DESC"
        ),
        [folder.id.as_str()],
        |row| Ok((row.get::<_, i64>(10)?, comment(row)?)),
    )?;
    let is_done = |(_, it): &(i64, ReviewComment)| it.state == ReviewState::Done;
    let (mut done, open): (Vec<_>, Vec<_>) = comments.drain(..).partition(is_done);
    keep_first(&mut done, |(_, it)| json_size(it) + 1);
    comments.extend(open.into_iter().chain(done));
    comments.sort_by(|(a_seq, a), (b_seq, b)| {
        let key = |seq: i64, it: &ReviewComment| {
            let is_new = it.place.side == ReviewSide::New;
            (it.place.start_line, it.place.end_line, is_new, seq)
        };
        let paths = a.place.path.as_bytes().cmp(b.place.path.as_bytes());
        paths.then_with(|| key(*a_seq, a).cmp(&key(*b_seq, b)))
    });
    // Of one that is over only its comments tell, unless it is a note that the user
    // may have to send once more.
    let mut sends = db.rows(
        &format!(
            "{SENDS} WHERE (s.workspace_id = ?1 OR s.build_worktree_id = ?1)
               AND s.state <> 'cancelled'
               AND (s.state = 'queued' OR s.id IN (SELECT send_id FROM review_send_comment)
                 OR (s.source = 'note' AND s.reason IS NOT NULL))
             ORDER BY s.created_seq DESC"
        ),
        [folder.id.as_str()],
        send,
    )?;
    keep_first(&mut sends, |it| json_size(it) + 1);
    Ok(ReviewList {
        comments: comments.into_iter().map(|(_, it)| it).collect(),
        sends,
    })
}

/// What a note says is of no use once somebody has got it for certain.
pub(super) const SENDS: &str = "
    SELECT s.id, coalesce(s.workspace_id, s.build_worktree_id), s.source, s.state, s.sent_via,
      s.run_id, s.reason, made.ts, sent.ts,
      CASE WHEN s.source = 'note' AND (s.state = 'queued' OR s.reason IS NOT NULL)
        THEN note.body END,
      s.session_id, s.thread_id,
      (SELECT json_group_array(asked.agent_id ORDER BY asked.position)
       FROM message AS m JOIN message_recipient AS asked ON asked.message_id = m.id
       WHERE m.session_id = s.session_id AND m.thread_id = s.thread_id
         AND m.body_content_id = s.rendered_content_id),
      s.plan_session_id
    FROM review_send AS s
      JOIN events AS made ON made.seq = s.created_seq
      LEFT JOIN events AS sent ON sent.seq = s.sent_seq
      LEFT JOIN content AS note ON note.id = s.brief_content_id";

pub(super) fn send(row: &Row<'_>) -> rusqlite::Result<ReviewSend> {
    Ok(ReviewSend {
        id: row.get(0)?,
        workspace_id: row.get(1)?,
        source: match row.get::<_, String>(2)?.as_str() {
            "note" => ReviewSource::Note,
            "handoff" => ReviewSource::Handoff,
            _ => ReviewSource::Comments,
        },
        state: match row.get::<_, String>(3)?.as_str() {
            "sent" => ReviewSendState::Sent,
            "cancelled" => ReviewSendState::Cancelled,
            "returned_to_draft" => ReviewSendState::ReturnedToDraft,
            _ => ReviewSendState::Queued,
        },
        via: match row.get::<_, String>(4)?.as_str() {
            "chat" => ReviewVia::Chat,
            "copied" => ReviewVia::Copied,
            _ => ReviewVia::Argv,
        },
        run_id: row.get(5)?,
        reason: row.get(6)?,
        created_at: row.get(7)?,
        sent_at: row.get(8)?,
        note: row.get(9)?,
        thread: match (row.get(10)?, row.get(11)?) {
            (Some(session_id), Some(thread_id)) => Some(ReviewInThread {
                session_id,
                thread_id,
                agent_ids: serde_json::from_str(&row.get::<_, String>(12)?).unwrap_or_default(),
            }),
            _ => None,
        },
        plan_session_id: row.get(13)?,
    })
}

pub(super) fn find(db: &impl Rows, id: &str) -> Result<ReviewComment, WorkspaceError> {
    let found = db.one(&format!("{COMMENTS} WHERE c.id = ?1"), [id], comment)?;
    found.ok_or_else(|| refused("comment_not_found", "there is no such comment"))
}

pub(super) fn with_client_id(
    db: &impl Rows,
    client: &str,
) -> Result<Option<ReviewComment>, StoreError> {
    db.one(
        &format!("{COMMENTS} WHERE c.client_id = ?1"),
        [client],
        comment,
    )
}

/// Refuse what has just made more of them in this folder than there can be. A list
/// of all that are not done has to fit into one answer.
pub(super) fn check_room(db: &impl Rows, folder: &Id) -> Result<(), WorkspaceError> {
    let open = db.rows(
        &format!(
            "{COMMENTS} WHERE (c.workspace_id = ?1 OR c.build_worktree_id = ?1)
               AND c.state <> 'done'"
        ),
        [folder.as_str()],
        comment,
    )?;
    let size: usize = open.iter().map(|it| json_size(it) + 1).sum();
    if open.len() > ReviewLimits::COMMENTS || size > ReviewLimits::LIST {
        return Err(refused(
            "review_full",
            "there is no room for more comments in this folder; mark some as done first",
        ));
    }
    Ok(())
}

/// Keep the first ones for which there is room.
fn keep_first<T>(all: &mut Vec<T>, size: impl Fn(&T) -> usize) {
    let mut room = ReviewLimits::LIST;
    let fits = all.iter().take_while(|it| {
        let left = room.checked_sub(size(it));
        room = left.unwrap_or(0);
        left.is_some()
    });
    let count = fits.count();
    all.truncate(count);
}

pub(super) struct NewComment<'a> {
    pub(super) folder: &'a Folder,
    pub(super) client: Value,
    pub(super) place: &'a ReviewPlace,
    /// None for a file that may contain secrets.
    pub(super) quote: Option<String>,
    pub(super) body: String,
}

pub(super) fn add(tx: &mut WriteTx<'_>, new: NewComment<'_>) -> Result<Id, WorkspaceError> {
    let ReviewPlace {
        path,
        old_path,
        side,
        compare,
        start_line,
        end_line,
    } = new.place.clone();
    let anchor = Anchor {
        version: VERSION,
        path,
        old_path,
        side,
        compare,
        start_line,
        end_line,
        without_quote: new.quote.is_none(),
    };
    // Its paths and numbers always fit into JSON.
    let anchor = serde_json::to_string(&anchor).expect("serialize");
    let anchor = tx.text(ContentKind::COMMENT_ANCHOR, anchor);
    let quote = tx.text(ContentKind::COMMENT_QUOTE, new.quote.unwrap_or_default());
    let body = tx.text(ContentKind::COMMENT_BODY, new.body);
    let id = Id::new();
    let [one, other] = new.folder.columns();
    let row = RowChange::insert(
        "review_comment",
        [("id", (&id).into())],
        [
            one,
            other,
            ("client_id", new.client),
            ("state", "draft".into()),
            ("anchor_status", "current".into()),
            ("anchor_content_id", (&anchor).into()),
            ("quote_content_id", (&quote).into()),
            ("body_content_id", (&body).into()),
            ("created_seq", Value::SEQ),
            ("updated_seq", Value::SEQ),
        ],
    );
    let event = NewEvent::new(Actor::User, "review_comment.added", COMMENT, &id);
    tx.append(event.data("workspace_id", &new.folder.id).row(row))?;
    Ok(id)
}

/// The folder of a comment.
pub(super) fn folder_of(db: &impl Rows, id: &Id) -> Result<Id, StoreError> {
    let folder = db.one(
        "SELECT coalesce(workspace_id, build_worktree_id) FROM review_comment WHERE id = ?1",
        [id.as_str()],
        |row| row.get::<_, String>(0),
    )?;
    let folder = folder.ok_or_else(|| StoreError::Invalid("no such comment".to_owned()));
    Id::parse(&folder?)
}

/// Append an event about a comment that changes its row.
pub(super) fn change(
    tx: &mut WriteTx<'_>,
    actor: Actor,
    id: &Id,
    kind: &'static str,
    set: Vec<(&'static str, Value)>,
) -> Result<(), StoreError> {
    let folder = folder_of(tx, id)?;
    let set = set.into_iter().chain([("updated_seq", Value::SEQ)]);
    let row = RowChange::update("review_comment", [("id", id.into())], set);
    let event = NewEvent::new(actor, kind, COMMENT, id).data("workspace_id", &folder);
    tx.append(event.row(row))?;
    Ok(())
}

pub(super) fn update(
    tx: &mut WriteTx<'_>,
    id: &Id,
    now: &ReviewComment,
    body: String,
) -> Result<(), StoreError> {
    if now.body == body {
        return Ok(());
    }
    let body = tx.text(ContentKind::COMMENT_BODY, body);
    let set = vec![
        ("state", "draft".into()),
        ("body_content_id", (&body).into()),
    ];
    change(tx, Actor::User, id, "review_comment.changed", set)
}

pub(super) fn mark_done(
    tx: &mut WriteTx<'_>,
    id: &Id,
    now: &ReviewComment,
    done: bool,
) -> Result<(), StoreError> {
    if done {
        let set = vec![
            ("state", "done".into()),
            ("before_done", name_of(now.state).into()),
        ];
        return change(tx, Actor::User, id, "review_comment.done", set);
    }
    let before = tx.one(
        "SELECT before_done FROM review_comment WHERE id = ?1",
        [id.as_str()],
        |row| row.get::<_, Option<String>>(0),
    )?;
    let before = state(before.flatten().as_deref().unwrap_or_default());
    let set = vec![
        ("state", name_of(before).into()),
        ("before_done", Value::NULL),
    ];
    change(tx, Actor::User, id, "review_comment.reopened", set)
}

/// Delete what a comment has said and does not say any more, or what any of them
/// has.
pub(super) fn purge_replaced(tx: &mut WriteTx<'_>, id: Option<&Id>) -> Result<(), StoreError> {
    let old = contents(
        tx,
        // In this order. There are far more texts of all kinds than such events.
        "SELECT t.id FROM events AS e CROSS JOIN content AS t ON t.created_seq = e.seq
         WHERE e.entity_type = 'review_comment' AND (?1 IS NULL OR e.entity_id = ?1)
           AND t.kind = 'comment_body'
           AND t.id NOT IN (SELECT body_content_id FROM review_comment)",
        id,
    )?;
    if !old.is_empty() {
        tx.purge(Actor::User, &old)?;
    }
    Ok(())
}

/// Delete a comment with everything that it ever said, and every text in which it
/// was sent. In such a text other comments can be too, and those stay: only what
/// was sent cannot be looked up any more.
///
/// What was sent to agents stays: it is a message in a conversation, which goes on
/// from it. The user can delete it there, and it is gone here then too.
pub(super) fn delete(tx: &mut WriteTx<'_>, id: &Id) -> Result<(), StoreError> {
    let texts = contents(
        tx,
        "SELECT t.id FROM events AS e JOIN content AS t ON t.created_seq = e.seq
         WHERE e.entity_type = 'review_comment' AND e.entity_id = ?1
         UNION
         SELECT t.id FROM review_send_comment AS i JOIN review_send AS s ON s.id = i.send_id
           JOIN content AS t ON t.id IN (s.rendered_content_id, s.brief_content_id)
         WHERE i.comment_id = ?1 AND s.sent_via <> 'chat'",
        Some(id),
    )?;
    let folder = folder_of(tx, id)?;
    let event = NewEvent::new(Actor::User, "review_comment.deleted", COMMENT, id)
        .data("workspace_id", &folder)
        .row(RowChange::delete(
            "review_send_comment",
            [("comment_id", id.into())],
        ))
        .row(RowChange::delete("review_comment", [("id", id.into())]));
    tx.append(event)?;
    tx.purge(Actor::User, &texts)?;
    Ok(())
}

fn contents(db: &impl Rows, sql: &str, id: Option<&Id>) -> Result<Vec<ContentId>, StoreError> {
    let ids = db.rows(sql, [id.map(Id::as_str)], |row| row.get::<_, String>(0))?;
    ids.iter().map(|id| ContentId::parse(id)).collect()
}

/// What of a comment is looked at in its file.
pub(super) fn has_lines(comment: &ReviewComment) -> bool {
    comment.lines == ReviewLines::Unknown && comment.state != ReviewState::Done
}
