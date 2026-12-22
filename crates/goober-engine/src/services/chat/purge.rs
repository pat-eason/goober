//! Deleting what was said for good.
//!
//! A message has its text in one place, and the parts of it that were stored
//! while it was being written. The search index and the mark on the message
//! follow from those, and the store takes care of them. A thread that came back
//! as a whole is not a copy: it is shown from the thread, and what is deleted
//! there is gone here.
//!
//! Something else is what was made from it: a recap, a note that a session
//! starts with, or the instructions of a coding run. Those are texts of their
//! own, which the user has read and confirmed. They can repeat what is gone, and
//! so can what was made from them in turn, in another session too. The answer
//! lists all of them. The user can have the messages among them deleted at the
//! same time. Instructions of coding runs are only listed: they are the record
//! of what a program was told to do.
//!
//! So it is with tasks. A suggestion goes with the message that it was made
//! from. A task that the user accepted is listed, and goes with the copies. With
//! a session goes its plan: the tasks that are still in it are in no plan then.
//!
//! While a reply is being written, the conversation it belongs to is on its way
//! to a provider, and will be again for the next reply of the same burst. So
//! the purge of a message is refused while there is a burst or a draft in a
//! conversation that shows it: the line it is in, every thread that begins with
//! it, and every line that a thread with it came back to. What goes on elsewhere
//! does not matter, because the text is no part of that. For the same reason a
//! message that waits for its turn can always be taken back. Nothing else of
//! this service holds any text.

use std::collections::{BTreeSet, HashSet};

use goober_protocol::chat::{ChatPurge, TasksPurged, TextCopy};
use goober_protocol::workspace::Versioned;
use goober_store::{Actor, ContentId, Id, NewEvent, PurgeOutcome, Row, RowChange, Value, WriteTx};

use super::drafts::{Counted, busy};
use super::history::{self, A_MESSAGE, A_SESSION, Place, reach};
use super::messages::{check_session, newest, no_message};
use super::{Chat, ChatError, lock, send};
use crate::services::tasks::{
    Origin, TASK_BRIEFS, TASK_COPIES, counts_of, forget, never_accepted, plan_is_gone,
};
use crate::services::work_layout::forget_session;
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

/// The messages made from something, after [`reach`]. Those whose own text is
/// gone are not listed, but what was made from them is.
pub(super) const COPIES: &str = "
    SELECT m.kind, m.id, m.session_id, m.thread_id FROM message AS m
      JOIN content AS c ON c.id = m.body_content_id
    WHERE m.id IN (SELECT id FROM reach WHERE what = 'text' AND copy = 1)
    ORDER BY m.created_seq";

/// The instructions of coding runs that started from a conversation with it.
const BRIEFS: &str = "
    SELECT DISTINCT 'brief', b.id, b.session_id, b.thread_id FROM reach AS r
      JOIN coding_run AS b ON b.session_id = r.session_id AND b.thread_id IS r.thread_id
        AND b.created_seq > r.place
      JOIN content AS c ON c.id = b.brief_content_id
    WHERE r.what = 'line' ORDER BY b.created_seq";

/// The thread that message `?1` stands for, if it still says anything.
const WHOLE_THREAD: &str = "
    SELECT 'thread', t.id, t.session_id, t.id FROM message AS m
      JOIN thread AS t ON t.id = m.source_thread_id
    WHERE m.id = ?1 AND m.kind = 'merge' AND t.merge_mode = 'full'
      AND EXISTS (SELECT 1 FROM message AS s JOIN content AS c ON c.id = s.body_content_id
        WHERE s.session_id = t.session_id AND s.thread_id = t.id)";

/// What is to be deleted.
enum Gone {
    Message { id: Id, line: Place },
    Session(Id),
}

impl Gone {
    /// For [`reach`]: where it begins.
    fn seed(&self) -> (&'static str, &Id) {
        match self {
            Self::Message { id, .. } => (A_MESSAGE, id),
            Self::Session(id) => (A_SESSION, id),
        }
    }

    /// For the tasks that were made from it.
    fn origin(&self) -> Origin {
        match self {
            Self::Message { id, .. } => Origin::Message(id.clone()),
            Self::Session(id) => Origin::Session(id.clone()),
        }
    }

    fn session(&self) -> &Id {
        match self {
            Self::Message { line, .. } => &line.session,
            Self::Session(id) => id,
        }
    }

    fn texts(&self, db: &impl Rows) -> Result<BTreeSet<ContentId>, ChatError> {
        match self {
            Self::Message { id, .. } => ids(db, TEXTS, (id.as_str(), "")),
            Self::Session(id) => {
                let mut texts = ids(db, TEXTS, ("", id.as_str()))?;
                texts.extend(ids(db, TITLES, [id.as_str()])?);
                Ok(texts)
            }
        }
    }

    fn event(&self, actor: Actor) -> NewEvent {
        match self {
            Self::Message { id, line } => message_purged(actor, id, line),
            Self::Session(id) => {
                let set = [("updated_seq", Value::SEQ)];
                let row = RowChange::update("session", [("id", id.into())], set);
                NewEvent::new(actor, "session.purged", "session", id).row(row)
            }
        }
    }
}

fn message_purged(actor: Actor, id: &Id, line: &Place) -> NewEvent {
    NewEvent::new(actor, "message.purged", "message", id)
        .data("session_id", &line.session)
        .data("thread_id", line.thread.as_ref())
}

impl Chat {
    /// Delete the text of one message, and with `copies` also of the messages
    /// made from it. Doing it again is fine, and tells whether an earlier purge
    /// has finished by now.
    pub async fn purge_message(
        &self,
        actor: Actor,
        id: String,
        copies: bool,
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
        self.purge(actor, Gone::Message { id, line }, copies).await
    }

    /// Delete everything that was said in a session and its threads, what they
    /// were called, and how its tabs were arranged with the files that were open
    /// in them. The session stays, with a placeholder for each text.
    /// With `copies` also what was made from it in other sessions.
    pub async fn purge_session(
        &self,
        actor: Actor,
        id: String,
        copies: bool,
    ) -> Result<Versioned<ChatPurge>, ChatError> {
        let session = Id::parse(&id).map_err(|_| send::no_session())?;
        self.purge(actor, Gone::Session(session), copies).await
    }

    async fn purge(
        &self,
        actor: Actor,
        gone: Gone,
        with_copies: bool,
    ) -> Result<Versioned<ChatPurge>, ChatError> {
        // Copies can be in any session.
        let session = gone.session().clone();
        let _purging = Counted::purge(self, (!with_copies).then(|| session.clone()));
        let chat = self.clone();
        let done = self
            .write(move |tx| {
                let left = purge(tx, &chat, actor, &gone, with_copies)?;
                Ok((newest(tx)?, left))
            })
            .await?;
        let (seq, (copies, tasks)) = done.value;
        // Fingerprints of prompts that will not come again.
        lock(&self.inner.known).retain(|(of, _), _| !with_copies && *of != session);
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
                tasks,
            },
        })
    }
}

/// All of it in one transaction. Returns what can still repeat the text, and what
/// became of the tasks.
fn purge(
    tx: &mut WriteTx<'_>,
    chat: &Chat,
    actor: Actor,
    gone: &Gone,
    with_copies: bool,
) -> Result<(Vec<TextCopy>, TasksPurged), ChatError> {
    let (seed, of) = gone.seed();
    if let Gone::Session(session) = gone {
        check_session(tx, session)?;
    }
    // Nothing that could see the text begins before this is done: a burst begins
    // in a transaction of its own, and a draft waits for this to be over.
    let writing = writing(tx, chat)?;
    let shown_in = history::shown_in(tx, seed, of, with_copies)?;
    if !shown_in.is_disjoint(&writing) {
        return Err(busy());
    }

    let mut texts = gone.texts(tx)?;
    if !texts.is_empty() {
        tx.append(gone.event(actor))?;
    }
    if with_copies {
        for (copy, line) in copies(tx, gone)? {
            texts.extend(ids(tx, TEXTS, (copy.id.as_str(), ""))?);
            tx.append(message_purged(actor, &Id::parse(&copy.id)?, &line))?;
        }
    }
    // Suggestions that nobody wanted go with the message. Tasks stay, unless
    // the user wants the copies gone too.
    let origin = gone.origin();
    let waiting = counts_of(tx, &origin)?.waiting;
    let mut tasks = never_accepted(tx, &origin)?;
    if with_copies {
        for copy in unplaced(tx, &reach(seed, TASK_COPIES), of)? {
            tasks.push(Id::parse(&copy.id)?);
        }
        tasks.sort();
        tasks.dedup();
    }
    texts.extend(forget(tx, actor, &tasks)?);
    // Also when the session had no text: a plan can be all by hand.
    let left_without_plan = match gone {
        Gone::Session(session) => plan_is_gone(tx, actor, session)?,
        Gone::Message { .. } => 0,
    };
    // The files that were open beside it say what it was about.
    if let Gone::Session(session) = gone {
        texts.extend(forget_session(tx, actor, session)?);
    }
    tx.purge(actor, &texts)?;

    let left = copies(tx, gone)?.into_iter().map(|(copy, _)| copy);
    let mut left: Vec<_> = left.collect();
    let kept = unplaced(tx, &reach(seed, TASK_COPIES), of)?;
    let purged = TasksPurged {
        suggestions: waiting,
        kept: u32::try_from(kept.len()).unwrap_or(u32::MAX),
        left_without_plan,
    };
    left.extend(kept);
    let mut briefs = unplaced(tx, &reach(seed, BRIEFS), of)?;
    for brief in unplaced(tx, &reach(seed, TASK_BRIEFS), of)? {
        if !briefs.contains(&brief) {
            briefs.push(brief);
        }
    }
    left.extend(briefs);
    if let Gone::Message { id, .. } = gone {
        left.extend(unplaced(tx, WHOLE_THREAD, id)?);
    }
    Ok((left, purged))
}

/// The conversations that somebody is writing in.
fn writing(db: &impl Rows, chat: &Chat) -> Result<HashSet<Place>, ChatError> {
    let bursts = db.rows(
        "SELECT session_id, thread_id FROM burst WHERE state IN ('running', 'waiting')",
        [],
        |row| Ok((row.get::<_, String>(0)?, row.get::<_, Option<String>>(1)?)),
    )?;
    let bursts = bursts
        .iter()
        .map(|(session, thread)| Place::stored(session, thread.as_deref()));
    let mut writing = bursts.collect::<Result<HashSet<_>, _>>()?;
    writing.extend(lock(&chat.inner.traffic).drafting.keys().cloned());
    Ok(writing)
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

/// The messages that were made from it and still have a text, with the line each
/// is in.
fn copies(db: &impl Rows, gone: &Gone) -> Result<Vec<(TextCopy, Place)>, ChatError> {
    let (seed, of) = gone.seed();
    let mut copies = listed(db, &reach(seed, COPIES), of)?;
    if let Gone::Session(session) = gone {
        // What is in the session goes with it.
        copies.retain(|(_, line)| line.session != *session);
    }
    Ok(copies)
}

fn listed(db: &impl Rows, sql: &str, of: &Id) -> Result<Vec<(TextCopy, Place)>, ChatError> {
    let rows = db.rows(sql, [of.as_str()], |row| {
        Ok((copy(row)?, row.get::<_, Option<String>>(3)?))
    })?;
    let rows = rows.into_iter().map(|(copy, thread)| {
        let session = copy.session_id.as_deref().unwrap_or_default();
        let line = Place::stored(session, thread.as_deref())?;
        Ok((copy, line))
    });
    rows.collect()
}

/// The same for what is in no line, or where it does not matter in which.
fn unplaced(db: &impl Rows, sql: &str, of: &Id) -> Result<Vec<TextCopy>, ChatError> {
    Ok(db.rows(sql, [of.as_str()], copy)?)
}

fn copy(row: &Row<'_>) -> rusqlite::Result<TextCopy> {
    Ok(TextCopy {
        kind: row.get(0)?,
        id: row.get(1)?,
        session_id: row.get(2)?,
    })
}
