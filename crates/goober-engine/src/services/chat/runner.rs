//! Who speaks next, in every conversation at once.
//!
//! A conversation in which something is to be done has one task. It takes the
//! oldest waiting message, gives it its place, lets the agents reply one after
//! the other, and goes on with the next message until none is left. Tasks know
//! nothing of each other, so a provider that does not answer holds up its own
//! conversation and no other. The main line of a session and each of its threads
//! are conversations of their own.
//!
//! What a client can do to a burst goes through two things the task listens
//! to: [`Stop`], and the answer to a question. Whether an answer is still
//! wanted is decided in the database, in one transaction. So of two clients
//! that say yes to the same question one is told that it was answered already,
//! and the request leaves once.

use std::collections::HashMap;
use std::time::{Duration, SystemTime};

use goober_chat::AgentId;
use goober_chat::burst::Burst;
use goober_chat::call::Refusal;
use goober_chat::money::MicroUsd;
use goober_chat::provider::{ProviderError, StopReason};
use goober_chat::spend::{Approval, AskReason, Ledger};
use goober_protocol::chat::{Burst as WireBurst, ContinueBurst};
use goober_protocol::workspace::Versioned;
use goober_store::{Actor, ContentKind, Id, NewEvent, RowChange, StoreError, Value, WriteTx};
use tokio::sync::{oneshot, watch};

use super::history::{self, Place};
use super::till::{Belongs, Held, How, Order, Stop, whole};
use super::turn::{Turn, believable, note};
use super::{Chat, ChatError, lock, look_up, messages, told};
use crate::services::workspace::{Rows, participants};
use crate::services::{decisions, tasks, threads};

/// How long the engine waits for replies to be stored when it shuts down.
const GOODBYE: Duration = Duration::from_secs(2);
/// And then for the programs that wrote them. They have two seconds to end.
const PROGRAMS: Duration = Duration::from_secs(3);

/// Everything that is going on. Holds no text.
#[derive(Default)]
pub(super) struct Traffic {
    lines: HashMap<Place, Line>,
    /// Conversations that a draft is being made from, and how many.
    pub drafting: HashMap<Place, usize>,
    /// Sessions that text is being purged in, and how many times at once. None
    /// stands for a purge that can reach into every session.
    pub purging: HashMap<Option<Id>, usize>,
    /// The engine is shutting down, so nothing new begins.
    closed: bool,
}

/// A conversation with a task of its own.
#[derive(Default)]
struct Line {
    /// Something was sent since the task last looked for waiting messages.
    again: bool,
    active: Option<Active>,
}

/// The burst that is going on.
struct Active {
    id: Id,
    stop: watch::Sender<Option<Actor>>,
    /// Set while the burst waits for an answer.
    answer: Option<oneshot::Sender<()>>,
    /// The agent whose reply waits for its turn on a plan.
    waits_for_place: Option<Id>,
}

impl Traffic {
    /// An agent of the burst that goes on here waits for its turn, or none any more.
    pub(super) fn waits_for_place(&mut self, place: &Place, agent: Option<Id>) {
        let line = self.lines.get_mut(place);
        if let Some(active) = line.and_then(|it| it.active.as_mut()) {
            active.waits_for_place = agent;
        }
    }

    /// Put in what is in no book. For a burst that goes on.
    pub(super) fn fill_in(&self, burst: &mut WireBurst) {
        let mut active = self.lines.values().filter_map(|it| it.active.as_ref());
        let active = active.find(|it| it.id.as_str() == burst.id);
        burst.waits_for_place = active
            .filter(|_| burst.state == "running")
            .and_then(|it| it.waits_for_place.as_ref())
            .map(Id::to_string);
    }
}

/// A burst that has begun.
pub(super) struct Begun {
    id: Id,
    burst: Burst,
}

/// What became of one agent's turn.
enum Next {
    GoOn,
    Stop(Actor),
    /// The engine could not write it down.
    Fault,
}

enum Answer {
    Yes,
    Stopped(Actor),
}

impl Chat {
    /// Let waiting messages here have their turn. Returns at once. For whoever
    /// stored one with [`store_message`](super::store_message).
    pub fn start(&self, place: Place) {
        let mut traffic = lock(&self.inner.traffic);
        if traffic.closed {
            return;
        }
        if let Some(line) = traffic.lines.get_mut(&place) {
            line.again = true;
            return;
        }
        traffic.lines.insert(place.clone(), Line::default());
        drop(traffic);
        tokio::spawn(self.clone().work(place));
    }

    async fn work(self, place: Place) {
        let mut gone = Gone {
            chat: &self,
            place: &place,
            left: false,
        };
        loop {
            // There is no burst now, so one that the database calls running
            // was left behind by a fault.
            if let Err(err) = self.mend(Some(place.clone())).await {
                tracing::error!(%err, "could not tidy up a conversation");
                break;
            }
            match self.begin(&place).await {
                Ok(Some((begun, stop))) => self.talk(&place, begun, stop).await,
                Ok(None) if self.leave(&place) => {
                    gone.left = true;
                    break;
                }
                Ok(None) => {}
                Err(err) => {
                    tracing::error!(%err, "could not begin to answer a message");
                    break;
                }
            }
        }
    }

    /// Ends the task, unless something was sent in the meantime.
    fn leave(&self, place: &Place) -> bool {
        let mut traffic = lock(&self.inner.traffic);
        if let Some(line) = traffic.lines.get_mut(place)
            && std::mem::take(&mut line.again)
        {
            return false;
        }
        traffic.lines.remove(place);
        true
    }

    /// Give the oldest waiting message its place. None when there is none.
    async fn begin(&self, place: &Place) -> Result<Option<(Begun, Stop)>, StoreError> {
        let id = Id::new();
        let (ask, stop) = Stop::new();
        {
            // Before the burst is in the database, so that whoever sees it
            // there can stop it.
            let mut traffic = lock(&self.inner.traffic);
            if traffic.closed {
                return Ok(None);
            }
            let line = traffic.lines.entry(place.clone()).or_default();
            line.active = Some(Active {
                id: id.clone(),
                stop: ask,
                answer: None,
                waits_for_place: None,
            });
        }
        let here = place.clone();
        let begun = self
            .inner
            .database
            .run(move |store| store.write(move |tx| begin(tx, &here, id)))
            .await?;
        if begun.value.is_none() {
            self.over(place);
        }
        Ok(begun.value.map(|begun| (begun, stop)))
    }

    fn over(&self, place: &Place) {
        if let Some(line) = lock(&self.inner.traffic).lines.get_mut(place) {
            line.active = None;
        }
    }

    async fn talk(&self, place: &Place, begun: Begun, stop: Stop) {
        let Begun { id, mut burst } = begun;
        let spent = Ledger::default();
        let next = loop {
            if let Some(by) = stop.by() {
                break Next::Stop(by);
            }
            let Some(agent) = burst.next_turn() else {
                break Next::GoOn;
            };
            match self
                .turn(place, &id, &agent, &mut burst, &spent, &stop)
                .await
            {
                Next::GoOn => {}
                other => break other,
            }
        };
        let (kind, state, actor) = match next {
            Next::GoOn => ("burst.finished", "finished", Actor::System),
            Next::Stop(Actor::System) | Next::Fault => {
                ("burst.interrupted", "interrupted", Actor::System)
            }
            Next::Stop(by) => ("burst.stopped", "stopped", by),
        };
        let event = ended(&id, place, kind, state, actor, Some(burst.hops()));
        if let Err(err) = self.append(event).await {
            // Mended before the next one begins.
            tracing::error!(%err, "could not write down the end of a burst");
        }
        // Whoever waits for this one to be over waits for `stop` to go away.
        self.over(place);
        drop(stop);
    }

    async fn turn(
        &self,
        place: &Place,
        burst_id: &Id,
        agent: &AgentId,
        burst: &mut Burst,
        spent: &Ledger,
        stop: &Stop,
    ) -> Next {
        let fault = |err: StoreError| {
            tracing::error!(%err, "a reply could not be written down");
            Next::Fault
        };
        let Ok(agent) = Id::parse(agent.as_str()) else {
            return Next::GoOn;
        };
        let mut approval = None;
        loop {
            // Read again each time: while the user thought about a question
            // they may have changed the agent.
            let (here, who) = (place.clone(), agent.clone());
            let view = look_up(&self.inner.database, move |r| history::view(r, &here, &who));
            let view = match view.await {
                Ok(Some(view)) => view,
                Ok(None) => return Next::GoOn,
                Err(err) => return fault(err),
            };
            let request = view.render.request(view.model);
            let known = self.known(&place.session, &agent, &request, view.recorded.as_ref());
            let mut turn = Turn::new(&self.inner, place, burst_id, &agent, &mut *burst);
            let order = Order {
                provider: view.provider,
                request,
                purpose: "reply",
                belongs: Belongs {
                    session: Some(place.session.clone()),
                    burst: Some(burst_id.clone()),
                    message: Some(turn.message.clone()),
                    agent: Some(agent.clone()),
                },
                burst: Some(spent),
                known: known.as_ref(),
                approval: Option::take(&mut approval),
                shown: None,
            };
            let (question, held) = match self.inner.till.call(order, &mut turn, stop.clone()).await
            {
                Ok(done) => {
                    if let Some(known) = done.known {
                        let mut all = lock(&self.inner.known);
                        let of = (place.session.clone(), agent.clone());
                        all.entry(of).or_default().add(known);
                    }
                    match done.how {
                        // The others would only hear the same, and nobody but the
                        // user may decide to go on with something else.
                        How::Failed(ProviderError::PlanUsedUp { resets_at }) => {
                            (Asking::used_up(resets_at), None)
                        }
                        // The same: only the user can do something about it.
                        How::Failed(ProviderError::Plan(fault)) => {
                            (Asking::plain(fault.code()), None)
                        }
                        How::Failed(ProviderError::ChatGpt(fault)) if fault.holds() => {
                            (Asking::plain(fault.code()), None)
                        }
                        How::Stopped(by) => return Next::Stop(by),
                        How::Done(StopReason::EndTurn) => {
                            // The message is stored by now, whatever comes of
                            // this.
                            tasks::collect(&self.inner.database, turn.message.clone()).await;
                            decisions::collect(&self.inner.database, turn.message.clone()).await;
                            return Next::GoOn;
                        }
                        _ => return Next::GoOn,
                    }
                }
                Err(Held::Store(err)) => return fault(err),
                Err(Held::Stopped) => return Next::Stop(stop.by().unwrap_or(Actor::System)),
                Err(Held::Refused(Refusal::ContextFull { tokens, window })) => {
                    // Nothing the user could change makes it shorter.
                    let event = turn.missing("context_full", Some((tokens, window)));
                    return match self.append(event).await {
                        Ok(()) => Next::GoOn,
                        Err(err) => fault(err),
                    };
                }
                Err(held) => (Asking::about(&held), Some(held)),
            };
            drop(turn);
            let asked = self.ask(place, burst_id, &agent, question, stop.clone());
            match asked.await {
                Ok(Answer::Yes) => approval = held.and_then(yes),
                Ok(Answer::Stopped(by)) => return Next::Stop(by),
                Err(err) => return fault(err),
            }
        }
    }

    /// Ask the user and wait, for as long as it takes.
    async fn ask(
        &self,
        place: &Place,
        burst: &Id,
        agent: &Id,
        question: Asking,
        mut stop: Stop,
    ) -> Result<Answer, StoreError> {
        let (answer, answered) = oneshot::channel();
        if let Some(active) = lock(&self.inner.traffic)
            .lines
            .get_mut(place)
            .and_then(|line| line.active.as_mut())
        {
            active.answer = Some(answer);
        }
        self.append(question.event(burst, place, agent)).await?;
        tokio::select! {
            biased;
            by = stop.asked() => Ok(Answer::Stopped(by)),
            Ok(()) = answered => Ok(Answer::Yes),
        }
    }

    /// The user's yes to a question. The request that was held is tried again,
    /// and may be held again for another reason.
    ///
    /// This allows spending above a limit, so it is for the user's own click.
    /// Nobody who acts for the user may be given it.
    pub async fn go_on(
        &self,
        actor: Actor,
        params: ContinueBurst,
    ) -> Result<Versioned<WireBurst>, ChatError> {
        let yes = |active: &mut Active| {
            if let Some(answer) = active.answer.take() {
                // Fails when the burst has just been stopped.
                let _ = answer.send(());
            }
        };
        self.answer(actor, "burst.continued", params, yes).await
    }

    /// The user's no to a question, which ends the burst. Unlike [`stop`], which
    /// ends whatever goes on by now, it is for this question alone. When that is
    /// not open any more it changes nothing.
    ///
    /// [`stop`]: Self::stop
    pub async fn stop_asked(
        &self,
        actor: Actor,
        params: ContinueBurst,
    ) -> Result<Versioned<WireBurst>, ChatError> {
        let id = params.id.clone();
        let no = move |active: &mut Active| end(&active.stop, actor);
        self.answer(actor, "burst.stopping", params, no).await?;
        self.stop(actor, id).await
    }

    /// Close a question and tell the burst how. Whoever closes it in the
    /// database is the one who has answered it.
    async fn answer(
        &self,
        actor: Actor,
        kind: &'static str,
        params: ContinueBurst,
        tell: impl FnOnce(&mut Active) + Send + 'static,
    ) -> Result<Versioned<WireBurst>, ChatError> {
        let id = Id::parse(&params.id).map_err(|_| no_burst())?;
        let chat = self.clone();
        // Both in one job, which goes on when the client is gone. A question
        // that is closed and a burst that was not told would wait for ever.
        let job = move |store: &goober_store::Store| {
            let burst = id.clone();
            let done = store.write(move |tx| close(tx, actor, kind, &burst, params.question))?;
            let mut traffic = lock(&chat.inner.traffic);
            let mut lines = traffic.lines.values_mut();
            let active = lines.find_map(|line| line.active.as_mut().filter(|it| it.id == id));
            if let Some(active) = active {
                tell(active);
            }
            Ok(done.value)
        };
        self.inner.database.run(job).await
    }

    /// Ends a burst and waits until what there is of the reply is stored. The
    /// next waiting message has its turn then. Not an error when it is over
    /// already.
    pub async fn stop(&self, actor: Actor, id: String) -> Result<Versioned<WireBurst>, ChatError> {
        let id = Id::parse(&id).map_err(|_| no_burst())?;
        let stop = {
            let traffic = lock(&self.inner.traffic);
            let mut active = traffic.lines.values().filter_map(|it| it.active.as_ref());
            active.find(|it| it.id == id).map(|it| it.stop.clone())
        };
        if let Some(stop) = stop {
            end(&stop, actor);
            stop.closed().await;
        }
        self.read(move |r| messages::one_burst(r, &id)).await
    }

    /// Stop everything and store what there is, for an engine that ends.
    pub(crate) async fn shut_down(&self) {
        let all: Vec<_> = {
            let mut traffic = lock(&self.inner.traffic);
            traffic.closed = true;
            let active = traffic.lines.values().filter_map(|it| it.active.as_ref());
            active.map(|it| it.stop.clone()).collect()
        };
        for stop in &all {
            stop.send_if_modified(|by| {
                by.get_or_insert(Actor::System);
                true
            });
        }
        let stored = async {
            for stop in &all {
                stop.closed().await;
            }
        };
        if tokio::time::timeout(GOODBYE, stored).await.is_err() {
            tracing::warn!("stopped before every reply was stored");
        }
        // What is left after that is killed, without being asked.
        let gone = self.inner.claude_plan.all_gone();
        if tokio::time::timeout(PROGRAMS, gone).await.is_err() {
            tracing::warn!("a program did not end when it was asked to");
        }
    }

    async fn append(&self, event: NewEvent) -> Result<(), StoreError> {
        let done = self
            .inner
            .database
            .run(move |store| store.write(move |tx| tx.append(event)))
            .await;
        done.map(drop)
    }
}

/// Takes a conversation off the list when its task ends by a fault or a panic.
/// The next message starts another task, which tidies up first.
struct Gone<'a> {
    chat: &'a Chat,
    place: &'a Place,
    /// It ended as it should and is off the list. There may be another by now.
    left: bool,
}

impl Drop for Gone<'_> {
    fn drop(&mut self) {
        if !self.left {
            lock(&self.chat.inner.traffic).lines.remove(self.place);
        }
    }
}

fn no_burst() -> ChatError {
    ChatError::refused("burst_not_found", "there is no such burst")
}

/// Whoever was first has stopped it.
fn end(stop: &watch::Sender<Option<Actor>>, by: Actor) {
    stop.send_if_modified(|now| {
        let first = now.is_none();
        now.get_or_insert(by);
        first
    });
}

/// Close a question that is still open. The burst goes on from here, also if
/// that is only to its end.
fn close(
    tx: &mut WriteTx<'_>,
    actor: Actor,
    kind: &'static str,
    burst: &Id,
    question: u64,
) -> Result<Versioned<WireBurst>, ChatError> {
    let asked = tx.one(
        "SELECT session_id, thread_id, state, question_seq FROM burst WHERE id = ?1",
        [burst.as_str()],
        |row| {
            Ok((
                row.get::<_, String>(0)?,
                row.get::<_, Option<String>>(1)?,
                row.get::<_, String>(2)?,
                row.get::<_, Option<i64>>(3)?,
            ))
        },
    )?;
    let (session, thread, state, open) = asked.ok_or_else(no_burst)?;
    if state != "waiting" || open.map(i64::unsigned_abs) != Some(question) {
        return Err(ChatError::refused(
            "question_answered",
            "this question is no longer open",
        ));
    }
    let place = Place::stored(&session, thread.as_deref())?;
    let running = std::iter::once(("state", "running".into())).chain(no_question());
    tx.append(
        NewEvent::new(actor, kind, "burst", burst)
            .data("session_id", &place.session)
            .data("thread_id", place.thread.as_ref())
            .row(RowChange::update("burst", [("id", burst.into())], running)),
    )?;
    messages::one_burst(tx, burst)
}

/// What the request may cost, if that was the question. How many more requests
/// may go to a plan is a matter of the whole burst, which keeps it itself. What a
/// plan has asked about is kept there.
fn yes(held: Held) -> Option<Approval> {
    match held {
        Held::Refused(Refusal::Ask(ask)) => Some(ask.approve()),
        Held::Refused(Refusal::PlanAsk(ask)) => {
            ask.approve();
            None
        }
        Held::Plan(held) => {
            if let Some(agreement) = held.agreement {
                agreement.give();
            }
            None
        }
        _ => None,
    }
}

/// A question, as it is stored. It has amounts of money or numbers of requests,
/// and never both.
#[derive(Default)]
struct Asking {
    code: &'static str,
    reason: Option<&'static str>,
    reserve: Option<MicroUsd>,
    spent: Option<MicroUsd>,
    limit: Option<MicroUsd>,
    requests: Option<u64>,
    requests_limit: Option<u64>,
    requests_more: Option<u64>,
    /// Milliseconds since 1970.
    resets_at: Option<i64>,
}

impl Asking {
    fn used_up(resets_at: Option<SystemTime>) -> Self {
        Self {
            code: "plan_used_up",
            resets_at: resets_at.and_then(believable),
            ..Self::default()
        }
    }

    fn plain(code: &'static str) -> Self {
        Self {
            code,
            ..Self::default()
        }
    }

    fn about(held: &Held) -> Self {
        let plain = Self::plain;
        match held {
            Held::Refused(Refusal::Ask(ask)) => Self {
                code: "ask_to_continue",
                reason: Some(match ask.reason {
                    AskReason::Limit => "limit",
                    AskReason::Overrun => "overrun",
                    AskReason::Unpriced => "unpriced",
                }),
                reserve: Some(ask.reserve),
                spent: Some(ask.spent),
                limit: Some(ask.limit),
                ..Self::default()
            },
            Held::Refused(Refusal::DailyStop {
                reserve,
                spent,
                limit,
            }) => Self {
                reserve: Some(*reserve),
                spent: Some(*spent),
                limit: Some(*limit),
                ..plain("daily_stop")
            },
            Held::Refused(refusal @ Refusal::PlanAsk(ask)) => Self {
                requests: Some(ask.used),
                requests_limit: Some(ask.limit),
                requests_more: Some(ask.more),
                ..plain(refusal.code())
            },
            Held::Refused(refusal @ Refusal::PlanDailyStop { used, limit }) => Self {
                requests: Some(*used),
                requests_limit: Some(*limit),
                ..plain(refusal.code())
            },
            Held::Refused(refusal) => plain(refusal.code()),
            Held::NoKey => plain("no_key"),
            Held::NoAddress => plain("no_address"),
            Held::NotChosen => plain("model_not_chosen"),
            Held::Keys(code) => plain(code),
            Held::NoProvider => plain("provider_unavailable"),
            Held::Plan(held) => Self {
                resets_at: held.resets_at,
                ..plain(held.code)
            },
            // These are not asked about.
            Held::Dearer(..) | Held::Stopped | Held::Store(_) => plain("internal"),
        }
    }

    fn event(&self, burst: &Id, place: &Place, agent: &Id) -> NewEvent {
        let amount = |amount: Option<MicroUsd>| amount.map(|amount| whole(amount.get())).into();
        let count = |count: Option<u64>| count.map(whole).into();
        NewEvent::new(Actor::System, "burst.waiting", "burst", burst)
            .data("session_id", &place.session)
            .data("thread_id", place.thread.as_ref())
            .data("agent_id", agent)
            .data("code", self.code)
            .row(RowChange::update(
                "burst",
                [("id", burst.into())],
                [
                    ("state", "waiting".into()),
                    ("question_seq", Value::SEQ),
                    ("question_code", self.code.into()),
                    ("question_reason", self.reason.into()),
                    ("question_agent_id", agent.into()),
                    ("question_reserve", amount(self.reserve)),
                    ("question_spent", amount(self.spent)),
                    ("question_limit", amount(self.limit)),
                    ("question_requests", count(self.requests)),
                    ("question_requests_limit", count(self.requests_limit)),
                    ("question_requests_more", count(self.requests_more)),
                    ("question_resets_at", self.resets_at.into()),
                ],
            ))
    }
}

fn no_question() -> impl Iterator<Item = (&'static str, Value)> {
    [
        "question_seq",
        "question_code",
        "question_reason",
        "question_agent_id",
        "question_reserve",
        "question_spent",
        "question_limit",
        "question_requests",
        "question_requests_limit",
        "question_requests_more",
        "question_resets_at",
    ]
    .into_iter()
    .map(|column| (column, Value::NULL))
}

/// The end of a burst. What it was waiting for does not matter any more.
pub(super) fn ended(
    burst: &Id,
    place: &Place,
    kind: &'static str,
    state: &'static str,
    actor: Actor,
    hops: Option<u32>,
) -> NewEvent {
    let mut set = vec![("state", state.into()), ("ended_seq", Value::SEQ)];
    set.extend(hops.map(|hops| ("hops", i64::from(hops).into())));
    set.extend(no_question());
    NewEvent::new(actor, kind, "burst", burst)
        .data("session_id", &place.session)
        .data("thread_id", place.thread.as_ref())
        .row(RowChange::update("burst", [("id", burst.into())], set))
}

/// Go on with the oldest message that waits here. What the user has decided
/// needs no reply, so it does not take a turn: it has its place in the order in
/// which everything was written, and once nobody is asked to reply any more it
/// waits for nothing.
pub(super) fn begin(
    tx: &mut WriteTx<'_>,
    place: &Place,
    id: Id,
) -> Result<Option<Begun>, StoreError> {
    told::place_next(tx, place)?;
    let begun = begin_with_oldest(tx, place, id)?;
    if begun.is_none() {
        told::place_all(tx, place)?;
    }
    Ok(begun)
}

/// In one transaction: the message takes its place, the burst begins, and if
/// the user changed the text about themselves since the last message here, the
/// agents are told.
fn begin_with_oldest(
    tx: &mut WriteTx<'_>,
    place: &Place,
    id: Id,
) -> Result<Option<Begun>, StoreError> {
    let Some(all) = participants(tx, &place.session)? else {
        return Ok(None);
    };
    if all.state != goober_protocol::workspace::SessionState::Open {
        return Ok(None);
    }
    // Parked since the message was sent: it goes on waiting.
    match threads::check_open(tx, place) {
        Ok(()) => {}
        Err(ChatError::Refused(_)) => return Ok(None),
        Err(ChatError::Store(err)) => return Err(err),
    }
    let Some(lead) = history::lead(&all) else {
        return Ok(None);
    };
    let waiting = tx.one(
        "SELECT m.id, c.body FROM message AS m JOIN content AS c ON c.id = m.body_content_id
         WHERE m.session_id = ?1 AND m.thread_id IS ?2 AND m.placed_seq IS NULL
           AND m.state = 'queued'
         ORDER BY m.created_seq LIMIT 1",
        (
            place.session.as_str(),
            place.thread.as_ref().map(Id::as_str),
        ),
        |row| Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?)),
    )?;
    let Some((message, text)) = waiting else {
        return Ok(None);
    };
    let message = Id::parse(&message)?;
    tx.append(
        NewEvent::new(Actor::System, "burst.started", "burst", &id)
            .data("session_id", &place.session)
            .data("thread_id", place.thread.as_ref())
            .data("message_id", &message)
            .row(RowChange::insert(
                "burst",
                [("id", (&id).into())],
                [
                    ("session_id", (&place.session).into()),
                    ("thread_id", place.thread.as_ref().into()),
                    ("message_id", (&message).into()),
                    ("state", "running".into()),
                    ("created_seq", Value::SEQ),
                ],
            ))
            .row(RowChange::update(
                "message",
                [("id", (&message).into())],
                [
                    ("state", "complete".into()),
                    ("burst_id", (&id).into()),
                    ("placed_seq", Value::SEQ),
                ],
            )),
    )?;
    if let Some(news) = history::profile_news(tx, place, &all)? {
        // The profile's own text, so that a purge of that reaches this.
        let about = news.unwrap_or_else(|| tx.text(ContentKind::PROFILE, ""));
        note(tx, place, &id, "profile", &about)?;
    }

    let members = history::members(tx, &all)?;
    let chosen = tx.rows(
        "SELECT agent_id FROM message_recipient WHERE message_id = ?1 ORDER BY position",
        [message.as_str()],
        |row| row.get::<_, String>(0),
    )?;
    let burst = if chosen.is_empty() {
        Burst::new(&text, members, &AgentId::new(lead.as_str()))
    } else {
        let chosen = chosen.into_iter().map(AgentId::new).collect();
        Burst::for_agents(chosen, members)
    };
    Ok(Some(Begun { id, burst }))
}
