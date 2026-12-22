//! Side conversations in a session.
//!
//! A thread branches from a message of the main line or of another thread. What
//! it begins with is not copied: it is the line it branched from, up to that
//! message, and that line's own beginning, and so on up to the main line. Where
//! a thread branched never changes, its parent is always older, and messages are
//! never changed either. So what a thread begins with is the same for ever,
//! whatever becomes of the parent, and nothing can branch from itself.
//!
//! This service has the threads and what state they are in. What is said in them
//! is the business of the chat, which asks here whether something can be said
//! and reads the branches itself.
//!
//! Each command is a method of [`Threads`] that takes who asks for it.
//! [`fork_thread`] works inside the transaction of another command, so that a
//! thread and the first message in it are there together or not at all.

use goober_protocol::message::ErrorBody;
use goober_protocol::thread_merge::MergeMode;
use goober_protocol::threads::{
    ForkThread, ListThreads, RenameThread, Thread, ThreadLimits, ThreadStatus,
};
use goober_protocol::workspace::{ById, Limits, Page, SessionState, Versioned};
use goober_store::{Actor, ContentId, ContentKind, Id, NewEvent, Row, RowChange, Value, WriteTx};

use super::chat::Place;
use super::workspace::{
    FirstWords, Rows, Window, WorkspaceError, first_in_thread, said, same, short, text, versioned,
};
use crate::connection::AppOrigin;
use crate::database::Database;
use crate::registry::Registry;

/// Why a command was not carried out.
pub type ThreadError = WorkspaceError;

/// The commands and queries of this service. Copies are the same service.
#[derive(Clone)]
pub struct Threads {
    database: Database,
    /// Whether what it says about a thread without a title says how it began.
    /// Only to the app, see [`Threads::for_app`].
    first_words: FirstWords,
}

/// A thread to make.
pub struct NewThread {
    /// The line it branches from.
    pub from: Place,
    pub at: BranchPoint,
    pub title: Option<String>,
    /// Who opened it, if it was not the user: `review`.
    pub origin: Option<&'static str>,
}

/// Where in a line a thread branches off.
pub enum BranchPoint {
    /// After this message, which has to be in the line itself.
    Message(Id),
    /// After the last message that is done, or at the very start when there is
    /// none.
    End,
}

/// The depth of a thread is the number of steps up to the main line. The event
/// that made it comes last but one.
fn select(told: FirstWords) -> String {
    let said = if told.is_told() {
        said("t.title_content_id", "t.session_id", "t.id")
    } else {
        "NULL".to_owned()
    };
    format!(
        "SELECT t.id, t.session_id, t.parent_thread_id, t.fork_message_id, fork.placed_seq,
           (WITH RECURSIVE up (id) AS (
              SELECT t.id
              UNION ALL
              SELECT p.parent_thread_id FROM up JOIN thread AS p ON p.id = up.id
                WHERE p.parent_thread_id IS NOT NULL)
            SELECT count(*) FROM up),
           t.title_content_id, title.body, t.status, t.origin, e.ts, t.merge_mode, t.created_seq,
           {said}
         FROM thread AS t
           JOIN events AS e ON e.seq = t.created_seq
           LEFT JOIN message AS fork ON fork.id = t.fork_message_id
           LEFT JOIN content AS title ON title.id = t.title_content_id"
    )
}

/// What `rest` asks for, each with the number of the event that made it.
fn threads(
    db: &impl Rows,
    told: FirstWords,
    rest: &str,
    params: impl rusqlite::Params,
) -> Result<Vec<(i64, Thread)>, ThreadError> {
    let sql = format!("{} {rest}", select(told));
    let mut found = db.rows(&sql, params, |row| Ok((row.get(12)?, thread(row)?)))?;
    if found.iter().any(|(_, it)| it.first_words.is_some()) {
        let handles = "SELECT handle FROM agent WHERE handle IS NOT NULL";
        let handles: Vec<String> = db.rows(handles, [], |row| row.get(0))?;
        for (_, it) in &mut found {
            let said = it.first_words.take();
            it.first_words = said.and_then(|said| first_in_thread(&said, &handles));
        }
    }
    Ok(found)
}

/// `first_words` has all that was said, as far as it was read.
fn thread(row: &Row<'_>) -> rusqlite::Result<Thread> {
    let status: String = row.get(8)?;
    let mode: Option<String> = row.get(11)?;
    Ok(Thread {
        id: row.get(0)?,
        session_id: row.get(1)?,
        parent_thread_id: row.get(2)?,
        fork_message_id: row.get(3)?,
        fork_place: row.get::<_, Option<i64>>(4)?.map(i64::unsigned_abs),
        depth: row.get(5)?,
        title: text(row, 6, 7)?,
        first_words: row.get(13)?,
        // The schema allows no other, and a later one is not open.
        status: ThreadStatus::from_name(&status).unwrap_or(ThreadStatus::Discarded),
        merge_mode: mode.as_deref().and_then(MergeMode::from_name),
        origin: row.get(9)?,
        created_at: row.get(10)?,
    })
}

impl Threads {
    pub(crate) fn new(database: Database) -> Self {
        Self {
            database,
            first_words: FirstWords::UNTOLD,
        }
    }

    /// The same service, whose answers also say how a thread without a title
    /// began. As with the sessions, it takes a request of the app.
    pub(super) fn for_app(&self, origin: &AppOrigin) -> Self {
        Self {
            first_words: FirstWords::for_app(origin),
            ..self.clone()
        }
    }

    pub async fn fork(
        &self,
        actor: Actor,
        params: ForkThread,
    ) -> Result<Versioned<Thread>, ThreadError> {
        self.write(move |tx| {
            let session = Id::parse(&params.session_id).map_err(|_| no_session())?;
            let parent = params.parent_thread_id.as_deref().map(parse).transpose()?;
            let at = Id::parse(&params.at_message_id).map_err(|_| no_message())?;
            let new = NewThread {
                from: Place {
                    session,
                    thread: parent,
                },
                at: BranchPoint::Message(at),
                title: params.title,
                origin: None,
            };
            let id = fork_thread(tx, actor, new)?;
            versioned(tx, find(tx, &id)?)
        })
        .await
    }

    pub async fn thread(&self, id: String) -> Result<Versioned<Thread>, ThreadError> {
        let id = parse(&id)?;
        let told = self.first_words;
        let job = move |r: &goober_store::Reader<'_>| versioned(r, look_up(r, &id, told)?);
        self.database.run(move |store| store.read(job)).await
    }

    /// The threads of a session, in the order in which they branched off. With
    /// `closed` also those that were merged, let go or handed off.
    pub async fn threads(
        &self,
        params: ListThreads,
        closed: bool,
    ) -> Result<Page<Thread>, ThreadError> {
        let window = Window::new(params.after, params.limit);
        let session = Id::parse(&params.session_id).map_err(|_| no_session())?;
        let told = self.first_words;
        let job = move |r: &goober_store::Reader<'_>| {
            session_state(r, &session)?;
            let rest = "WHERE t.session_id = ?1 AND t.created_seq > ?2
                          AND (?4 OR t.status IN ('open', 'parked'))
                        ORDER BY t.created_seq LIMIT ?3";
            let of = (session.as_str(), window.after(), window.rows(), closed);
            window.page(r, threads(r, told, rest, of)?)
        };
        self.database.run(move |store| store.read(job)).await
    }

    /// Put a thread aside. Nothing can be sent in it until it is open again, and
    /// what waits there goes on waiting. Replies to what had its turn already
    /// are written to their end, because the user asked for them; stopping them
    /// is a command of its own. The threads that branched from it are not
    /// touched.
    pub async fn park(&self, actor: Actor, id: String) -> Result<Versioned<Thread>, ThreadError> {
        self.set_aside(actor, id, ThreadStatus::Parked).await
    }

    /// The opposite. It sends nothing: what waited there has its turn when the
    /// user says something new in the thread, or asks for it.
    pub async fn reopen(&self, actor: Actor, id: String) -> Result<Versioned<Thread>, ThreadError> {
        self.set_aside(actor, id, ThreadStatus::Open).await
    }

    async fn set_aside(
        &self,
        actor: Actor,
        id: String,
        to: ThreadStatus,
    ) -> Result<Versioned<Thread>, ThreadError> {
        let told = self.first_words;
        self.write(move |tx| {
            let id = parse(&id)?;
            let now = find(tx, &id)?;
            if now.status.is_closed() {
                return Err(is_closed());
            }
            if now.status != to {
                let kind = match to {
                    ThreadStatus::Parked => "thread.parked",
                    _ => "thread.reopened",
                };
                let session = Id::parse(&now.session_id)?;
                let row = [("status", to.as_str().into()), ("updated_seq", Value::SEQ)];
                tx.append(
                    NewEvent::new(actor, kind, "thread", &id)
                        .data("session_id", &session)
                        .row(RowChange::update("thread", [("id", (&id).into())], row)),
                )?;
            }
            versioned(tx, look_up(tx, &id, told)?)
        })
        .await
    }

    /// Also of one that is over. Agents that were told its title when it came
    /// back go on seeing the one it had then. The old title is kept like every
    /// text that was replaced, until the session is purged.
    pub async fn rename(
        &self,
        actor: Actor,
        params: RenameThread,
    ) -> Result<Versioned<Thread>, ThreadError> {
        let told = self.first_words;
        self.write(move |tx| {
            let new = short("title", &params.title, Limits::TITLE)?;
            let id = parse(&params.id)?;
            let now = find(tx, &id)?;
            if !same(now.title.as_ref(), new.as_deref()) {
                let session = Id::parse(&now.session_id)?;
                let old = title_id(tx, &id)?;
                let new = new.map(|new| tx.text(ContentKind::TITLE, new));
                let set = [
                    ("title_content_id", new.as_ref().into()),
                    ("updated_seq", Value::SEQ),
                ];
                tx.append(
                    NewEvent::new(actor, "thread.renamed", "thread", &id)
                        .data("session_id", &session)
                        .data("title_content_id", new.as_ref())
                        .data("previous_title_content_id", old.as_ref())
                        .row(RowChange::update("thread", [("id", (&id).into())], set)),
                )?;
            }
            versioned(tx, look_up(tx, &id, told)?)
        })
        .await
    }

    async fn write<T: Send + 'static>(
        &self,
        job: impl FnOnce(&mut WriteTx<'_>) -> Result<T, ThreadError> + Send + 'static,
    ) -> Result<T, ThreadError> {
        let done = self.database.run(move |store| store.write(job)).await?;
        Ok(done.value)
    }
}

/// Make a thread, as part of a command. Nothing is sent by it, so it needs no
/// limits and nobody who could answer.
pub fn fork_thread(tx: &mut WriteTx<'_>, actor: Actor, new: NewThread) -> Result<Id, ThreadError> {
    let NewThread {
        from,
        at,
        title,
        origin,
    } = new;
    let title = short("title", title.as_deref().unwrap_or_default(), Limits::TITLE)?;
    if session_state(tx, &from.session)? != SessionState::Open {
        return Err(ThreadError::refused(
            "session_closed",
            "the session is closed",
        ));
    }
    if let Some(parent) = &from.thread {
        let parent = find_in(tx, &from.session, parent)?;
        // Branching adds nothing to the parent, so a parked one is as good. One
        // that is over could not be gone back to from here.
        if parent.status.is_closed() {
            return Err(is_closed());
        }
        if parent.depth >= ThreadLimits::DEPTH {
            return Err(ThreadError::refused(
                "thread_depth_limit",
                format!(
                    "threads can branch from threads {} levels deep",
                    ThreadLimits::DEPTH
                ),
            ));
        }
    }
    let at = match at {
        BranchPoint::Message(message) => {
            check_branch_point(tx, &from, &message)?;
            Some(message)
        }
        BranchPoint::End => last_branch_point(tx, &from)?,
    };

    let id = Id::new();
    let title = title.map(|title| tx.text(ContentKind::TITLE, title));
    tx.append(
        NewEvent::new(actor, "thread.forked", "thread", &id)
            .data("session_id", &from.session)
            .data("parent_thread_id", from.thread.as_ref())
            .data("fork_message_id", at.as_ref())
            .row(RowChange::insert(
                "thread",
                [("id", (&id).into())],
                [
                    ("session_id", (&from.session).into()),
                    ("parent_thread_id", from.thread.as_ref().into()),
                    ("fork_message_id", at.as_ref().into()),
                    ("title_content_id", title.as_ref().into()),
                    ("status", ThreadStatus::Open.as_str().into()),
                    ("origin", origin.into()),
                    ("created_seq", Value::SEQ),
                    ("updated_seq", Value::SEQ),
                ],
            )),
    )?;
    Ok(id)
}

/// A thread can branch from everything that agents are shown: messages, also
/// those that were purged since, notes of the app, and replies that broke off
/// with some text.
fn check_branch_point(db: &impl Rows, from: &Place, message: &Id) -> Result<(), ThreadError> {
    let found = db.one(
        "SELECT thread_id, placed_seq, body_content_id IS NOT NULL FROM message
         WHERE id = ?1 AND session_id = ?2",
        [message.as_str(), from.session.as_str()],
        |row| {
            Ok((
                row.get::<_, Option<String>>(0)?,
                row.get::<_, Option<i64>>(1)?,
                row.get::<_, bool>(2)?,
            ))
        },
    )?;
    let (thread, place, has_text) = found.ok_or_else(no_message)?;
    if thread.as_deref() != from.thread.as_ref().map(Id::as_str) {
        return Err(ThreadError::refused(
            "branch_point_not_in_thread",
            "the message is in another line; branch from the one it was written in",
        ));
    }
    let unfinished = unfinished(db, from)?;
    if place.is_none_or(|place| unfinished.is_some_and(|it| it <= place)) {
        return Err(ThreadError::refused(
            "branch_point_not_ready",
            "the message waits for its turn, or something up to it is still being written",
        ));
    }
    if !has_text {
        return Err(ThreadError::refused(
            "branch_point_empty",
            "the reply ended before its first word; branch from the message before it",
        ));
    }
    Ok(())
}

/// The place of the first reply in a line that is still being written. It has its
/// place from the start and its text only at the end. So a thread that began with
/// this place, or a later one, would begin with one thing now and with another
/// once the reply is done.
fn unfinished(db: &impl Rows, line: &Place) -> Result<Option<i64>, ThreadError> {
    let found = db.one(
        "SELECT min(placed_seq) FROM message
         WHERE session_id = ?1 AND thread_id IS ?2 AND state = 'streaming'",
        (line.session.as_str(), line.thread.as_ref().map(Id::as_str)),
        |row| row.get::<_, Option<i64>>(0),
    )?;
    Ok(found.flatten())
}

fn last_branch_point(db: &impl Rows, from: &Place) -> Result<Option<Id>, ThreadError> {
    let before = unfinished(db, from)?.unwrap_or(i64::MAX);
    let last = db.one(
        "SELECT id FROM message
         WHERE session_id = ?1 AND thread_id IS ?2 AND placed_seq < ?3
           AND body_content_id IS NOT NULL
         ORDER BY placed_seq DESC LIMIT 1",
        (
            from.session.as_str(),
            from.thread.as_ref().map(Id::as_str),
            before,
        ),
        |row| row.get::<_, String>(0),
    )?;
    Ok(last.map(|last| Id::parse(&last)).transpose()?)
}

/// The id of the text that a thread is called.
pub(super) fn title_id(db: &impl Rows, id: &Id) -> Result<Option<ContentId>, ThreadError> {
    let found = db.one(
        "SELECT title_content_id FROM thread WHERE id = ?1",
        [id.as_str()],
        |row| row.get::<_, Option<String>>(0),
    )?;
    let title = found.flatten();
    Ok(title.map(|title| ContentId::parse(&title)).transpose()?)
}

/// For a command that decides something. No decision needs the first words.
pub fn find(db: &impl Rows, id: &Id) -> Result<Thread, ThreadError> {
    look_up(db, id, FirstWords::UNTOLD)
}

/// For an answer.
pub(super) fn look_up(db: &impl Rows, id: &Id, told: FirstWords) -> Result<Thread, ThreadError> {
    let found = threads(db, told, "WHERE t.id = ?1", [id.as_str()])?;
    let (_, thread) = found.into_iter().next().ok_or_else(no_thread)?;
    Ok(thread)
}

/// The threads that a query gives the ids of, in the order in which they
/// branched off, for an answer.
pub(super) fn find_all(
    db: &impl Rows,
    told: FirstWords,
    ids: &str,
    params: impl rusqlite::Params,
) -> Result<Vec<Thread>, ThreadError> {
    let rest = format!("WHERE t.id IN ({ids}) ORDER BY t.created_seq");
    let found = threads(db, told, &rest, params)?;
    Ok(found.into_iter().map(|(_, thread)| thread).collect())
}

/// A thread of this session, and of no other.
fn find_in(db: &impl Rows, session: &Id, id: &Id) -> Result<Thread, ThreadError> {
    let found = find(db, id)?;
    match found.session_id == session.as_str() {
        true => Ok(found),
        false => Err(no_thread()),
    }
}

/// Whether there is such a line. The main line of a session always is.
pub(super) fn check_exists(db: &impl Rows, line: &Place) -> Result<(), ThreadError> {
    match &line.thread {
        Some(thread) => find_in(db, &line.session, thread).map(drop),
        None => Ok(()),
    }
}

/// Whether something can be said in this line, as far as its thread goes.
pub(super) fn check_open(db: &impl Rows, line: &Place) -> Result<(), ThreadError> {
    let Some(thread) = &line.thread else {
        return Ok(());
    };
    match find_in(db, &line.session, thread)?.status {
        ThreadStatus::Open => Ok(()),
        ThreadStatus::Parked => Err(ThreadError::refused(
            "thread_parked",
            "the thread is parked; open it again first",
        )),
        _ => Err(is_closed()),
    }
}

pub(super) fn session_state(db: &impl Rows, session: &Id) -> Result<SessionState, ThreadError> {
    let state = db.one(
        "SELECT state FROM session WHERE id = ?1 AND kind = 'chat'",
        [session.as_str()],
        |row| row.get::<_, String>(0),
    )?;
    let state = state.ok_or_else(no_session)?;
    // The schema allows no other, and a later one is not open.
    Ok(SessionState::from_name(&state).unwrap_or(SessionState::Closed))
}

/// The id of a thread that a client sent.
pub(super) fn parse(id: &str) -> Result<Id, ThreadError> {
    Id::parse(id).map_err(|_| no_thread())
}

fn no_thread() -> ThreadError {
    ThreadError::refused("thread_not_found", "there is no such thread here")
}

fn no_session() -> ThreadError {
    ThreadError::refused("session_not_found", "there is no such session")
}

fn no_message() -> ThreadError {
    ThreadError::refused("message_not_found", "there is no such message here")
}

pub(super) fn is_closed() -> ThreadError {
    ThreadError::refused(
        "thread_closed",
        "the thread was merged, let go or handed off",
    )
}

/// Everything the app can ask this service for. The app acts for the user.
#[rustfmt::skip]
pub(super) fn register(registry: &mut Registry, threads: &Threads) {
    const USER: Actor = Actor::User;
    let mut on = Methods { registry, threads: threads.clone() };

    on.add("thread.fork", |it, p: ForkThread| async move { it.fork(USER, p).await });
    on.add("thread.get", |it, p: ById| async move { it.thread(p.id).await });
    on.add("thread.list", |it, p: ListThreads| async move { it.threads(p, true).await });
    on.add("thread.list_open", |it, p: ListThreads| async move { it.threads(p, false).await });
    on.add("thread.park", |it, p: ById| async move { it.park(USER, p.id).await });
    on.add("thread.rename", |it, p: RenameThread| async move { it.rename(USER, p).await });
    on.add("thread.reopen", |it, p: ById| async move { it.reopen(USER, p.id).await });
}

struct Methods<'a> {
    registry: &'a mut Registry,
    threads: Threads,
}

impl Methods<'_> {
    fn add<P, R, F, Fut>(&mut self, name: &'static str, job: F)
    where
        P: serde::de::DeserializeOwned + Send + 'static,
        R: serde::Serialize,
        F: Fn(Threads, P) -> Fut + Send + Sync + 'static,
        Fut: Future<Output = Result<R, ThreadError>> + Send + 'static,
    {
        let threads = self.threads.clone();
        self.registry
            .method(name, move |origin: AppOrigin, params: P| {
                let done = job(threads.for_app(&origin), params);
                async move { done.await.map_err(ErrorBody::from) }
            });
    }
}

#[cfg(test)]
#[path = "first_words_tests.rs"]
mod tests;
