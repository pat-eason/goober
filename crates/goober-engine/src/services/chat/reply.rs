//! One agent's turn, with as many requests as its reply takes.
//!
//! Without tools that is one request. An agent that can look at files or work on
//! plan documents makes another one each time it has, which brings along what
//! came of it so far. All of them are one reply: one message, one stop, and one
//! question about money, as long as it stays below the amount that the user was
//! shown. Each goes through [`Till::call`](super::till::Till::call) like any
//! other, so each is held against the limits and is in the books.
//!
//! A reply always ends with an answer, or with the reason why there is none.
//! When there is no room for more, one last request asks for the answer with what
//! the agent has. It has the same tools and can use none.
//!
//! What was read is in the next request and nowhere else. It goes away with the
//! reply, and before that when the user does not come back to a question. Then a
//! yes begins the reply again, because nothing is left to go on with.
//!
//! What was written is another matter, because it is there for good. So a round
//! in which the agent wrote never goes, or it would write the same again: when a
//! request is too long, or is kept for too long, only what was read is taken out
//! of it. And a stop waits for a document that is being written, so that the end
//! of the reply can say which ones were.

use goober_chat::AgentId;
use goober_chat::burst::Burst;
use goober_chat::call::Refusal;
use goober_chat::provider::{ProviderError, ProviderId, ProviderRequest, StopReason};
use goober_chat::rounds::Asked;
use goober_chat::spend::{Approval, Ledger};
use goober_chat::tools::ROUNDS_PER_BURST;
use goober_store::{Actor, Id, StoreError};

use super::documents::Writing;
use super::history::{self, Place, Recorded, Tools};
use super::reading::access::{Changed, Leave};
use super::reading::kept::{New, has_read};
use super::runner::{Answer, Asking, Next, Yes};
use super::till::{Belongs, Held, How, Order, Stop};
use super::turn::{Step, Turn};
use super::{Chat, lock, look_up};
use crate::services::plan_documents::HasRead;
use crate::services::{decisions, tasks};

/// The burst that a reply is in.
pub(super) struct Within<'a> {
    pub place: &'a Place,
    pub burst: &'a Id,
    pub spent: &'a Ledger,
    pub stop: &'a Stop,
}

/// The next request, and what it takes to go on after it.
struct Ahead {
    provider: ProviderId,
    request: ProviderRequest,
    recorded: Option<Recorded>,
    /// None when the agent has no tools.
    leave: Option<Leave>,
    /// There is text in it from files or documents.
    holds_read: bool,
}

impl Ahead {
    /// The next request asks for the answer.
    fn last(&mut self, turn: &mut Turn<'_>) {
        self.request = self.request.clone().last();
        turn.step = Step::Last;
    }

    /// The same without what the agent looked at last, which is what turned out to
    /// be too much. False if there is nothing that could be left out.
    fn shorter(&mut self, turn: &mut Turn<'_>) -> bool {
        let Some(shorter) = self.request.clone().without_the_last_read() else {
            return false;
        };
        self.request = shorter;
        turn.new = New::default();
        self.last(turn);
        true
    }

    /// The same without anything that was read. None when there is nothing in it
    /// then that a new reply would not have too.
    fn let_go(mut self, turn: &mut Turn<'_>) -> Option<Self> {
        turn.new = New::default();
        if !self.request.has_written() {
            return None;
        }
        self.request = self.request.without_all_read();
        self.holds_read = false;
        Some(self)
    }
}

/// Why nothing more is done for an agent that asked for something.
enum Over {
    Stopped(Actor),
    Changed(Changed),
}

impl Chat {
    /// `rounds` is how often agents have looked at something in this burst.
    pub(super) async fn turn(
        &self,
        within: &Within<'_>,
        agent: &AgentId,
        burst: &mut Burst,
        rounds: &mut usize,
    ) -> Next {
        let Ok(agent) = Id::parse(agent.as_str()) else {
            return Next::GoOn;
        };
        loop {
            let mut turn = Turn::new(&self.inner, within.place, within.burst, &agent, burst);
            match self.reply(within, &agent, &mut turn, rounds).await {
                Ok(Some(next)) => return next,
                Ok(None) => {}
                Err(err) => {
                    tracing::error!(%err, "a reply could not be written down");
                    return Next::Fault;
                }
            }
        }
    }

    /// None when the reply is over and the agent is to give another one.
    async fn reply(
        &self,
        within: &Within<'_>,
        agent: &Id,
        turn: &mut Turn<'_>,
        rounds: &mut usize,
    ) -> Result<Option<Next>, StoreError> {
        let mut approval = None;
        let mut only_answers = false;
        // One for all of the reply, however often it is begun: how much it can
        // write counts for the message.
        let session = within.place.session.clone();
        let mut writing = Writing::new(agent.clone(), session, turn.message.clone());
        // Read again each time: while the user thought about a question they may
        // have changed the agent.
        'anew: loop {
            // What was looked at for a request that never left was not sent.
            turn.new = New::default();
            let ahead = self.ahead(within.place, agent, *rounds, &mut writing);
            let Some(mut ahead) = ahead.await? else {
                return self
                    .no_more(turn, Changed::Agent.code(), None)
                    .await
                    .map(Some);
            };
            turn.step = match ahead.leave {
                Some(_) => Step::First,
                None => Step::Alone,
            };
            if only_answers {
                ahead.last(turn);
            }
            loop {
                let session = &within.place.session;
                let known = ahead.recorded.as_ref();
                let known = self.known(session, agent, &ahead.request, known);
                let order = Order {
                    provider: ahead.provider,
                    request: &ahead.request,
                    purpose: turn.purpose(),
                    belongs: Belongs {
                        session: Some(session.clone()),
                        burst: Some(within.burst.clone()),
                        message: Some(turn.message.clone()),
                        agent: Some(agent.clone()),
                    },
                    burst: Some(within.spent),
                    known: known.as_ref(),
                    approval: &mut approval,
                    shown: None,
                    leave: ahead.leave.as_ref(),
                };
                let had_begun = turn.has_begun;
                let held = match self.inner.till.call(order, turn, within.stop.clone()).await {
                    Ok(done) => {
                        if let Some(known) = done.known {
                            let mut all = lock(&self.inner.known);
                            let of = (session.clone(), agent.clone());
                            all.entry(of).or_default().add(known);
                        }
                        approval = done.approval;
                        match (done.how, done.asked) {
                            (How::Asked, Some(asked)) => {
                                *rounds += 1;
                                let done = self.look(within, &mut ahead, turn, &mut writing, asked);
                                match done.await? {
                                    None if *rounds >= ROUNDS_PER_BURST => ahead.last(turn),
                                    None => {}
                                    Some(Over::Stopped(by)) => {
                                        return self.stopped(turn, by).await.map(Some);
                                    }
                                    Some(Over::Changed(changed)) => {
                                        return self
                                            .no_more(turn, changed.code(), None)
                                            .await
                                            .map(Some);
                                    }
                                }
                            }
                            (How::Failed(ProviderError::ContextFull), _) if turn.goes_on => {
                                if !ahead.shorter(turn) {
                                    ahead.last(turn);
                                }
                            }
                            _ if turn.goes_on => ahead.last(turn),
                            // The others would only hear the same, and nobody but
                            // the user may decide to go on with something else.
                            (How::Failed(ProviderError::PlanUsedUp { resets_at }), _) => {
                                return self
                                    .ask_anew(within, agent, Asking::used_up(resets_at))
                                    .await;
                            }
                            // The same: only the user can do something about it.
                            (How::Failed(ProviderError::Plan(fault)), _) => {
                                return self
                                    .ask_anew(within, agent, Asking::plain(fault.code()))
                                    .await;
                            }
                            (How::Failed(ProviderError::ChatGpt(fault)), _) if fault.holds() => {
                                return self
                                    .ask_anew(within, agent, Asking::plain(fault.code()))
                                    .await;
                            }
                            (how, _) => return Ok(Some(self.ended(turn, how).await)),
                        }
                        continue;
                    }
                    Err(held) => held,
                };
                // Nothing was sent, so nothing was written down.
                turn.has_begun = had_begun;
                match &held {
                    Held::Full => {
                        ahead.last(turn);
                        continue;
                    }
                    Held::Refused(Refusal::ContextFull { tokens, window }) => {
                        if ahead.shorter(turn) {
                            continue;
                        }
                        // Nothing the user could change makes it shorter.
                        let full = Some((*tokens, *window));
                        return self.no_more(turn, "context_full", full).await.map(Some);
                    }
                    // Nothing was read for the one that it is not any more.
                    Held::Changed(_) if !turn.has_begun => continue 'anew,
                    Held::Changed(changed) => {
                        return self.no_more(turn, changed.code(), None).await.map(Some);
                    }
                    Held::Stopped => {
                        let by = within.stop.by().unwrap_or(Actor::System);
                        return self.stopped(turn, by).await.map(Some);
                    }
                    _ => {}
                }
                if let Held::Store(err) = held {
                    return Err(err);
                }
                let asking = Asking::about(&held, turn);
                let (answer, kept) = self.ask(within, turn, asking, ahead).await?;
                let yes = match answer {
                    Answer::Yes(yes) => yes,
                    Answer::Stopped(by) => return self.stopped(turn, by).await.map(Some),
                };
                approval = allowed(held, yes);
                only_answers = yes == Yes::AnswerNow;
                match kept {
                    // It goes on where it was. Whether everything is still as it
                    // was then is looked at before anything leaves.
                    Some(same) if turn.has_begun => ahead = same,
                    _ => continue 'anew,
                }
                if only_answers {
                    ahead.last(turn);
                }
            }
        }
    }

    /// The first request of a reply. None when the agent can't be asked. `writing`
    /// learns what was read in the conversation that is in it.
    async fn ahead(
        &self,
        place: &Place,
        agent: &Id,
        rounds: usize,
        writing: &mut Writing,
    ) -> Result<Option<Ahead>, StoreError> {
        let (place, agent) = (place.clone(), agent.clone());
        // In a burst that has looked at enough, the others answer from what was
        // said.
        let tools = match rounds < ROUNDS_PER_BURST {
            true => Tools::Given {
                files: self.inner.reading.is_live(),
            },
            false => Tools::None,
        };
        let view = look_up(&self.inner.database, move |r| {
            let view = history::view(r, &place, &agent, tools)?;
            view.map(|view| Ok((view, has_read(r, &place)?)))
                .transpose()
        });
        Ok(view.await?.map(|(view, has_read)| {
            writing.has_seen(has_read);
            Ahead {
                provider: view.provider,
                request: view.given.with(view.render.request(view.model)),
                recorded: view.recorded,
                leave: view.given.leave,
                holds_read: false,
            }
        }))
    }

    /// Do what the agent asked for, one after the other, and put it into the next
    /// request. Gives the reason if it may not be done any more.
    async fn look(
        &self,
        within: &Within<'_>,
        ahead: &mut Ahead,
        turn: &mut Turn<'_>,
        writing: &mut Writing,
        asked: Asked,
    ) -> Result<Option<Over>, StoreError> {
        let Some(Leave { same, room }) = ahead.leave.clone() else {
            ahead.last(turn);
            return Ok(None);
        };
        let Some(most) = room.per_call(&asked) else {
            ahead.last(turn);
            return Ok(None);
        };
        let (database, documents) = (&self.inner.database, &self.inner.documents);
        let looker = &self.inner.reading.looker;
        let mut stop = within.stop.clone();
        let mut new = New::default();
        let mut holds_read = ahead.holds_read;
        let mut answers = Vec::new();
        for asks in asked.calls() {
            if let Some(by) = stop.by() {
                return Ok(Some(Over::Stopped(by)));
            }
            // The user can have said no in the meantime. Then no file is opened
            // and nothing written, and not only nothing sent.
            let now = same.clone();
            if let Some(changed) = look_up(database, move |r| now.changed(r)).await? {
                return Ok(Some(Over::Changed(changed)));
            }
            // It takes no time, and it is done whether anybody waits for it or
            // not. So a stop comes after it, when what was written is stored.
            if let Some(done) = writing.answer(database, documents, asks, most).await {
                holds_read |= asks.tool().reads_private();
                answers.push(done);
                continue;
            }
            let looked = tokio::select! {
                biased;
                by = stop.asked() => return Ok(Some(Over::Stopped(by))),
                looked = looker.look(database, &same.project, asks, most) => looked,
            };
            let files = !looked.seen.is_empty();
            writing.has_seen(HasRead {
                files,
                ..HasRead::default()
            });
            holds_read |= files;
            answers.push(looked.answer);
            new.files.extend(looked.seen);
        }
        new.documents = writing.take_opened();
        let round = asked.answered(answers);
        let Some(room) = room.after(&round) else {
            if let Some(round) = round.without_read() {
                ahead.request = ahead.request.clone().after(round);
            }
            ahead.last(turn);
            return Ok(None);
        };
        ahead.request = ahead.request.clone().after(round);
        ahead.holds_read = holds_read;
        ahead.leave = Some(Leave { same, room });
        turn.new = new;
        turn.step = Step::Round;
        if room.is_used_up() {
            ahead.last(turn);
        }
        Ok(None)
    }

    /// The last request is over.
    async fn ended(&self, turn: &Turn<'_>, how: How) -> Next {
        match how {
            How::Stopped(by) => return Next::Stop(by),
            How::Done(StopReason::EndTurn) => {
                // The message is stored by now, whatever comes of this.
                tasks::collect(&self.inner.database, turn.message.clone()).await;
                decisions::collect(&self.inner.database, turn.message.clone()).await;
            }
            _ => {}
        }
        Next::GoOn
    }

    /// Nothing more is asked of this agent, and the conversation says why.
    async fn no_more(
        &self,
        turn: &Turn<'_>,
        code: &'static str,
        context: Option<(u64, u64)>,
    ) -> Result<Next, StoreError> {
        // One who left before it was asked has nothing to explain.
        if turn.has_begun || context.is_some() {
            self.append(turn.missing(code, context)).await?;
        }
        Ok(Next::GoOn)
    }

    /// Stopped between two requests.
    async fn stopped(&self, turn: &Turn<'_>, by: Actor) -> Result<Next, StoreError> {
        if turn.has_begun {
            self.append(turn.cut_off(by)).await?;
        }
        Ok(Next::Stop(by))
    }

    /// Ask about a reply that is over. A yes is to another one: None.
    async fn ask_anew(
        &self,
        within: &Within<'_>,
        agent: &Id,
        asking: Asking,
    ) -> Result<Option<Next>, StoreError> {
        let mut question = self.question(within, agent, asking).await?;
        Ok(match question.answer().await {
            Answer::Yes(_) => None,
            Answer::Stopped(by) => Some(Next::Stop(by)),
        })
    }

    /// Ask the user and wait, for as long as it takes. Gives back what would be
    /// sent, unless it was let go of: what agents have read is not kept until
    /// somebody comes back from their holidays.
    async fn ask(
        &self,
        within: &Within<'_>,
        turn: &mut Turn<'_>,
        asking: Asking,
        ahead: Ahead,
    ) -> Result<(Answer, Option<Ahead>), StoreError> {
        let mut question = self.question(within, turn.agent(), asking).await?;
        if ahead.holds_read {
            let some_time = self.inner.reading.holds_for();
            let answer = tokio::time::timeout(some_time, question.answer()).await;
            if let Ok(answer) = answer {
                return Ok((answer, Some(ahead)));
            }
            let rest = ahead.let_go(turn);
            self.let_go(within, &question).await?;
            return Ok((question.answer().await, rest));
        }
        Ok((question.answer().await, Some(ahead)))
    }
}

/// What the requests from here on may cost, if that was the question. How many
/// more may go to a plan is a matter of the whole burst, which keeps it itself. What
/// a plan has asked about is kept there.
fn allowed(held: Held, yes: Yes) -> Option<Approval> {
    match held {
        Held::Refused(Refusal::Ask(ask)) => Some(ask.approve()),
        Held::Refused(Refusal::PlanAsk(ask)) => {
            ask.approve();
            None
        }
        Held::Rest(rest) => Some(rest.ask.approve_rest(match yes {
            Yes::GoOn => rest.most,
            Yes::AnswerNow => rest.answer,
        })),
        Held::Plan(held) => {
            if let Some(agreement) = held.agreement {
                agreement.give();
            }
            None
        }
        _ => None,
    }
}
