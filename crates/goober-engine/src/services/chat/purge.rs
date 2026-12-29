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
//! of what a program was told to do. Those that still wait for a run are no such
//! record, and go: see [`plans_that_wait`].
//!
//! So it is with tasks. A suggestion goes with the message that it was made
//! from. A task that the user accepted is listed, and goes with the copies. With
//! a session goes its plan: the tasks that are still in it are in no plan then.
//!
//! And with decisions. A question that waits goes with the message that asked it.
//! One that the user has decided is listed with every message that told agents of
//! it, wherever that is, and all of these go with the copies.
//!
//! And with plan documents: one that was written in what is gone is listed. It
//! stays, also with the copies, because it is the work of more than one reply.
//! Those in the plan of a session that is deleted are in no plan then.
//!
//! A message with comments on a change is one text with what was sent of them, so
//! that goes. The comments themselves are listed, and stay.
//!
//! While a reply is being written, the conversation it belongs to is on its way
//! to a provider, and will be again for the next reply of the same burst. So
//! the purge of a message is refused while there is a burst or a draft in a
//! conversation that shows it: the line it is in, every thread that begins with
//! it, and every line that a thread with it came back to. What goes on elsewhere
//! does not matter, because the text is no part of that. For the same reason a
//! message that waits for its turn can always be taken back. Nothing else of
//! this service holds any text.
//!
//! The same holds when a program answers for a plan: it is given the conversation in
//! the course of a reply and is gone after it, and a reply that waits for its turn is
//! one that is being written. What an agent has looked at and written into documents
//! stays as marks on its message, which are ids and numbers.

use std::collections::{BTreeSet, HashSet};

use goober_protocol::chat::{ChatPurge, TasksPurged, TextCopy};
use goober_protocol::decisions::DecisionsPurged;
use goober_protocol::workspace::Versioned;
use goober_store::{Actor, ContentId, Id, NewEvent, PurgeOutcome, Row, RowChange, Value, WriteTx};

use super::drafts::{Counted, busy};
use super::history::{self, A_MESSAGE, A_SESSION, Place, reach};
use super::messages::{check_session, newest, no_message};
use super::{Chat, ChatError, lock, send};
use crate::services::decisions;
use crate::services::plan_documents::follow::{self, DOCUMENT_COPIES};
use crate::services::review::{briefs, plans_that_wait};
use crate::services::tasks::{
    Origin, TASK_BRIEFS, TASK_COPIES, counts_of, forget, never_accepted, plan_is_gone,
};
use crate::services::work_layout::forget_session;
use crate::services::workspace::{Rows, run_titles};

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

/// The instructions of coding runs that started from a conversation with it, or that were
/// given to one later. The last column is the send, as in [`TASK_BRIEFS`].
const BRIEFS: &str = concat!(
    "
    SELECT DISTINCT 'brief', b.run_id, b.session_id, b.send_id FROM reach AS r
      JOIN ",
    briefs!(),
    " AS b ON b.session_id = r.session_id AND b.thread_id IS r.thread_id
        AND b.created_seq > r.place
      JOIN content AS c ON c.id = b.brief_content_id
    WHERE r.what = 'line' ORDER BY b.created_seq"
);

/// The thread that message `?1` stands for, if it still says anything.
const WHOLE_THREAD: &str = "
    SELECT 'thread', t.id, t.session_id, t.id FROM message AS m
      JOIN thread AS t ON t.id = m.source_thread_id
    WHERE m.id = ?1 AND m.kind = 'merge' AND t.merge_mode = 'full'
      AND EXISTS (SELECT 1 FROM message AS s JOIN content AS c ON c.id = s.body_content_id
        WHERE s.session_id = t.session_id AND s.thread_id = t.id)";

/// The comments on changes that are in message `?1`, or that went to session `?1`.
/// They are the user's own notes on a file, and stay with it.
const COMMENTS: &str = "
    SELECT DISTINCT 'comment', c.id, NULL FROM review_send AS s
      JOIN message AS m ON m.session_id = s.session_id AND m.thread_id = s.thread_id
        AND m.body_content_id = s.message_content_id
      JOIN review_send_comment AS i ON i.send_id = s.id
      JOIN review_comment AS c ON c.id = i.comment_id
      JOIN content AS said ON said.id = c.body_content_id
    WHERE m.id = ?1 OR s.session_id = ?1 ORDER BY c.created_seq";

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

    /// The same for decisions.
    fn asked(&self) -> decisions::Origin<'_> {
        match self {
            Self::Message { id, .. } => decisions::Origin::Message(id),
            Self::Session(id) => decisions::Origin::Session(id),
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

pub(super) fn message_purged(actor: Actor, id: &Id, line: &Place) -> NewEvent {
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
        let is_all_of_it = matches!(gone, Gone::Session(_));
        let _purging = Counted::purge(self, (!with_copies).then(|| session.clone()));
        let chat = self.clone();
        let done = self
            .write(move |tx| {
                let left = purge(tx, &chat, actor, &gone, with_copies)?;
                Ok((newest(tx)?, left))
            })
            .await?;
        let (seq, left) = done.value;
        let Left {
            copies,
            tasks,
            decisions,
        } = left;
        // Fingerprints of prompts that will not come again.
        lock(&self.inner.known).retain(|(of, _), _| !with_copies && *of != session);
        if is_all_of_it {
            self.inner.claude_plan.forget(&session);
        }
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
                decisions,
            },
        })
    }

    /// For a purge of another service that can reach a conversation.
    pub(in crate::services) fn hold_drafts(&self) -> NoDrafts {
        NoDrafts {
            _held: Counted::purge(self, None),
        }
    }

    /// That nobody is writing where one of these messages is shown.
    pub(in crate::services) fn check_quiet(
        &self,
        db: &impl Rows,
        messages: &[Id],
    ) -> Result<(), ChatError> {
        check_quiet(db, self, messages.iter().map(|it| (A_MESSAGE, it, false)))
    }
}

/// While this is there, nothing is drafted anywhere.
pub(in crate::services) struct NoDrafts {
    _held: Counted,
}

/// What is there when something was deleted.
struct Left {
    /// What can still repeat the text.
    copies: Vec<TextCopy>,
    tasks: TasksPurged,
    decisions: DecisionsPurged,
}

/// Nothing that could see the text begins before a purge is done: a burst begins
/// in a transaction of its own, and a draft waits for this to be over.
///
/// Each of `gone` is a seed for [`reach`], what it is about, and whether what was
/// made from it goes too.
fn check_quiet<'a>(
    db: &impl Rows,
    chat: &Chat,
    gone: impl IntoIterator<Item = (&'static str, &'a Id, bool)>,
) -> Result<(), ChatError> {
    let writing = writing(db, chat)?;
    for (seed, of, with_copies) in gone {
        if !history::shown_in(db, seed, of, with_copies)?.is_disjoint(&writing) {
            return Err(busy());
        }
    }
    Ok(())
}

/// All of it in one transaction.
fn purge(
    tx: &mut WriteTx<'_>,
    chat: &Chat,
    actor: Actor,
    gone: &Gone,
    with_copies: bool,
) -> Result<Left, ChatError> {
    let (seed, of) = gone.seed();
    if let Gone::Session(session) = gone {
        check_session(tx, session)?;
    }
    // What was asked and never decided goes, and the rest with the copies. With
    // each goes what the agents were told of it.
    let asked = decisions::concerned(tx, &gone.asked())?;
    let (forgotten, dropped) = asked.going(with_copies);
    let told = decisions::told_of(tx, &forgotten, None)?;
    let told = told.iter().map(|it| (A_MESSAGE, it, false));
    check_quiet(tx, chat, [(seed, of, with_copies)].into_iter().chain(told))?;

    let mut texts = gone.texts(tx)?;
    let mut is_said = false;
    if let Gone::Session(session) = gone {
        texts.extend(run_titles::forget(tx, actor, session)?);
        is_said = run_titles::can_come(tx, session)?;
    }
    if !texts.is_empty() || is_said {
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
    decisions::forget(tx, actor, &forgotten, &mut texts)?;
    // Also when the session had no text: a plan can be all by hand.
    let (left_without_plan, undecided_plan) = match gone {
        Gone::Session(session) => (
            plan_is_gone(tx, actor, session)?,
            decisions::plan_is_gone(tx, actor, session)?,
        ),
        Gone::Message { .. } => (0, 0),
    };
    // The files that were open beside it say what it was about.
    if let Gone::Session(session) = gone {
        follow::plan_is_gone(tx, actor, session)?;
        texts.extend(forget_session(tx, actor, session)?);
    }
    let its_own = match gone {
        Gone::Session(session) => Some(session),
        Gone::Message { .. } => None,
    };
    // One that no run has got yet is not a record of anything, so it goes too.
    let mut briefs = briefs(tx, gone, &asked)?;
    let listed: Vec<_> = briefs.iter().filter_map(|(_, send)| send.clone()).collect();
    let not_sent = plans_that_wait(tx, its_own, &listed)?;
    briefs.retain(|(_, send)| !not_sent.iter().any(|(it, _)| Some(it) == send.as_ref()));
    texts.extend(not_sent.into_iter().map(|(_, text)| text));
    tx.purge(actor, &texts)?;

    let left = copies(tx, gone)?.into_iter().map(|(copy, _)| copy);
    let mut left: Vec<_> = left.collect();
    let kept = unplaced(tx, &reach(seed, TASK_COPIES), of)?;
    let tasks = TasksPurged {
        suggestions: waiting,
        kept: u32::try_from(kept.len()).unwrap_or(u32::MAX),
        left_without_plan,
    };
    left.extend(kept);
    left.extend(unplaced(tx, &reach(seed, DOCUMENT_COPIES), of)?);
    left.extend(unplaced(tx, COMMENTS, of)?);
    let kept = decisions::copies(tx, &asked, its_own)?;
    let decided = kept.iter().filter(|it| it.kind == "decided").count();
    let decisions = DecisionsPurged {
        dropped,
        kept: u32::try_from(decided).unwrap_or(u32::MAX),
        left_without_plan: undecided_plan,
    };
    // One run can have been given several of all these.
    let briefs = briefs.into_iter().map(|(copy, _)| copy);
    for copy in kept.into_iter().chain(briefs) {
        if !left.contains(&copy) {
            left.push(copy);
        }
    }
    if let Gone::Message { id, .. } = gone {
        left.extend(unplaced(tx, WHOLE_THREAD, id)?);
    }
    Ok(Left {
        copies: left,
        tasks,
        decisions,
    })
}

/// The texts of messages that told agents of a decision, to be deleted with it.
/// Those that are in `texts` go already.
pub(in crate::services) fn purge_told(
    tx: &mut WriteTx<'_>,
    actor: Actor,
    messages: &[Id],
    texts: &mut BTreeSet<ContentId>,
) -> Result<(), ChatError> {
    for message in messages {
        let own = ids(tx, TEXTS, (message.as_str(), ""))?;
        if own.is_subset(texts) {
            continue;
        }
        let line = tx.one(
            "SELECT session_id, thread_id FROM message WHERE id = ?1",
            [message.as_str()],
            |row| Ok((row.get::<_, String>(0)?, row.get::<_, Option<String>>(1)?)),
        )?;
        let Some((session, thread)) = line else {
            continue;
        };
        let line = Place::stored(&session, thread.as_deref())?;
        tx.append(message_purged(actor, message, &line))?;
        texts.extend(own);
    }
    Ok(())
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

/// The instructions of coding runs that can repeat it, each with the send that a run has
/// got them with or is to get them with. None for those that it was started with.
fn briefs(
    db: &impl Rows,
    gone: &Gone,
    asked: &decisions::Concerned,
) -> Result<Vec<(TextCopy, Option<String>)>, ChatError> {
    let (seed, of) = gone.seed();
    let mut briefs = decisions::briefs(db, asked)?;
    for query in [BRIEFS, TASK_BRIEFS] {
        let sql = reach(seed, query);
        briefs.extend(db.rows(&sql, [of.as_str()], |row| Ok((copy(row)?, row.get(3)?)))?);
    }
    Ok(briefs)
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
