//! Ending a thread.
//!
//! What came out of it goes back as a recap or as a whole, or on to a session of
//! its own as a note. Or the user lets the thread go. Whatever it is, the user
//! has seen it first: where it goes, which threads stay behind, the text, and
//! what a draft of that text can cost. [`ThreadMerges::confirm`] is told what
//! the user saw, and does nothing if it is not so any more.
//!
//! **Where it goes.** To the line that the thread branched from and never past
//! it, so to get to the main line from further down takes one merge for each
//! level. If that line is a thread that is over, it goes to the nearest one
//! above that is not, or to the main line.
//!
//! **All or nothing.** One transaction writes the message and ends the thread.
//! Nothing else changes: no message is moved or edited, threads that branched
//! from this one stay as they are, and no agent is asked anything. What came
//! back is one more message in a conversation, which Goober signs, and the next
//! reply there is written with it.
//!
//! **Nobody is writing.** A reply has its place from the moment it begins, and
//! its text only at the end. A merge in the meantime would have its place after
//! the reply, and agents would be shown first the one and then, before it, the
//! other. So it waits until the line it goes to is done. The same is true of the
//! thread itself, because what comes back has to be all there is.
//!
//! This is for the user's own click. Nothing that acts for the user may be given
//! it, because text that agents wrote goes into a conversation here.

use std::collections::hash_map::RandomState;
use std::hash::BuildHasher;
use std::sync::Arc;

use goober_chat::thread_merge::{HANDOFF_INSTRUCTION, RECAP_INSTRUCTION, VERSION};
use goober_protocol::chat::ChatLimits;
use goober_protocol::message::ErrorBody;
use goober_protocol::thread_merge::{
    ConfirmHow, ConfirmMerge, DraftKind, DraftMerge, DraftPrices, MergeDraft, MergeMode,
    MergePreview, Merged,
};
use goober_protocol::threads::{Thread, ThreadStatus};
use goober_protocol::workspace::{ById, CreateSession, SessionState, Versioned};
use goober_store::{
    Actor, ContentId, ContentKind, Id, NewEvent, Reader, RowChange, StoreError, Value, WriteTx,
};

use super::chat::{Chat, Draft, DraftPurpose, Place, Shown, changed_since, merges, stored_message};
use super::decisions;
use super::tasks;
use super::threads::{find, find_all, is_closed, look_up, parse, session_state, title_id};
use super::workspace::{FirstWords, Rows, WorkspaceError, create_session, participants, versioned};
use crate::connection::AppOrigin;
use crate::database::Database;
use crate::registry::Registry;

/// Why a command was not carried out.
pub type MergeError = WorkspaceError;

/// The commands and queries of this service. Copies are the same service.
#[derive(Clone)]
pub struct ThreadMerges {
    database: Database,
    chat: Chat,
    drafts: Arc<Drafts>,
    /// As with [`Threads`](super::threads::Threads): only the app is told.
    first_words: FirstWords,
}

/// Tells whether a text is a draft that this engine gave out, without keeping
/// it: the id of a draft is a code of its text under a key that nobody else has.
pub(super) struct Drafts {
    key: RandomState,
    /// Changes with the key, so that the ids of an earlier engine are known for
    /// what they are.
    engine: Id,
}

impl Drafts {
    pub(super) fn new() -> Self {
        Self {
            key: RandomState::new(),
            engine: Id::new(),
        }
    }

    fn id(&self, thread: &Id, text: &str, seq: u64) -> String {
        let code = self.key.hash_one((thread.as_str(), text));
        format!("{}-{seq}-{code:016x}", self.engine)
    }

    /// Whether the user changed a draft before confirming it. None when that
    /// cannot be told, or when there was none.
    fn edited(&self, draft: Option<&str>, thread: &Id, text: &str) -> Option<bool> {
        let draft = draft.filter(|draft| draft.starts_with(self.engine.as_str()))?;
        Some(draft != self.id(thread, text, seq_of(draft)?))
    }
}

/// The last event before what a draft was made from.
fn seq_of(draft: &str) -> Option<u64> {
    draft.split('-').nth(1)?.parse().ok()
}

/// Where the result of a thread goes.
pub(super) struct Route {
    pub into: Place,
    /// The line it branched from is over.
    pub rerouted: bool,
}

/// What a thread leaves in another line or session, beside its text.
struct Arrival {
    kind: &'static str,
    place: Place,
    body: ContentId,
}

impl ThreadMerges {
    pub(crate) fn new(database: Database, chat: Chat) -> Self {
        Self {
            database,
            chat,
            drafts: Arc::new(Drafts::new()),
            first_words: FirstWords::UNTOLD,
        }
    }

    fn for_app(&self, origin: &AppOrigin) -> Self {
        Self {
            first_words: FirstWords::for_app(origin),
            ..self.clone()
        }
    }

    /// What ending this thread now would do, and what a draft costs.
    pub async fn preview(&self, id: String) -> Result<Versioned<MergePreview>, MergeError> {
        let id = parse(&id)?;
        let told = self.first_words;
        let job = move |r: &Reader<'_>| versioned(r, preview(r, &id, told)?);
        let mut preview = self.read(job).await?;
        let found = &mut preview.value;
        if found.messages > 0 {
            let place = place(&found.thread)?;
            let instructions = [RECAP_INSTRUCTION, HANDOFF_INSTRUCTION];
            let prices = self.chat.draft_prices(place, instructions).await?;
            found.draft = prices.map(|costs| {
                let [recap, handoff] = costs.micro_usd;
                DraftPrices {
                    agent_id: costs.agent.to_string(),
                    recap_micro_usd: recap,
                    handoff_micro_usd: handoff,
                    on_plan: costs.on_plan,
                }
            });
        }
        Ok(preview)
    }

    /// Let the agent that spoke last write a proposal. It is given back and kept
    /// nowhere. It counts like a reply, except that nobody is asked about it: the
    /// user has seen what it can cost, and if it is more by now it is not sent.
    pub async fn draft(&self, params: DraftMerge) -> Result<Versioned<MergeDraft>, MergeError> {
        let id = parse(&params.id)?;
        let of = id.clone();
        let place = self.read(move |r| place(&ready(r, &of)?)).await?;
        let (purpose, instruction) = match params.kind {
            DraftKind::Recap => (DraftPurpose::Recap, RECAP_INSTRUCTION),
            DraftKind::Handoff => (DraftPurpose::Handoff, HANDOFF_INSTRUCTION),
        };
        let draft = Draft {
            place,
            purpose,
            agent: None,
            instruction: instruction.to_owned(),
            shown: Shown::of(params.shown_micro_usd, params.shown_on_plan),
            model: None,
        };
        let done = self.chat.draft(draft).await?;
        Ok(Versioned {
            seq: done.seq,
            value: MergeDraft {
                draft_id: self.drafts.id(&id, &done.text, done.seq),
                agent_id: done.agent.to_string(),
                text: done.text,
                complete: done.complete,
                problem: done.problem,
            },
        })
    }

    /// End a thread in the way that the user confirmed.
    pub async fn confirm(
        &self,
        actor: Actor,
        params: ConfirmMerge,
    ) -> Result<Versioned<Merged>, MergeError> {
        let drafts = Arc::clone(&self.drafts);
        let told = self.first_words;
        self.write(move |tx| {
            let mut merged = confirm(tx, actor, &drafts, params)?;
            merged.thread = look_up(tx, &parse(&merged.thread.id)?, told)?;
            versioned(tx, merged)
        })
        .await
    }

    /// End a thread without a result. Its messages stay, and so do the threads
    /// that branched from it. Letting it go again is no error.
    pub async fn discard(&self, actor: Actor, id: String) -> Result<Versioned<Thread>, MergeError> {
        let told = self.first_words;
        self.write(move |tx| {
            let id = parse(&id)?;
            discard(tx, actor, &id)?;
            versioned(tx, look_up(tx, &id, told)?)
        })
        .await
    }

    async fn read<T: Send + 'static>(
        &self,
        job: impl FnOnce(&Reader<'_>) -> Result<T, MergeError> + Send + 'static,
    ) -> Result<T, MergeError> {
        self.database.run(move |store| store.read(job)).await
    }

    async fn write<T: Send + 'static>(
        &self,
        job: impl FnOnce(&mut WriteTx<'_>) -> Result<T, MergeError> + Send + 'static,
    ) -> Result<T, MergeError> {
        let done = self.database.run(move |store| store.write(job)).await?;
        Ok(done.value)
    }
}

/// [`ThreadMerges::confirm`] in one transaction.
pub(super) fn confirm(
    tx: &mut WriteTx<'_>,
    actor: Actor,
    drafts: &Drafts,
    params: ConfirmMerge,
) -> Result<Merged, MergeError> {
    let id = parse(&params.id)?;
    let thread = ready(tx, &id)?;
    let here = place(&thread)?;
    let draft = match &params.how {
        ConfirmHow::Recap(it) => it.draft_id.as_deref(),
        ConfirmHow::Handoff(it) => it.draft_id.as_deref(),
        ConfirmHow::Full(_) => None,
    };
    // A draft can repeat what was deleted after it was made, however new the
    // preview beside it is.
    let seq = draft.and_then(seq_of).unwrap_or(params.seq);
    if changed_since(tx, &here, seq.min(params.seq))? {
        return Err(MergeError::refused(
            "merge_stale",
            "something in the thread has changed since; look at it again",
        ));
    }
    let message = match params.how {
        ConfirmHow::Recap(it) => {
            let edited = drafts.edited(it.draft_id.as_deref(), &id, &it.text);
            let route = target(tx, &id, it.into_thread_id.as_deref())?;
            let body = confirmed(tx, ContentKind::RECAP, it.text)?;
            come_back(tx, actor, &thread, route, MergeMode::Recap, body, edited)?
        }
        ConfirmHow::Full(it) => {
            let route = target(tx, &id, it.into_thread_id.as_deref())?;
            // It has no text of its own, see `chat::merges`.
            let body = tx.text(ContentKind::RECAP, "");
            come_back(tx, actor, &thread, route, MergeMode::Full, body, None)?
        }
        ConfirmHow::Handoff(it) => {
            let edited = drafts.edited(it.draft_id.as_deref(), &id, &it.text);
            hand_off(tx, actor, &thread, it.text, it.title, edited)?
        }
    };
    Ok(Merged {
        thread: find(tx, &id)?,
        message: stored_message(tx, &message)?.value,
    })
}

/// [`ThreadMerges::discard`] in one transaction.
pub(super) fn discard(tx: &mut WriteTx<'_>, actor: Actor, id: &Id) -> Result<(), MergeError> {
    let now = find(tx, id)?;
    if now.status != ThreadStatus::Discarded {
        let thread = open_and_quiet(tx, now)?;
        let session = Id::parse(&thread.session_id)?;
        let over = ThreadStatus::Discarded;
        tx.append(
            NewEvent::new(actor, "thread.discarded", "thread", id)
                .data("session_id", &session)
                .data("outcome", over.as_str())
                .row(is_over(id, over, None)),
        )?;
        tasks::thread_let_go(tx, actor, id)?;
        decisions::thread_let_go(tx, actor, id)?;
    }
    Ok(())
}

fn preview(db: &impl Rows, id: &Id, told: FirstWords) -> Result<MergePreview, MergeError> {
    let thread = look_up(db, id, told)?;
    if thread.status.is_closed() {
        return Err(is_closed());
    }
    let here = place(&thread)?;
    let route = route(db, id)?;
    let size = merges::size(db, &here)?;
    let waiting = db.one(
        "SELECT count(*) FROM message
         WHERE session_id = ?1 AND thread_id = ?2 AND state = 'queued' AND purged = 0",
        [here.session.as_str(), id.as_str()],
        |row| row.get(0),
    )?;
    let busy = match (is_writing(db, &here)?, is_writing(db, &route.into)?) {
        (true, _) => Some("thread_busy"),
        (false, true) => Some("merge_target_busy"),
        (false, false) => None,
    };
    // Those whose result would come here as things are. That can be through
    // threads that are over.
    let open_children = find_all(
        db,
        told,
        "WITH RECURSIVE behind (id) AS (
           SELECT id FROM thread WHERE parent_thread_id = ?1
           UNION ALL
           SELECT t.id FROM behind AS b JOIN thread AS p ON p.id = b.id
             JOIN thread AS t ON t.parent_thread_id = p.id
           WHERE p.status NOT IN ('open', 'parked'))
         SELECT b.id FROM behind AS b JOIN thread AS o ON o.id = b.id
           WHERE o.status IN ('open', 'parked')",
        [id.as_str()],
    )?;
    let into = route.into.thread.as_ref();
    Ok(MergePreview {
        into: into.map(|into| look_up(db, into, told)).transpose()?,
        rerouted: route.rerouted,
        open_children,
        messages: size.messages,
        tokens: size.tokens,
        waiting: waiting.unwrap_or(0),
        busy: busy.map(str::to_owned),
        draft: None,
        thread,
    })
}

/// A thread that can be ended now and has something to bring back.
fn ready(db: &impl Rows, id: &Id) -> Result<Thread, MergeError> {
    let thread = open_and_quiet(db, find(db, id)?)?;
    let here = place(&thread)?;
    if session_state(db, &here.session)? != SessionState::Open {
        return Err(MergeError::refused(
            "session_closed",
            "the session is closed",
        ));
    }
    if merges::size(db, &here)?.messages == 0 {
        return Err(MergeError::refused(
            "thread_empty",
            "nothing has been said in the thread",
        ));
    }
    Ok(thread)
}

fn open_and_quiet(db: &impl Rows, thread: Thread) -> Result<Thread, MergeError> {
    if thread.status.is_closed() {
        return Err(is_closed());
    }
    if is_writing(db, &place(&thread)?)? {
        return Err(MergeError::refused(
            "thread_busy",
            "an agent is writing in the thread; wait or stop it first",
        ));
    }
    Ok(thread)
}

fn place(thread: &Thread) -> Result<Place, MergeError> {
    Ok(Place {
        session: Id::parse(&thread.session_id)?,
        thread: Some(Id::parse(&thread.id)?),
    })
}

fn is_writing(db: &impl Rows, line: &Place) -> Result<bool, StoreError> {
    let burst = db.one(
        "SELECT 1 FROM burst
         WHERE session_id = ?1 AND thread_id IS ?2 AND state IN ('running', 'waiting')",
        (line.session.as_str(), line.thread.as_ref().map(Id::as_str)),
        |_| Ok(()),
    )?;
    Ok(burst.is_some())
}

/// The nearest line above a thread that is not over.
pub(super) fn route(db: &impl Rows, thread: &Id) -> Result<Route, MergeError> {
    let found = db.one(
        "WITH RECURSIVE up (session_id, id, steps) AS (
           SELECT session_id, parent_thread_id, 0 FROM thread WHERE id = ?1
           UNION ALL
           SELECT t.session_id, t.parent_thread_id, up.steps + 1
             FROM up JOIN thread AS t ON t.id = up.id)
         SELECT up.session_id, up.id, up.steps > 0
         FROM up LEFT JOIN thread AS t ON t.id = up.id
         WHERE up.id IS NULL OR t.status IN ('open', 'parked')
         ORDER BY up.steps LIMIT 1",
        [thread.as_str()],
        |row| {
            Ok((
                row.get::<_, String>(0)?,
                row.get::<_, Option<String>>(1)?,
                row.get::<_, bool>(2)?,
            ))
        },
    )?;
    // Every way up ends in the main line.
    let (session, into, rerouted) = found.ok_or_else(is_closed)?;
    Ok(Route {
        into: Place {
            session: Id::parse(&session)?,
            thread: into.map(|into| Id::parse(&into)).transpose()?,
        },
        rerouted,
    })
}

/// The way up, if it still leads where the user was told.
fn target(db: &impl Rows, thread: &Id, told: Option<&str>) -> Result<Route, MergeError> {
    let route = route(db, thread)?;
    if route.into.thread.as_ref().map(Id::as_str) != told {
        return Err(MergeError::refused(
            "merge_target_changed",
            "it would go somewhere else by now; look at it again",
        ));
    }
    if is_writing(db, &route.into)? {
        return Err(MergeError::refused(
            "merge_target_busy",
            "an agent is writing where this goes; wait or stop it first",
        ));
    }
    Ok(route)
}

/// The text that the user confirmed. The rules are those of a message.
fn confirmed(
    tx: &mut WriteTx<'_>,
    kind: ContentKind,
    text: String,
) -> Result<ContentId, MergeError> {
    if text.trim().is_empty() {
        return Err(MergeError::refused(
            "message_empty",
            "text: there has to be some",
        ));
    }
    if text.chars().nth(ChatLimits::MESSAGE).is_some() {
        return Err(MergeError::refused(
            "text_too_long",
            format!("text: at most {} characters", ChatLimits::MESSAGE),
        ));
    }
    Ok(tx.text(kind, text))
}

/// The event that ends a thread and puts its result somewhere. It has all that
/// the header above the result says, so that nothing later changes it. Returns
/// the new message.
fn ended(
    tx: &WriteTx<'_>,
    event: NewEvent,
    thread: &Thread,
    over: (ThreadStatus, MergeMode),
    arrival: Arrival,
    edited: Option<bool>,
) -> Result<(NewEvent, Id), MergeError> {
    let here = place(thread)?;
    let id = Id::parse(&thread.id)?;
    let message = Id::new();
    let (status, mode) = over;
    let messages = merges::size(tx, &here)?.messages;
    let event = event
        .data("session_id", &here.session)
        .data("mode", mode.as_str())
        .data("outcome", status.as_str())
        .data("draft_edited", edited)
        .data("header_version", i64::from(VERSION))
        .data("title_content_id", title_id(tx, &id)?.as_ref())
        .data("messages", i64::from(messages))
        .data("message_id", &message)
        .data("into_session_id", &arrival.place.session)
        .data("into_thread_id", arrival.place.thread.as_ref())
        .row(RowChange::insert(
            "message",
            [("id", (&message).into())],
            [
                ("session_id", (&arrival.place.session).into()),
                ("thread_id", arrival.place.thread.as_ref().into()),
                ("kind", arrival.kind.into()),
                // Goober signs it. Who wrote what is inside is in there.
                ("author", "system".into()),
                ("source_thread_id", (&id).into()),
                ("body_content_id", (&arrival.body).into()),
                ("state", "complete".into()),
                ("created_seq", Value::SEQ),
                ("placed_seq", Value::SEQ),
            ],
        ))
        .row(is_over(&id, status, Some(mode)));
    Ok((event, message))
}

fn is_over(id: &Id, status: ThreadStatus, mode: Option<MergeMode>) -> RowChange {
    RowChange::update(
        "thread",
        [("id", id.into())],
        [
            ("status", status.as_str().into()),
            ("merge_mode", mode.map(MergeMode::as_str).into()),
            ("updated_seq", Value::SEQ),
        ],
    )
}

/// Returns the new message.
fn come_back(
    tx: &mut WriteTx<'_>,
    actor: Actor,
    thread: &Thread,
    route: Route,
    mode: MergeMode,
    body: ContentId,
    edited: Option<bool>,
) -> Result<Id, MergeError> {
    let id = Id::parse(&thread.id)?;
    let number = |line: Option<&Id>| line.map(|line| merges::number(tx, line)).transpose();
    let parent = thread.parent_thread_id.as_deref();
    let parent = parent.map(Id::parse).transpose()?;
    let (from, into) = (
        number(parent.as_ref())?,
        number(route.into.thread.as_ref())?,
    );
    // Counts what agents are shown there. Nothing can come between these any
    // more.
    let fork = tx.one(
        "SELECT count(*) FROM message AS f JOIN message AS m ON m.session_id = f.session_id
           AND m.thread_id IS f.thread_id AND m.placed_seq <= f.placed_seq
         WHERE f.id = ?1 AND m.body_content_id IS NOT NULL",
        [thread.fork_message_id.as_deref()],
        |row| row.get::<_, i64>(0),
    )?;
    let fork = fork.filter(|_| thread.fork_message_id.is_some());
    let event = NewEvent::new(actor, "thread.merged", "thread", &id)
        .data("from_number", from)
        .data("fork_number", fork)
        .data("rerouted", route.rerouted)
        .data("into_number", into);
    let arrival = Arrival {
        kind: "merge",
        place: route.into,
        body,
    };
    let over = (ThreadStatus::Merged, mode);
    let (event, message) = ended(tx, event, thread, over, arrival, edited)?;
    tx.append(event)?;
    Ok(message)
}

/// The same for a thread that goes on in a session of its own, with the agents
/// that are here. Nobody there is asked anything yet.
fn hand_off(
    tx: &mut WriteTx<'_>,
    actor: Actor,
    thread: &Thread,
    text: String,
    title: Option<String>,
    edited: Option<bool>,
) -> Result<Id, MergeError> {
    let id = Id::parse(&thread.id)?;
    let session = Id::parse(&thread.session_id)?;
    let all = participants(tx, &session)?.ok_or_else(is_closed)?;
    let agents = all.agents.iter().filter(|agent| !agent.archived);
    let agents: Vec<_> = agents.map(|agent| agent.id.to_string()).collect();
    let lead = all.lead.map(|lead| lead.to_string());
    let new = CreateSession {
        project_id: all.project.to_string(),
        title,
        lead: lead.filter(|lead| agents.contains(lead)),
        agents: Some(agents),
    };
    let new = create_session(tx, actor, &new)?.value;
    let arrival = Arrival {
        kind: "handoff",
        place: Place::main(Id::parse(&new.id)?),
        body: confirmed(tx, ContentKind::HANDOFF, text)?,
    };
    let event = NewEvent::new(actor, "thread.handed_off", "thread", &id).data("rerouted", false);
    let over = (ThreadStatus::HandedOff, MergeMode::Handoff);
    let (event, message) = ended(tx, event, thread, over, arrival, edited)?;
    tx.append(event)?;
    Ok(message)
}

/// Everything the app can ask this service for. The app acts for the user.
#[rustfmt::skip]
pub(super) fn register(registry: &mut Registry, merges: &ThreadMerges) {
    const USER: Actor = Actor::User;
    let mut on = Methods { registry, merges: merges.clone() };

    on.add("thread.merge.preview", |it, p: ById| async move { it.preview(p.id).await });
    on.add("thread.merge.draft", |it, p: DraftMerge| async move { it.draft(p).await });
    on.add("thread.merge.confirm", |it, p: ConfirmMerge| async move { it.confirm(USER, p).await });
    on.add("thread.discard", |it, p: ById| async move { it.discard(USER, p.id).await });
}

struct Methods<'a> {
    registry: &'a mut Registry,
    merges: ThreadMerges,
}

impl Methods<'_> {
    fn add<P, R, F, Fut>(&mut self, name: &'static str, job: F)
    where
        P: serde::de::DeserializeOwned + Send + 'static,
        R: serde::Serialize,
        F: Fn(ThreadMerges, P) -> Fut + Send + Sync + 'static,
        Fut: Future<Output = Result<R, MergeError>> + Send + 'static,
    {
        let merges = self.merges.clone();
        self.registry
            .method(name, move |origin: AppOrigin, params: P| {
                let done = job(merges.for_app(&origin), params);
                async move { done.await.map_err(ErrorBody::from) }
            });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_draft_is_known_by_its_text() {
        let (drafts, earlier) = (Drafts::new(), Drafts::new());
        let (thread, other) = (Id::new(), Id::new());
        let id = drafts.id(&thread, "Beans.", 7);
        assert!(!id.contains("Beans"));
        assert_eq!(seq_of(&id), Some(7));
        let edited = |of: &str, text| drafts.edited(Some(of), &thread, text);
        assert_eq!(edited(&id, "Beans."), Some(false));
        assert_eq!(edited(&id, "Beans. "), Some(true));
        assert_eq!(drafts.edited(Some(&id), &other, "Beans."), Some(true));
        // From before a restart, made up, or none.
        assert_eq!(edited(&earlier.id(&thread, "Beans.", 7), "Beans."), None);
        assert_eq!(edited("x", "Beans."), None);
        assert_eq!(drafts.edited(None, &thread, "Beans."), None);
    }
}
