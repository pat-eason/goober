//! One agent's turn, with as many requests as its reply takes.
//!
//! Without tools that is one request. An agent that can look at files makes
//! another one each time it has, which brings along what it has read so far. All
//! of them are one reply: one message, one stop, and one question about money, as
//! long as it stays below the amount that the user was shown. Each goes through
//! [`Till::call`](super::till::Till::call) like any other, so each is held
//! against the limits and is in the books.
//!
//! A reply always ends with an answer, or with the reason why there is none.
//! When there is no room for more, one last request asks for the answer with what
//! the agent has. It has the same tools and can use none.
//!
//! What was read is in the next request and nowhere else. It goes away with the
//! reply, and before that when the user does not come back to a question. Then a
//! yes begins the reply again, because nothing is left to go on with.

use goober_chat::AgentId;
use goober_chat::burst::Burst;
use goober_chat::call::Refusal;
use goober_chat::provider::{ProviderError, ProviderId, ProviderRequest, StopReason};
use goober_chat::rounds::Asked;
use goober_chat::spend::{Approval, Ledger};
use goober_chat::tools::ROUNDS_PER_BURST;
use goober_store::{Actor, Id, StoreError};

use super::history::{self, Place, Recorded, Tools};
use super::reading::access::{Changed, Leave};
use super::runner::{Answer, Asking, Next, Yes};
use super::till::{Belongs, Held, How, Order, Stop};
use super::turn::{Step, Turn};
use super::{Chat, lock, look_up};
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
    /// The request as it was before the last look at something, in case that
    /// turns out to be too much.
    before: Option<ProviderRequest>,
    /// There is text from files in it.
    holds_files: bool,
}

impl Ahead {
    /// The next request asks for the answer.
    fn last(&mut self, turn: &mut Turn<'_>) {
        self.request = self.request.clone().last();
        turn.step = Step::Last;
    }

    /// The same without what the agent looked at last. False if there is nothing
    /// that could be left out.
    fn shorter(&mut self, turn: &mut Turn<'_>) -> bool {
        let Some(before) = self.before.take() else {
            return false;
        };
        self.request = before;
        turn.new.clear();
        self.last(turn);
        true
    }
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
        let mut turn = Turn::new(&self.inner, within.place, within.burst, &agent, burst);
        let done = self.reply(within, &agent, &mut turn, rounds).await;
        done.unwrap_or_else(|err| {
            tracing::error!(%err, "a reply could not be written down");
            Next::Fault
        })
    }

    async fn reply(
        &self,
        within: &Within<'_>,
        agent: &Id,
        turn: &mut Turn<'_>,
        rounds: &mut usize,
    ) -> Result<Next, StoreError> {
        let mut approval = None;
        let mut only_answers = false;
        // Read again each time: while the user thought about a question they may
        // have changed the agent.
        'anew: loop {
            // What was looked at for a request that never left was not sent.
            turn.new.clear();
            let Some(mut ahead) = self.ahead(within.place, agent, *rounds).await? else {
                return self.no_more(turn, Changed::Agent.code(), None).await;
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
                                let is_enough = *rounds >= ROUNDS_PER_BURST;
                                let mut stop = within.stop.clone();
                                let looked = tokio::select! {
                                    biased;
                                    by = stop.asked() => return self.stopped(turn, by).await,
                                    looked = self.look(&mut ahead, turn, asked, is_enough) => looked?,
                                };
                                if let Some(changed) = looked {
                                    return self.no_more(turn, changed.code(), None).await;
                                }
                            }
                            (How::Failed(ProviderError::ContextFull), _) if turn.goes_on => {
                                if !ahead.shorter(turn) {
                                    ahead.last(turn);
                                }
                            }
                            _ if turn.goes_on => ahead.last(turn),
                            (how, _) => return Ok(self.ended(turn, how).await),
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
                        return self.no_more(turn, "context_full", full).await;
                    }
                    // Nothing was read for the one that it is not any more.
                    Held::Changed(_) if !turn.has_begun => continue 'anew,
                    Held::Changed(changed) => {
                        return self.no_more(turn, changed.code(), None).await;
                    }
                    Held::Stopped => {
                        let by = within.stop.by().unwrap_or(Actor::System);
                        return self.stopped(turn, by).await;
                    }
                    _ => {}
                }
                if let Held::Store(err) = held {
                    return Err(err);
                }
                let asking = Asking::about(&held, turn);
                let (answer, kept) = self.ask(within, agent, asking, ahead).await?;
                let yes = match answer {
                    Answer::Yes(yes) => yes,
                    Answer::Stopped(by) => return self.stopped(turn, by).await,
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

    /// The first request of a reply. None when the agent can't be asked.
    async fn ahead(
        &self,
        place: &Place,
        agent: &Id,
        rounds: usize,
    ) -> Result<Option<Ahead>, StoreError> {
        let (place, agent) = (place.clone(), agent.clone());
        // In a burst that has looked at enough, the others answer from what was
        // said.
        let tools = Tools::IfLive(self.inner.reading.is_live() && rounds < ROUNDS_PER_BURST);
        let view = look_up(&self.inner.database, move |r| {
            history::view(r, &place, &agent, tools)
        });
        Ok(view.await?.map(|view| Ahead {
            provider: view.provider,
            request: view.files.with(view.render.request(view.model)),
            recorded: view.recorded,
            leave: view.files.leave,
            before: None,
            holds_files: false,
        }))
    }

    /// Do what the agent asked for, and put it into the next request. Gives the
    /// reason if it may not be done any more.
    async fn look(
        &self,
        ahead: &mut Ahead,
        turn: &mut Turn<'_>,
        asked: Asked,
        is_enough: bool,
    ) -> Result<Option<Changed>, StoreError> {
        let Some(Leave { same, room }) = ahead.leave.clone() else {
            ahead.last(turn);
            return Ok(None);
        };
        // The user can have said no while the agent was writing. Then no file is
        // opened, and not only nothing sent.
        let now = same.clone();
        let changed = look_up(&self.inner.database, move |r| now.changed(r)).await?;
        if changed.is_some() {
            return Ok(changed);
        }
        let Some(most) = room.per_call(&asked) else {
            ahead.last(turn);
            return Ok(None);
        };
        let looker = &self.inner.reading.looker;
        let (mut answers, mut seen) = (Vec::new(), Vec::new());
        for asks in asked.calls() {
            let database = &self.inner.database;
            let found = looker.look(database, &same.project, asks, most).await;
            answers.push(found.answer);
            seen.extend(found.seen);
        }
        let round = asked.answered(answers);
        let Some(room) = room.after(&round) else {
            ahead.last(turn);
            return Ok(None);
        };
        let before = ahead.request.clone();
        ahead.request = before.clone().after(round);
        ahead.before = Some(before);
        ahead.holds_files |= !seen.is_empty();
        ahead.leave = Some(Leave { same, room });
        turn.new = seen;
        turn.step = Step::Round;
        if is_enough || room.is_used_up() {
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

    /// Ask the user and wait, for as long as it takes. Gives back what would be
    /// sent, unless it was let go of: what agents have read is not kept until
    /// somebody comes back from their holidays.
    async fn ask(
        &self,
        within: &Within<'_>,
        agent: &Id,
        asking: Asking,
        ahead: Ahead,
    ) -> Result<(Answer, Option<Ahead>), StoreError> {
        let mut question = self.question(within, agent, asking).await?;
        if ahead.holds_files {
            let some_time = self.inner.reading.holds_for();
            let answer = tokio::time::timeout(some_time, question.answer()).await;
            if let Ok(answer) = answer {
                return Ok((answer, Some(ahead)));
            }
            drop(ahead);
            self.let_go(within, &question).await?;
            return Ok((question.answer().await, None));
        }
        Ok((question.answer().await, Some(ahead)))
    }
}

/// What the requests from here on may cost, if that was the question.
fn allowed(held: Held, yes: Yes) -> Option<Approval> {
    match held {
        Held::Refused(Refusal::Ask(ask)) => Some(ask.approve()),
        Held::Rest(rest) => Some(rest.ask.approve_rest(match yes {
            Yes::GoOn => rest.most,
            Yes::AnswerNow => rest.answer,
        })),
        _ => None,
    }
}
