//! Deleting what was said for good.
//!
//! A message has its text in one place, and the parts of it that were stored
//! while it was being written. The search index and the mark on the message
//! follow from those, and the store takes care of them.
//!
//! Not deleted is what was made from it: a recap, a merge or a note that was
//! drafted from a thread with this message in it, or the instructions of a
//! coding run. Those are texts of their own, which the user has read and
//! confirmed. They can repeat what is gone, so the answer lists them.
//!
//! While a reply is being written, the conversation it belongs to is on its way
//! to a provider, and will be again for the next reply of the same burst. So
//! the purge of a message is refused while there is a burst or a draft in a
//! conversation that shows it: the line it is in, and every thread that begins
//! with it. What goes on elsewhere in the session does not matter, because the
//! text is no part of that. For the same reason a message that waits for its
//! turn can always be taken back. Nothing else of this service holds any text.

use std::collections::{BTreeSet, HashSet};

use goober_protocol::chat::{ChatPurge, TextCopy};
use goober_protocol::workspace::Versioned;
use goober_store::{Actor, ContentId, Id, NewEvent, PurgeOutcome, RowChange, Value, WriteTx};

use super::drafts::{Counted, busy};
use super::history::{self, Place, SHOWN_IN};
use super::messages::{check_session, newest, no_message};
use super::{Chat, ChatError, lock, send};
use crate::services::workspace::Rows;

/// The text of messages, also in parts. What the user says about themselves is
/// left out: a note shows the profile's own text, which other sessions use too.
const TEXTS: &str = "
    WITH gone AS (SELECT id, body_content_id FROM message
                  WHERE (id = ?1 OR session_id = ?2) AND note IS NOT 'profile')
    SELECT c.id FROM gone JOIN content AS c ON c.id = gone.body_content_id
    UNION
    SELECT c.id FROM gone
      JOIN events AS e ON e.entity_type = 'message' AND e.entity_id = gone.id
      JOIN content AS c ON c.created_seq = e.seq";

/// What a session and its threads are or were called.
const TITLES: &str = "
    WITH gone AS (SELECT 'session' AS kind, ?1 AS id
                  UNION ALL SELECT 'thread', id FROM thread WHERE session_id = ?1)
    SELECT c.id FROM session AS s JOIN content AS c ON c.id = s.title_content_id WHERE s.id = ?1
    UNION
    SELECT c.id FROM thread AS t JOIN content AS c ON c.id = t.title_content_id
      WHERE t.session_id = ?1
    UNION
    SELECT c.id FROM gone
      JOIN events AS e ON e.entity_type = gone.kind AND e.entity_id = gone.id
      JOIN content AS c ON c.created_seq = e.seq AND c.kind = 'title'";

/// What was made after a message from a conversation that shows it. Goes after
/// [`SHOWN_IN`].
const COPIES_OF_MESSAGE: &str = "
    SELECT m.kind, m.id, m.session_id FROM gone, message AS m
      JOIN content AS c ON c.id = m.body_content_id
    WHERE m.source_thread_id IN shown_in AND m.created_seq > gone.placed_seq
    UNION ALL
    SELECT 'brief', r.id, r.session_id FROM gone, coding_run AS r
      JOIN content AS c ON c.id = r.brief_content_id
    WHERE r.session_id = gone.session_id AND r.created_seq > gone.placed_seq
      AND (r.thread_id IN shown_in OR r.thread_id IS gone.thread_id)";

/// What was made from session `?1` and is not part of it.
const COPIES_OF_SESSION: &str = "
    SELECT m.kind, m.id, m.session_id FROM message AS m
      JOIN content AS c ON c.id = m.body_content_id
    WHERE m.source_thread_id IN (SELECT id FROM thread WHERE session_id = ?1)
      AND m.session_id <> ?1
    UNION ALL
    SELECT 'brief', r.id, r.session_id FROM coding_run AS r
      JOIN content AS c ON c.id = r.brief_content_id
    WHERE r.session_id = ?1";

impl Chat {
    /// Delete the text of one message. Doing it again is fine, and tells
    /// whether an earlier purge has finished by now.
    pub async fn purge_message(
        &self,
        actor: Actor,
        id: String,
    ) -> Result<Versioned<ChatPurge>, ChatError> {
        let id = Id::parse(&id).map_err(|_| no_message())?;
        let of = id.clone();
        let line = self
            .read(move |r| {
                let found = r.one(
                    "SELECT m.session_id, m.thread_id, m.note FROM message AS m
                       JOIN session AS s ON s.id = m.session_id AND s.kind = 'chat'
                     WHERE m.id = ?1",
                    [of.as_str()],
                    |row| {
                        Ok((
                            row.get::<_, String>(0)?,
                            row.get::<_, Option<String>>(1)?,
                            row.get::<_, Option<String>>(2)?,
                        ))
                    },
                )?;
                let (session, thread, note) = found.ok_or_else(no_message)?;
                if note.as_deref() == Some("profile") {
                    return Err(ChatError::refused(
                        "profile_text",
                        "this is the text about the user; delete it in the profile",
                    ));
                }
                Ok(Place::stored(&session, thread.as_deref())?)
            })
            .await?;
        self.purge(line.session.clone(), move |tx, writing| {
            let shown_in = history::shown_in(tx, &line.session, &id)?;
            if shown_in.iter().any(|place| writing.contains(place)) {
                return Err(busy());
            }
            let texts = ids(tx, TEXTS, (id.as_str(), ""))?;
            if !texts.is_empty() {
                tx.append(
                    NewEvent::new(actor, "message.purged", "message", &id)
                        .data("session_id", &line.session)
                        .data("thread_id", line.thread.as_ref()),
                )?;
            }
            tx.purge(actor, &texts)?;
            copies(tx, &format!("{SHOWN_IN} {COPIES_OF_MESSAGE}"), &id)
        })
        .await
    }

    /// Delete everything that was said in a session and its threads, and what
    /// they were called. The session stays, with a placeholder for each text.
    pub async fn purge_session(
        &self,
        actor: Actor,
        id: String,
    ) -> Result<Versioned<ChatPurge>, ChatError> {
        let session = Id::parse(&id).map_err(|_| send::no_session())?;
        self.purge(session.clone(), move |tx, writing| {
            check_session(tx, &session)?;
            if !writing.is_empty() {
                return Err(busy());
            }
            let mut texts = ids(tx, TEXTS, ("", session.as_str()))?;
            texts.extend(ids(tx, TITLES, [session.as_str()])?);
            if !texts.is_empty() {
                let row = RowChange::update(
                    "session",
                    [("id", (&session).into())],
                    [("updated_seq", Value::SEQ)],
                );
                tx.append(NewEvent::new(actor, "session.purged", "session", &session).row(row))?;
            }
            tx.purge(actor, &texts)?;
            copies(tx, COPIES_OF_SESSION, &session)
        })
        .await
    }

    /// `job` is told in which conversations of the session something is being
    /// written. Nothing that could see the text begins before it is done: a
    /// burst begins in a transaction of its own, and a draft waits for this to
    /// be over.
    async fn purge(
        &self,
        session: Id,
        job: impl FnOnce(&mut WriteTx<'_>, &HashSet<Place>) -> Result<Vec<TextCopy>, ChatError>
        + Send
        + 'static,
    ) -> Result<Versioned<ChatPurge>, ChatError> {
        let _purging = Counted::purge(self, &session);
        let (chat, of) = (self.clone(), session.clone());
        let done = self
            .write(move |tx| {
                let bursts = tx.rows(
                    "SELECT thread_id FROM burst
                     WHERE session_id = ?1 AND state IN ('running', 'waiting')",
                    [of.as_str()],
                    |row| row.get::<_, Option<String>>(0),
                )?;
                let mut writing = bursts
                    .iter()
                    .map(|thread| Place::stored(of.as_str(), thread.as_deref()))
                    .collect::<Result<HashSet<_>, _>>()?;
                let traffic = lock(&chat.inner.traffic);
                let drafts = traffic.drafting.keys().filter(|it| it.session == of);
                writing.extend(drafts.cloned());
                drop(traffic);
                let copies = job(tx, &writing)?;
                Ok((newest(tx)?, copies))
            })
            .await?;
        let (seq, copies) = done.value;
        // Fingerprints of prompts that will not come again.
        lock(&self.inner.known).retain(|(of, _), _| *of != session);
        let blocked_by = match done.purge {
            Some(PurgeOutcome::Finished) => None,
            Some(PurgeOutcome::NotFinished(why)) => {
                tracing::warn!(why = why.code(), "a purge is not finished; trying again");
                Some(why.code().to_owned())
            }
            // One that the store says nothing about is not a finished one.
            None => Some("unknown".to_owned()),
        };
        Ok(Versioned {
            seq,
            value: ChatPurge {
                finished: blocked_by.is_none(),
                blocked_by,
                copies,
            },
        })
    }
}

fn ids(
    db: &impl Rows,
    sql: &str,
    of: impl rusqlite::Params,
) -> Result<BTreeSet<ContentId>, ChatError> {
    let ids = db.rows(sql, of, |row| row.get::<_, String>(0))?;
    let ids = ids.iter().map(|id| ContentId::parse(id));
    Ok(ids.collect::<Result<_, _>>()?)
}

fn copies(db: &impl Rows, sql: &str, of: &Id) -> Result<Vec<TextCopy>, ChatError> {
    Ok(db.rows(sql, [of.as_str()], |row| {
        Ok(TextCopy {
            kind: row.get(0)?,
            id: row.get(1)?,
            session_id: row.get(2)?,
        })
    })?)
}
