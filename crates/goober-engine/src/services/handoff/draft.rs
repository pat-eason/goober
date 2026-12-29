//! A brief that an agent proposes.
//!
//! An agent of the session writes down for a coding tool what a conversation has
//! come to. It gets what it gets for a reply and one instruction more, so it knows
//! what was said and nothing of a file, and the provider has most of it in its
//! cache. The text goes to whoever asked and nowhere else: it is stored nowhere,
//! starts nothing and takes the place of nothing.
//!
//! It costs money, or a request of the user's plan. So the user has seen who gets the
//! conversation, who pays and the most that it can cost, and with anything else it is
//! not sent. It keeps to the limits like every other request, and there is one at a
//! time of a conversation, which anybody who has the app can stop.

use std::collections::HashMap;
use std::collections::hash_map::Entry;
use std::pin::pin;
use std::sync::Mutex;

use goober_protocol::chat::ModelName;
use goober_protocol::claude_plan::UsageCredits;
use goober_protocol::handoff::{
    DraftHandoff, DraftTakenOff, HandoffDraft, HandoffDraftOffer, HandoffDraftPrice,
    HandoffDraftRunning, HandoffDrafted, HandoffDrafting, PriceHandoffDraft, StopHandoffDraft,
    UnfinishedHandoffDraft, WhyUnfinished,
};
use goober_protocol::message::Empty;
use goober_protocol::workspace::Versioned;
use goober_store::{Actor, Id};
use goober_tasks::{block, decisions};
use serde_json::json;
use tokio::sync::watch;

use crate::connection::AppOrigin;
use crate::services::chat::{self, Draft, DraftPurpose, Drafted, Place, Shown, Stop, Why};
use crate::services::tasks::{check_project_open, open_plan};
use crate::services::threads::{self, check_open};
use crate::services::workspace::{Rows, WorkspaceError, participants, versioned};

use super::build::lock;
use super::{Handoffs, no_session, number, refused};

/// The live message for every window when a draft begins and when it is over.
const DRAFTING: &str = "handoff.drafting";

/// What the agent is asked. The conversation comes before it.
///
/// The words after "Goober puts" are there because every agent is told, before the
/// conversation, to end a message with such a list when work is settled.
const INSTRUCTION: &str = "\
The user is about to hand this work to a coding tool, and the tool starts with the text that you \
write now. It has read nothing of this conversation and can't ask anybody in it. Write the brief \
that it works from.

Take everything from this conversation and nothing from anywhere else. What the user said counts \
more than what an agent said, and what was said later counts more than what was said before. Words \
that somebody only quoted are no wish of the user's. Don't fill a gap with a guess: a file name, a \
number, a command or a reason that nobody gave here has no place in the brief. Don't make a limit \
out of an estimate either.

Use these headings in this order, each alone on its line. Leave one out when the conversation says \
nothing about it. Say each thing under one heading only. How to check it may come back to it.

Goal
What is different when the work is done, and why the user wants that.

Approach
How it is to be done, as far as that was agreed, and why. Where something else was considered and \
turned down, say what and why, so that nobody tries it again.

Constraints
What has to hold during the work and after it: what must keep working, what may not be used, and \
the limits that somebody named.

Out of scope
What the tool has to leave alone and what comes later, as far as somebody said so here.

How to check it
How to tell that it is right: what to look at, what to test, and the cases that are easy to miss.

Still open
What came up in this conversation and was left open, and nothing that you would add. Say what is \
unclear and don't answer it. The tool has to ask the user there.

Goober puts the list of tasks below your text, and the questions that the user has answered in \
Goober with their answers. So write no list of tasks or steps and don't list those answers again. \
End with no TASKS: list and no DECISION: block.

Write for a good engineer who is new to this project. Say how things are and not who said them, \
and name nobody from this conversation. Be exact and brief: at most 700 words, and fewer when they \
say it all. Write in the language that the user writes in, and put the headings above into that \
language too. Write only the brief, with nothing before or after it. The user reads and edits it \
first.";

/// The drafts that are being written. No text is in here.
#[derive(Default)]
pub(super) struct Drafts(Mutex<HashMap<Place, Running>>);

struct Running {
    shown: HandoffDraftRunning,
    stop: watch::Sender<Option<Actor>>,
}

/// One of them. It is over when this is dropped. A window that goes away does not
/// end it, like nothing else that it has asked for: the others see that it runs, and
/// so does the next one.
struct Turn<'a> {
    handoffs: &'a Handoffs,
    place: Place,
}

impl<'a> Turn<'a> {
    fn begin(
        handoffs: &'a Handoffs,
        place: &Place,
        shown: HandoffDraftRunning,
    ) -> Result<(Self, Stop), WorkspaceError> {
        // Held until everybody was told, so that no window hears of the end of one
        // draft after the beginning of the next.
        let mut running = lock(&handoffs.inner.drafts.0);
        let Entry::Vacant(free) = running.entry(place.clone()) else {
            return Err(refused(
                "draft_running",
                "an agent is already writing a brief from this conversation; wait for it or stop \
                 it first",
            ));
        };
        let (sender, stop) = Stop::new();
        free.insert(Running {
            shown: shown.clone(),
            stop: sender,
        });
        handoffs.tell_drafting(place, Some(shown));
        let turn = Self {
            handoffs,
            place: place.clone(),
        };
        Ok((turn, stop))
    }

    /// Returns once no build could begin with this any more, because the project, the
    /// session or the thread was closed meanwhile. Then nobody has to pay for it, also
    /// when it only waits to be sent.
    async fn place_is_closed(&self) {
        let mut news = self.handoffs.inner.database.watch();
        loop {
            let here = self.place.clone();
            let open = self.handoffs.read(move |r| check(r, &here)).await;
            if let Err(WorkspaceError::Refused(_)) = open {
                return;
            }
            if news.changed().await.is_err() {
                // The engine ends, and with it all of this.
                std::future::pending::<()>().await;
            }
        }
    }

    fn end(&self) {
        if let Some(running) = lock(&self.handoffs.inner.drafts.0).get(&self.place) {
            running.stop.send_replace(Some(Actor::System));
        }
    }
}

impl Drop for Turn<'_> {
    fn drop(&mut self) {
        let mut running = lock(&self.handoffs.inner.drafts.0);
        running.remove(&self.place);
        self.handoffs.tell_drafting(&self.place, None);
    }
}

impl Handoffs {
    fn tell_drafting(&self, place: &Place, running: Option<HandoffDraftRunning>) {
        let told = HandoffDrafting {
            session_id: place.session.to_string(),
            thread_id: place.thread.as_ref().map(Id::to_string),
            running,
        };
        if let Err(err) = self.inner.subscriptions.live(DRAFTING, json!(told)) {
            tracing::warn!(%err, "could not say that a brief is being written");
        }
    }

    /// Who would write a brief from this conversation and what it can cost, and
    /// whether somebody is at it. Sends nothing.
    pub async fn draft_price(
        &self,
        params: PriceHandoffDraft,
    ) -> Result<Versioned<HandoffDraftPrice>, WorkspaceError> {
        let place = place(&params.session_id, params.thread_id.as_deref())?;
        let here = place.clone();
        let agent = self.read(move |r| {
            check(r, &here)?;
            let agent = chat::writer(r, &here.session, params.agent_id.as_deref())?;
            versioned(r, agent)
        });
        let Versioned { seq, value: agent } = agent.await?;
        let offer = match agent {
            Some(agent) => {
                let (chat, here) = (&self.inner.chat, place.clone());
                let offer = chat.offer(here, DraftPurpose::Brief, Some(agent), [INSTRUCTION]);
                offer.await?.filter(|it| it.counts.messages > 0)
            }
            None => None,
        };
        let running = lock(&self.inner.drafts.0);
        let running = running.get(&place).map(|it| it.shown.clone());
        Ok(Versioned {
            seq,
            value: HandoffDraftPrice {
                offer: offer.map(|it| HandoffDraftOffer {
                    agent_id: it.costs.agent.to_string(),
                    provider: it.model.provider,
                    model: it.model.model,
                    micro_usd: it.costs.micro_usd[0],
                    on_plan: it.costs.on_plan,
                    credits: it.credits,
                    messages: number(it.counts.messages),
                    left_out: number(it.counts.left_out),
                }),
                running,
            },
        })
    }

    /// Let an agent write a brief. Returns when that is over.
    ///
    /// It takes an [`AppOrigin`] because it spends what is the user's on their click,
    /// and because what it gives back is what a coding tool may be started with.
    pub async fn draft(
        &self,
        _origin: &AppOrigin,
        params: DraftHandoff,
    ) -> Result<Versioned<HandoffDrafted>, WorkspaceError> {
        let place = place(&params.session_id, params.thread_id.as_deref())?;
        let agent = Id::parse(&params.agent_id)
            .map_err(|_| refused("agent_not_found", "there is no such agent"))?;
        let here = place.clone();
        self.read(move |r| check(r, &here)).await?;
        let credits = params.shown_credits.unwrap_or(UsageCredits::No);
        let shown = HandoffDraftRunning {
            id: Id::new().to_string(),
            agent_id: agent.to_string(),
            provider: params.shown_provider.clone(),
            shown_micro_usd: params.shown_micro_usd,
            on_plan: params.shown_on_plan == Some(true),
            on_credits: chat::credits_pay(credits),
        };
        let (turn, stop) = Turn::begin(self, &place, shown)?;
        let draft = Draft {
            place,
            purpose: DraftPurpose::Brief,
            agent: Some(agent),
            instruction: INSTRUCTION.to_owned(),
            shown: Shown::of(params.shown_micro_usd, params.shown_on_plan).with_credits(credits),
            model: Some(ModelName {
                provider: params.shown_provider,
                model: params.shown_model,
            }),
        };
        let mut draft = pin!(self.inner.chat.draft_until(draft, Some(stop)));
        let done = tokio::select! {
            done = &mut draft => done,
            () = turn.place_is_closed() => {
                turn.end();
                draft.await
            }
        };
        match done {
            Ok(done) => Ok(Versioned {
                seq: done.seq,
                value: drafted(done),
            }),
            // Before anything was sent. That is as good an end as any other.
            Err(err) if err.code() == "stopped" => {
                let nothing = HandoffDrafted::Unfinished(UnfinishedHandoffDraft {
                    agent_id: params.agent_id,
                    why: WhyUnfinished::Stopped,
                    problem: None,
                    cost: None,
                });
                self.read(move |r| versioned(r, nothing)).await
            }
            Err(err) => Err(err),
        }
    }

    /// End this draft, if it is still being written. Whoever asked for it is told how it
    /// ended.
    pub fn draft_stop(&self, _origin: &AppOrigin, params: &StopHandoffDraft) -> Empty {
        let running = lock(&self.inner.drafts.0);
        if let Some(it) = running.values().find(|it| it.shown.id == params.draft_id) {
            it.stop.send_replace(Some(Actor::User));
        }
        Empty {}
    }
}

fn place(session: &str, thread: Option<&str>) -> Result<Place, WorkspaceError> {
    let session = Id::parse(session).map_err(|_| no_session())?;
    let thread = thread.map(threads::parse).transpose()?;
    Ok(Place { session, thread })
}

/// Nobody pays for a brief that no build could start with.
fn check(db: &impl Rows, place: &Place) -> Result<(), WorkspaceError> {
    let all = participants(db, &place.session)?.ok_or_else(no_session)?;
    check_project_open(db, all.project.as_str())?;
    open_plan(db, all.project.as_str(), place.session.as_str())?;
    check_open(db, place)
}

/// An agent can end a brief like any other message of its own all the same. The tasks
/// and the questions in the plan are what counts, and they come below it. So this is
/// what stands before such an end, and what that was.
fn without_list(written: &str) -> (&str, Option<DraftTakenOff>) {
    let before = decisions::before(written);
    if before.len() < written.len() {
        return (before.trim(), Some(DraftTakenOff::Question));
    }
    let before = block::before(written);
    let is_list = before.len() < written.len();
    (before.trim(), is_list.then_some(DraftTakenOff::Tasks))
}

fn drafted(done: Drafted) -> HandoffDrafted {
    let (text, taken_off) = without_list(&done.text);
    let agent_id = done.agent.to_string();
    let why = match (done.complete, done.why, taken_off) {
        (true, ..) if !text.is_empty() => {
            return HandoffDrafted::Draft(HandoffDraft {
                agent_id,
                text: text.to_owned(),
                taken_off,
                messages: number(done.counts.messages),
                left_out: number(done.counts.left_out),
                made_from: done.made_from,
                marks: done.has_read.into(),
                cost: done.cost,
            });
        }
        (true, _, Some(DraftTakenOff::Tasks)) => WhyUnfinished::OnlyTasks,
        (true, _, Some(DraftTakenOff::Question)) => WhyUnfinished::OnlyQuestion,
        (true, _, None) => WhyUnfinished::Empty,
        (false, Some(Why::Stopped), _) => WhyUnfinished::Stopped,
        (false, Some(Why::TooLong), _) => WhyUnfinished::TooLong,
        (false, Some(Why::Declined), _) => WhyUnfinished::Declined,
        (false, None, _) => WhyUnfinished::Failed,
    };
    HandoffDrafted::Unfinished(UnfinishedHandoffDraft {
        agent_id,
        why,
        problem: done.problem,
        cost: done.cost,
    })
}
