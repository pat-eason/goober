//! One reply of one agent, as it is written and once it is done.
//!
//! The text so far is kept in memory and goes to the clients piece by piece.
//! Every two seconds what is new of it is stored, so that a crash loses no more
//! than that. A part is stored once and later parts do not repeat it. They
//! belong to the message through their event, which is how a purge finds them
//! and how the next engine puts them together.
//!
//! The finished reply is one text, because everything else that reads messages
//! expects that. So of a reply that took longer than two seconds the parts stay
//! beside it, until the message is purged. Deleting them at once would cost
//! more than they do: only a purge may delete text, and it rewrites the search
//! index and stops every read for a moment.
//!
//! # A reply of several requests
//!
//! An agent that looks at files or works on plan documents takes a request for
//! each time it does, and it is one message all the same: stored once before the
//! first request and finished once after the last. What an agent writes before
//! it does that, such as "Let me read that file", is no answer. It is shown while
//! it is the newest thing there is, until the first words of the next request take
//! its place, and it never becomes the text of the message, also not after a crash.

use std::time::{Duration, SystemTime};

use goober_chat::AgentId;
use goober_chat::burst::Burst;
use goober_chat::call::ContextUse;
use goober_chat::provider::{ProviderError, StopReason};
use goober_protocol::chat::{BurstPlace, MessageDelta, ProviderProblem};
use goober_store::{
    Actor, ContentId, ContentKind, Id, NewEvent, RowChange, StoreError, Value, WriteTx,
};

use super::clock::now_ms;
use super::history::Place;
use super::reading::kept::{New, Reads};
use super::till::{Errand, How, Job, whole};
use super::{Inner, lock};
use crate::services::decisions;

/// The longest reply that is kept, in bytes. Far beyond what is ever asked for;
/// it is there for a provider that does not stop.
pub(super) const MAX_REPLY: usize = 400_000;

/// The event that stores a part of a reply.
pub(super) const PART: &str = "message.part_saved";
/// The event after a request that was not the last one of its reply. The parts
/// before it are not part of the text.
pub(super) const WENT_ON: &str = "message.went_on";
/// How a reply ended that the engine did not live to finish.
pub(super) const ENGINE_STOPPED: &str = "engine_stopped";
/// And one whose agent has looked at files and then said nothing.
const NO_ANSWER: &str = "no_answer";

/// A reply that is being written.
#[derive(Default)]
pub(super) struct Open {
    pub text: String,
    /// The length of the text as JavaScript counts it.
    units: u64,
    /// How many texts of this reply this one has taken the place of.
    pub round: u32,
    /// The text is of a request before this one, and stays until there is more.
    is_old: bool,
}

/// Which request of a reply it is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Step {
    /// The only one: the agent has no tools.
    Alone,
    /// The agent can look at something, and has not yet.
    First,
    /// It brings along what the agent has read, and lets it read more.
    Round,
    /// It asks for the answer.
    Last,
}

pub(super) struct Turn<'a> {
    inner: &'a Inner,
    place: &'a Place,
    burst_id: &'a Id,
    agent: &'a Id,
    burst: &'a mut Burst,
    pub message: Id,
    /// The message is in the database.
    pub has_begun: bool,
    pub step: Step,
    /// One program answers for all of the reply, see [`ProviderId::is_a_program`]. When
    /// that has failed or said nothing, nobody asks once more.
    ///
    /// [`ProviderId::is_a_program`]: goober_chat::provider::ProviderId::is_a_program
    pub is_one_go: bool,
    /// The user sent a skill in what the agent is shown, or did before it was deleted.
    pub has_skill: bool,
    /// After a request: there has to be another one before the reply is over.
    pub goes_on: bool,
    /// What the agent has looked at so far, and what goes out for the first time
    /// with the next request.
    reads: Reads,
    pub new: New,
    /// How many bytes of the text are stored, and how many will be when the
    /// part that is being written is.
    saved: usize,
    saving: usize,
}

impl<'a> Turn<'a> {
    pub(super) fn new(
        inner: &'a Inner,
        place: &'a Place,
        burst_id: &'a Id,
        agent: &'a Id,
        burst: &'a mut Burst,
    ) -> Self {
        let message = Id::new();
        // Before the message is in the database, so that whoever finds it there
        // finds its text here.
        lock(&inner.open).insert(message.clone(), Open::default());
        Self {
            inner,
            place,
            burst_id,
            agent,
            burst,
            message,
            has_begun: false,
            step: Step::Alone,
            is_one_go: false,
            has_skill: false,
            goes_on: false,
            reads: Reads::default(),
            new: New::default(),
            saved: 0,
            saving: 0,
        }
    }

    pub(super) fn agent(&self) -> &'a Id {
        self.agent
    }

    /// What the next request is for, in the books. One reply is counted once,
    /// however many requests it takes.
    pub(super) fn purpose(&self) -> &'static str {
        match self.has_begun {
            false => "reply",
            true => "reply_round",
        }
    }

    /// How many files the agent has looked at, with those that nobody was sent
    /// yet.
    pub(super) fn files(&self) -> usize {
        self.reads.files_with(&self.new.files)
    }

    fn event(&self, kind: &'static str) -> NewEvent {
        NewEvent::new(Actor::Agent, kind, "message", &self.message)
            .data("session_id", &self.place.session)
            .data("thread_id", self.place.thread.as_ref())
            .data("burst_id", self.burst_id)
            .data("agent_id", self.agent)
    }

    fn row(&self, more: [(&'static str, Value); 4]) -> RowChange {
        let set = [
            ("session_id", (&self.place.session).into()),
            ("thread_id", self.place.thread.as_ref().into()),
            ("burst_id", self.burst_id.into()),
            ("kind", "chat".into()),
            ("author", "agent".into()),
            ("agent_id", self.agent.into()),
            ("created_seq", Value::SEQ),
            ("placed_seq", Value::SEQ),
        ];
        let set = set.into_iter().chain(more);
        RowChange::insert("message", [("id", (&self.message).into())], set)
    }

    /// The end of a reply for which nothing more is asked, so that the
    /// conversation shows why this agent said nothing. It has no text: there was
    /// no request yet, or the last one ended with a look at something.
    pub(super) fn missing(&self, code: &'static str, context: Option<(u64, u64)>) -> NewEvent {
        let event = self.event("message.interrupted").data("code", code);
        let end = [
            ("state", "interrupted".into()),
            ("end_code", code.into()),
            ("context_tokens", context.map(|it| whole(it.0)).into()),
            ("context_window", context.map(|it| whole(it.1)).into()),
        ];
        match self.has_begun {
            false => event.row(self.row(end)),
            // How full the agent is goes by the first request of a reply.
            true => event.row(RowChange::update(
                "message",
                [("id", (&self.message).into())],
                end.into_iter().take(2),
            )),
        }
    }

    /// The same for one that was stopped between two of its requests.
    pub(super) fn cut_off(&self, by: Actor) -> NewEvent {
        let code = End::of(How::Stopped(by)).code;
        self.missing(code.unwrap_or(ENGINE_STOPPED), None)
    }

    /// And for one that has failed between two of them.
    pub(super) fn failed(&self, error: ProviderError) -> NewEvent {
        self.missing(error.code(), None)
    }

    /// Whether there has to be another request after one that ended like this.
    /// An agent with tools that said nothing is asked once for the answer alone,
    /// and so is one whose request was refused with all that it has read.
    fn must_go_on(&self, how: How, text: &str) -> bool {
        if self.is_one_go {
            return how == How::Asked;
        }
        let is_refused = matches!(
            how,
            How::Failed(
                ProviderError::Rejected { status: 400 | 422 }
                    | ProviderError::ModelNotFound
                    | ProviderError::ContextFull
            )
        );
        match self.step {
            Step::Alone | Step::Last => false,
            Step::First => how == How::Asked || is_silent(how, text),
            Step::Round => how == How::Asked || is_silent(how, text) || is_refused,
        }
    }
}

/// It ended by itself, and there is no answer. A refusal is one, and a reply that
/// ran into a limit says so.
fn is_silent(how: How, text: &str) -> bool {
    let by_itself = matches!(
        how,
        How::Done(StopReason::EndTurn | StopReason::ToolUse | StopReason::Other)
    );
    by_itself && text.trim().is_empty()
}

impl Drop for Turn<'_> {
    fn drop(&mut self) {
        lock(&self.inner.open).remove(&self.message);
    }
}

impl Errand for Turn<'_> {
    /// Kept in memory, and said to everybody who listens. A client that asks for
    /// the burst has one of the two.
    fn waits(&mut self, waits: bool) {
        let agent = waits.then(|| self.agent.clone());
        lock(&self.inner.traffic).waits_for_place(self.place, agent.clone());
        let news = BurstPlace {
            session_id: self.place.session.to_string(),
            thread_id: self.place.thread.as_ref().map(Id::to_string),
            burst_id: self.burst_id.to_string(),
            agent_id: agent.map(|it| it.to_string()),
        };
        let payload = serde_json::to_value(news).unwrap_or_default();
        if let Err(err) = self.inner.subscriptions.live("burst.place", payload) {
            tracing::warn!(%err, "nobody heard that a reply waits for its turn");
        }
    }

    fn started(&mut self, context: ContextUse) -> Job {
        let sent = self.reads.send(std::mem::take(&mut self.new));
        if std::mem::replace(&mut self.has_begun, true) {
            let event = self.event("agent.read");
            let (message, burst) = (self.message.clone(), self.burst_id.clone());
            return Box::new(move |tx| match sent {
                Some(sent) => sent.store(tx, event, &message, &burst),
                None => Ok(()),
            });
        }
        let tokens = whole(context.tokens);
        let window = Value::from(context.window.map(whole));
        let event = self
            .event("turn.started")
            .data("context_tokens", tokens)
            .data("context_window", window.clone())
            .data("context_nearly_full", context.nearly_full())
            // Read by `reading::kept`.
            .data("after_skill", self.has_skill)
            .row(self.row([
                ("state", "streaming".into()),
                ("end_code", Value::NULL),
                ("context_tokens", tokens.into()),
                ("context_window", window),
            ]));
        Box::new(move |tx| tx.append(event).map(drop))
    }

    /// Adds the piece and sends it out, under one lock: whoever reads the text
    /// so far has every piece that was sent before and none that comes later.
    fn text(&mut self, text: &str) -> bool {
        let mut open = lock(&self.inner.open);
        let Some(open) = open.get_mut(&self.message) else {
            return false;
        };
        if open.is_old && !text.is_empty() {
            *open = Open {
                round: open.round + 1,
                ..Open::default()
            };
            self.saved = 0;
        }
        let room = MAX_REPLY - open.text.len();
        let piece = &text[..text.floor_char_boundary(room)];
        if !piece.is_empty() {
            let delta = MessageDelta {
                round: open.round,
                session_id: self.place.session.to_string(),
                thread_id: self.place.thread.as_ref().map(Id::to_string),
                message_id: self.message.to_string(),
                at: open.units,
                text: piece.to_owned(),
            };
            open.text.push_str(piece);
            open.units += piece.encode_utf16().count() as u64;
            // Serializing this type into memory cannot fail, and it fits in a
            // frame.
            let payload = serde_json::to_value(delta).unwrap_or_default();
            if let Err(err) = self.inner.subscriptions.live("message.delta", payload) {
                tracing::warn!(%err, "a piece of a reply was not sent");
            }
        }
        piece.len() == text.len()
    }

    fn save(&mut self) -> Option<Job> {
        let open = lock(&self.inner.open);
        let open = open.get(&self.message)?;
        let text = &open.text;
        if open.is_old || text.len() == self.saved {
            return None;
        }
        let part = text[self.saved..].to_owned();
        self.saving = text.len();
        let event = self.event(PART);
        Some(Box::new(move |tx| {
            let part = tx.text(ContentKind::MESSAGE, part);
            tx.append(event.data("content_id", &part)).map(drop)
        }))
    }

    fn saved(&mut self) {
        self.saved = self.saving;
    }

    fn ended(&mut self, how: How) -> Job {
        let text = lock(&self.inner.open)
            .get(&self.message)
            .filter(|open| !open.is_old)
            .map(|open| open.text.clone())
            .unwrap_or_default();
        self.goes_on = self.must_go_on(how, &text);
        if self.goes_on {
            if let Some(open) = lock(&self.inner.open).get_mut(&self.message) {
                open.is_old = true;
            }
            let event = self.event(WENT_ON);
            return Box::new(move |tx| tx.append(event).map(drop));
        }
        // One without tools has said what it had to say.
        let end = match self.step != Step::Alone && is_silent(how, &text) {
            true => End::silent(),
            false => End::of(how),
        };
        let (state, kind) = match end.complete {
            true => ("complete", "message.completed"),
            false => ("interrupted", "message.interrupted"),
        };
        // Only a whole reply asks others.
        let halted = match end.complete {
            true => self
                .burst
                .replied(&AgentId::new(self.agent.as_str()), decisions::spoken(&text)),
            false => Vec::new(),
        };
        let event = self
            .event(kind)
            .data("code", end.code)
            .data("status", end.status)
            .data("retry_at", end.retry_at);
        let row = [("id", Value::from(&self.message))];
        let (place, burst) = (self.place.clone(), self.burst_id.clone());
        Box::new(move |tx| {
            // A reply that ended before its first word has no text, which is
            // not the same as an empty one.
            let body =
                (end.complete || !text.is_empty()).then(|| tx.text(ContentKind::MESSAGE, text));
            let mut set = vec![
                ("state", state.into()),
                ("end_code", end.code.into()),
                ("end_status", end.status.into()),
                ("retry_at", end.retry_at.into()),
            ];
            if let Some(body) = &body {
                set.push(("body_content_id", body.into()));
            }
            tx.append(event.row(RowChange::update("message", row, set)))?;
            for halted in halted {
                let notice = tx.text(ContentKind::MESSAGE, halted.notice);
                note(tx, &place, &burst, "halted", &notice)?;
            }
            Ok(())
        })
    }
}

/// Let the app say something in a conversation. `about` is the message's `note`.
pub(super) fn note(
    tx: &mut WriteTx<'_>,
    place: &Place,
    burst: &Id,
    about: &'static str,
    body: &ContentId,
) -> Result<(), StoreError> {
    let id = Id::new();
    tx.append(
        NewEvent::new(Actor::System, "message.noted", "message", &id)
            .data("session_id", &place.session)
            .data("thread_id", place.thread.as_ref())
            .data("burst_id", burst)
            .data("note", about)
            .row(RowChange::insert(
                "message",
                [("id", (&id).into())],
                [
                    ("session_id", (&place.session).into()),
                    ("thread_id", place.thread.as_ref().into()),
                    ("burst_id", burst.into()),
                    ("kind", "system".into()),
                    ("author", "system".into()),
                    ("body_content_id", body.into()),
                    ("state", "complete".into()),
                    ("note", about.into()),
                    ("created_seq", Value::SEQ),
                    ("placed_seq", Value::SEQ),
                ],
            )),
    )?;
    Ok(())
}

/// How a reply ended, as it is stored.
struct End {
    complete: bool,
    code: Option<&'static str>,
    status: Option<i64>,
    retry_at: Option<i64>,
}

impl End {
    /// By itself, without a word.
    fn silent() -> Self {
        Self {
            complete: false,
            code: Some(NO_ANSWER),
            status: None,
            retry_at: None,
        }
    }

    fn of(how: How) -> Self {
        let end = |complete, code| Self {
            complete,
            code,
            status: None,
            retry_at: None,
        };
        match how {
            // Another request comes after it, so this is never written.
            How::Asked => Self::silent(),
            How::Done(reason) => end(
                true,
                match reason {
                    StopReason::EndTurn => None,
                    StopReason::MaxTokens => Some("max_tokens"),
                    StopReason::ContextWindow => Some("context_window"),
                    StopReason::Refusal => Some("refusal"),
                    // What it asked for came right before, and ended it.
                    StopReason::ToolUse | StopReason::Other => Some("other"),
                },
            ),
            How::Stopped(Actor::System) => end(false, Some(ENGINE_STOPPED)),
            How::Stopped(_) => end(false, Some("stopped")),
            How::TooLong => end(false, Some("too_long")),
            How::Failed(err) => {
                let problem = problem(err);
                let wait = problem.retry_after_ms.map(whole);
                Self {
                    complete: false,
                    code: Some(err.code()),
                    status: problem.status.map(i64::from),
                    retry_at: wait.map(|wait| now_ms().saturating_add(wait)),
                }
            }
        }
    }
}

/// The longest that a plan can take to have something left again. Those there are
/// begin anew after some hours, a week or a month.
const LONGEST_RESET: i64 = 40 * 24 * 60 * 60 * 1000;

/// When a plan can be used again, in milliseconds since 1970. None for a time
/// that cannot be right, because no time is better than a wrong one.
pub(super) fn believable(resets_at: SystemTime) -> Option<i64> {
    let at = resets_at.duration_since(SystemTime::UNIX_EPOCH).ok()?;
    let at = i64::try_from(at.as_millis()).ok()?;
    let ahead = at.checked_sub(now_ms())?;
    (1..=LONGEST_RESET).contains(&ahead).then_some(at)
}

/// What a client is told about an error of a provider: its code, the status and
/// the time to wait. The provider's own words are gone by now.
pub(super) fn problem(err: ProviderError) -> ProviderProblem {
    let (status, wait) = match err {
        ProviderError::PlanUsedUp { resets_at } => {
            let ahead = resets_at.and_then(believable).map(|at| at - now_ms());
            let ahead = ahead.and_then(|it| u64::try_from(it).ok());
            (None, ahead.map(Duration::from_millis))
        }
        // Their codes say what the status would. It can also be missing: a
        // provider can say this in the middle of a reply.
        ProviderError::RateLimited { retry_after } | ProviderError::Overloaded { retry_after } => {
            (None, retry_after)
        }
        ProviderError::Rejected { status }
        | ProviderError::Server { status }
        | ProviderError::Redirected { status } => (Some(status), None),
        _ => (None, None),
    };
    ProviderProblem {
        code: err.code().to_owned(),
        status,
        retry_after_ms: wait.map(|wait| u64::try_from(wait.as_millis()).unwrap_or(u64::MAX)),
    }
}
