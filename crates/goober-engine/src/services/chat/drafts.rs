//! Requests that are no part of a conversation: a draft of a recap, a note or a
//! brief, and trying out a key. They keep to the limits like any other.
//!
//! The text of a draft is given to whoever asked and stored nowhere. It becomes
//! part of something only when the user confirms it.

use std::collections::{HashMap, HashSet};
use std::hash::Hash;

use goober_chat::call::{ContextUse, Refusal, quote};
use goober_chat::context::{Block, Part, Render, Role};
use goober_chat::money::MicroUsd;
use goober_chat::provider::{ModelList, ProviderId, StopReason};
use goober_chat::spend::Pays;
use goober_protocol::chat::{Cost, ModelName, ProviderProblem, ProviderTest};
use goober_protocol::claude_plan::UsageCredits;
use goober_protocol::litellm::LiteLlmModels;
use goober_protocol::models::ModelList as PlanModelList;
use goober_store::Id;

use super::history::{self, Counts, Place, View};
use super::messages::newest;
use super::reading::kept::has_read;
use super::till::{Belongs, Done, Errand, Held, How, Job, Order, Parked, Stop};
use super::turn::{MAX_REPLY, problem};
use super::{Chat, ChatError, lock, send, settings};
use crate::connection::AppOrigin;
use crate::services::plan_documents::HasRead;
use crate::services::threads;
use crate::services::workspace::{Rows, participants, words};

/// What a draft is for. Says what it is called in the books.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DraftPurpose {
    Recap,
    /// A note that another session starts with.
    Handoff,
    /// What a coding tool is to do.
    Brief,
    /// Comparing the list of tasks with the conversation.
    Tasks,
}

impl DraftPurpose {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Recap => "recap",
            Self::Handoff => "handoff",
            Self::Brief => "brief",
            Self::Tasks => "tasks",
        }
    }

    /// The kinds of messages that it is made from, and None for all that there are.
    /// A brief leaves the conversation for a tool that works on the user's files. So
    /// it has only what somebody has said, what Goober has told the agents and what
    /// came back from threads, and nothing that was looked up. Comments of the user on
    /// a change are what they have said, with the lines that they mean. A kind that is
    /// new stays out until somebody has said here that it goes in.
    fn made_from(self) -> Option<&'static [&'static str]> {
        match self {
            Self::Brief => Some(&[
                "chat", "decision", "handoff", "merge", "recap", "review", "system",
            ]),
            Self::Recap | Self::Handoff | Self::Tasks => None,
        }
    }
}

/// Asks an agent for a text about a conversation.
pub struct Draft {
    pub place: Place,
    pub purpose: DraftPurpose,
    /// Who writes it. None takes the one that spoke last, because the provider
    /// still has the conversation in its cache for that one.
    pub agent: Option<Id>,
    /// What to write. A text of Goober's, shown as from the app. What somebody
    /// else wrote stands in it as a quote.
    pub instruction: String,
    /// The amount that the user has seen for this, from [`Chat::draft_prices`].
    /// If it can cost more by now it is not sent.
    pub shown: Shown,
    /// The model that the user has seen for this agent. When it has another one by
    /// now, nothing is sent: the conversation would go to somebody else. None when
    /// they were shown none.
    pub model: Option<ModelName>,
}

/// What the user was shown that something can cost.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Shown {
    /// At most this much. None when that was not known.
    Money(Option<u64>),
    /// One request to a plan, and no amount.
    Plan {
        /// Whether they were also shown that usage credits pay and not the plan.
        /// None when that is something they were not told about.
        credits: Option<bool>,
    },
}

impl Shown {
    /// As a client says it.
    pub fn of(micro_usd: Option<u64>, on_plan: Option<bool>) -> Self {
        match on_plan {
            Some(true) => Self::Plan { credits: None },
            _ => Self::Money(micro_usd),
        }
    }

    /// The same, for a client that says who pays when the plan is used up.
    pub(in crate::services) fn with_credits(self, shown: UsageCredits) -> Self {
        match self {
            Self::Money(_) => self,
            Self::Plan { .. } => Self::Plan {
                credits: Some(credits_pay(shown)),
            },
        }
    }

    /// Money for a plan and the other way round is something else than the user
    /// has said yes to, however little it is. So are usage credits, which are money
    /// as well.
    pub(super) fn covers(
        self,
        pays: Pays,
        credits: UsageCredits,
        reserve: Option<MicroUsd>,
    ) -> bool {
        match (self, pays, reserve) {
            (Self::Plan { credits: shown }, Pays::Plan, _) => {
                shown.is_none_or(|shown| shown == credits_pay(credits))
            }
            (Self::Money(None), Pays::Money, None) => true,
            (Self::Money(Some(shown)), Pays::Money, Some(reserve)) => reserve.get() <= shown,
            _ => false,
        }
    }
}

/// Whether credits pay for what is sent now. Without a yes nothing is sent at all.
pub(in crate::services) fn credits_pay(credits: UsageCredits) -> bool {
    credits != UsageCredits::No
}

/// What drafts would cost, and who would write them.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DraftCosts<const N: usize> {
    pub agent: Id,
    /// The most each can cost. None when that is not known or a plan pays.
    pub micro_usd: [Option<u64>; N],
    pub on_plan: bool,
}

pub struct Drafted {
    /// The last event before what the agent was shown.
    pub seq: u64,
    pub agent: Id,
    /// What there is of it, also when the provider broke off.
    pub text: String,
    /// The model came to its end by itself.
    pub complete: bool,
    /// Why it did not. Also None when nobody can say.
    pub why: Option<Why>,
    pub problem: Option<ProviderProblem>,
    /// What it was made from.
    pub counts: Counts,
    /// The ids of all of that. See [`View::made_from`].
    pub made_from: Vec<String>,
    /// What was read for something in the conversation, so that it can repeat it.
    pub has_read: HasRead,
    /// None when the provider has refused the request, which is free.
    pub cost: Option<Cost>,
}

/// Why the text of a draft is not all of it, where that is no
/// [`Drafted::problem`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Why {
    Stopped,
    TooLong,
    Declined,
}

/// The same, with what the agent answers, and what they would be made from.
pub(in crate::services) struct Offer<const N: usize> {
    pub costs: DraftCosts<N>,
    pub model: ModelName,
    /// Whether usage credits would pay and not the plan.
    pub credits: UsageCredits,
    pub counts: Counts,
}

/// Only collects the text.
#[derive(Default)]
struct Collect(String);

impl Errand for Collect {
    fn started(&mut self, _: ContextUse) -> Job {
        Box::new(|_| Ok(()))
    }

    fn text(&mut self, text: &str) -> bool {
        self.0.push_str(text);
        self.0.len() <= MAX_REPLY
    }

    fn ended(&mut self, _: How) -> Job {
        Box::new(|_| Ok(()))
    }
}

/// A count in one of two lists of [`super::runner::Traffic`], taken back when
/// dropped. Text must not be read for a draft and deleted at the same time.
///
/// A draft gives way to any purge in its session, which takes only a moment. A
/// purge puts itself on its list and looks for drafts after that, inside its
/// transaction, where it knows which conversations show the text. It gives way
/// to a draft of one of those. So of two that begin at the same moment at least
/// one sees the other.
pub(super) struct Counted {
    chat: Chat,
    what: What,
}

enum What {
    Draft(Place),
    /// In one session, or in all of them.
    Purge(Option<Id>),
}

impl Counted {
    /// None while something is being deleted in the session.
    pub(super) fn draft(chat: &Chat, place: &Place) -> Option<Self> {
        let mut traffic = lock(&chat.inner.traffic);
        let here = Some(place.session.clone());
        if [None, here]
            .iter()
            .any(|it| traffic.purging.contains_key(it))
        {
            return None;
        }
        *traffic.drafting.entry(place.clone()).or_default() += 1;
        Some(Self {
            chat: chat.clone(),
            what: What::Draft(place.clone()),
        })
    }

    /// None for a purge that can reach into every session.
    pub(super) fn purge(chat: &Chat, session: Option<Id>) -> Self {
        let mut traffic = lock(&chat.inner.traffic);
        *traffic.purging.entry(session.clone()).or_default() += 1;
        Self {
            chat: chat.clone(),
            what: What::Purge(session),
        }
    }
}

impl Drop for Counted {
    fn drop(&mut self) {
        let mut traffic = lock(&self.chat.inner.traffic);
        match &self.what {
            What::Draft(place) => one_less(&mut traffic.drafting, place),
            What::Purge(session) => one_less(&mut traffic.purging, session),
        }
    }
}

fn one_less<K: Eq + Hash>(counts: &mut HashMap<K, usize>, key: &K) {
    if let Some(count) = counts.get_mut(key) {
        *count -= 1;
        if *count == 0 {
            counts.remove(key);
        }
    }
}

pub(super) fn busy() -> ChatError {
    ChatError::refused(
        "session_busy",
        "something is being written that this text is part of; wait or stop it first",
    )
}

impl Chat {
    /// Returns when the draft is written. Dropping the future ends it. Is never
    /// asked about: a draft belongs to no burst, so only the limit of the day
    /// can refuse it.
    pub async fn draft(&self, draft: Draft) -> Result<Drafted, ChatError> {
        self.draft_until(draft, None).await
    }

    /// The same, for somebody who can stop it. What it cost until then is known.
    pub(in crate::services) async fn draft_until(
        &self,
        draft: Draft,
        stop: Option<Stop>,
    ) -> Result<Drafted, ChatError> {
        let Draft {
            place,
            purpose,
            agent,
            instruction,
            shown,
            model,
        } = draft;
        let _drafting = Counted::draft(self, &place).ok_or_else(busy)?;
        let here = place.clone();
        let (seq, has_read, found) = self
            .read(move |r| {
                let found = drafter(r, &here, purpose, agent)?;
                if let Some((_, view)) = &found {
                    settings::check_chosen(r, view.provider.pays())?;
                }
                Ok((newest(r)?, has_read(r, &here)?, found))
            })
            .await?;
        let (agent, view) = found.ok_or_else(|| {
            ChatError::refused(
                "nobody_to_answer",
                "the agent is archived or not in this session",
            )
        })?;
        // The request goes out with what was just read, so nobody else can come in
        // after this.
        if model.is_some_and(|shown| shown != its_model(&view)) {
            return Err(ChatError::refused(
                "price_changed",
                "the agent answers with another model now than the one that was shown",
            ));
        }
        if view.counts.messages == 0 {
            return Err(ChatError::refused(
                "nothing_said",
                "nobody has said anything here yet that this could be written from",
            ));
        }
        let request = view.render.draft(view.model, &instruction);
        let known = self.known(&place.session, &agent, &request, view.recorded.as_ref());
        let order = Order {
            provider: view.provider,
            request: &request,
            purpose: purpose.as_str(),
            belongs: Belongs {
                session: Some(place.session),
                agent: Some(agent.clone()),
                ..Belongs::default()
            },
            burst: None,
            known: known.as_ref(),
            approval: &mut None,
            shown: Some(shown),
            leave: None,
            parked: &mut Parked::default(),
            sign_in: &mut None,
        };
        let (text, Done { how, cost, .. }) = self.collect(order, stop).await?;
        Ok(Drafted {
            seq,
            agent,
            text,
            complete: how == How::Done(StopReason::EndTurn),
            why: match how {
                How::Stopped(_) => Some(Why::Stopped),
                How::TooLong | How::Done(StopReason::MaxTokens | StopReason::ContextWindow) => {
                    Some(Why::TooLong)
                }
                How::Done(StopReason::Refusal) => Some(Why::Declined),
                // The second is for a reply that looks at files, which is no draft.
                How::Done(_) | How::Asked | How::Failed(_) => None,
            },
            problem: match how {
                How::Failed(err) => Some(problem(err)),
                _ => None,
            },
            counts: view.counts,
            made_from: view.made_from,
            has_read,
            cost,
        })
    }

    /// Who would write a draft about this conversation, and the most it can cost
    /// for each of these instructions. That is what a draft would set aside, by
    /// the same calculation. None when nobody can write one. Sends nothing.
    pub async fn draft_prices<T: AsRef<str>, const N: usize>(
        &self,
        place: Place,
        instructions: [T; N],
    ) -> Result<Option<DraftCosts<N>>, ChatError> {
        // Of all purposes only a brief is not made from everything.
        let offer = self.offer(place, DraftPurpose::Recap, None, instructions);
        Ok(offer.await?.map(|offer| offer.costs))
    }

    /// The same for this purpose and this agent, and with what it is made from.
    pub(in crate::services) async fn offer<T: AsRef<str>, const N: usize>(
        &self,
        place: Place,
        purpose: DraftPurpose,
        agent: Option<Id>,
        instructions: [T; N],
    ) -> Result<Option<Offer<N>>, ChatError> {
        let session = place.session.clone();
        let found = self
            .read(move |r| {
                let Some((agent, view)) = drafter(r, &place, purpose, agent)? else {
                    return Ok(None);
                };
                let prices = settings::prices(r, view.provider, &view.model)?;
                Ok(Some((agent, view, prices)))
            })
            .await?;
        let Some((agent, view, prices)) = found else {
            return Ok(None);
        };
        let model = its_model(&view);
        let credits = self.inner.till.credits(view.provider, Some(&session));
        let micro_usd = instructions.map(|instruction| {
            let render = view.render.clone();
            let request = render.draft(view.model.clone(), instruction.as_ref());
            let known = self.known(&session, &agent, &request, view.recorded.as_ref());
            let quote = quote(view.provider, &request, &prices, known.as_ref());
            quote.reserve.map(MicroUsd::get)
        });
        Ok(Some(Offer {
            costs: DraftCosts {
                agent,
                micro_usd,
                on_plan: view.provider.pays() == Pays::Plan,
            },
            model,
            credits,
            counts: view.counts,
        }))
    }

    /// Ask a model for one token, to find out whether the key and the model are
    /// good. It costs a little and counts like everything else.
    pub async fn test_provider(&self, params: ModelName) -> Result<ProviderTest, ChatError> {
        let provider = settings::provider(&params.provider)?;
        settings::model(&params.model)?;
        let mut hello = Render::default();
        let (role, text) = (Role::User, "Hello".to_owned());
        hello.push(Part::Conversation, Block { role, text });
        let order = Order {
            provider,
            request: &hello.request(params.model).max_tokens(1),
            purpose: "test",
            belongs: Belongs::default(),
            burst: None,
            known: None,
            approval: &mut None,
            shown: None,
            leave: None,
            parked: &mut Parked::default(),
            sign_in: &mut None,
        };
        let (_, done) = self.collect(order, None).await?;
        Ok(ProviderTest {
            problem: match done.how {
                How::Failed(err) => Some(problem(err)),
                _ => None,
            },
        })
    }

    /// What the user's LiteLLM proxy says it has. Its words are not passed on as
    /// they are: what could be no id of a model is only counted.
    pub async fn list_proxy_models(&self) -> Result<LiteLlmModels, ChatError> {
        let (address, found) = self.inner.till.proxy_models().await.map_err(refused)?;
        let (list, trouble) = match found {
            Ok(list) => (list, None),
            Err(err) => (ModelList::default(), Some(problem(err))),
        };
        let mut left_out = list.left_out;
        let mut seen = HashSet::new();
        let mut models = list.names;
        models.retain(|name| {
            let good = words::model(name).is_ok();
            left_out += usize::from(!good);
            // A name can be there for each place that serves it.
            good && seen.insert(name.clone())
        });
        Ok(LiteLlmModels {
            address: address.as_str().to_owned(),
            models,
            left_out: u64::try_from(left_out).unwrap_or(u64::MAX),
            problem: trouble,
        })
    }

    /// Which models the user has on a plan, as far as that is known. With `by`, a request
    /// of the app's, the company can be asked. That there is no list is no error: an
    /// agent can have any model whose id the user knows.
    pub(in crate::services) async fn plan_models(
        &self,
        id: ProviderId,
        by: Option<AppOrigin>,
    ) -> Result<PlanModelList, ChatError> {
        Ok(match self.inner.till.plan_models(id, by).await? {
            Ok(models) => PlanModelList {
                models,
                missing: None,
            },
            Err(why) => PlanModelList {
                models: Vec::new(),
                missing: Some(why),
            },
        })
    }

    /// None when nobody can stop it.
    async fn collect(
        &self,
        order: Order<'_>,
        stop: Option<Stop>,
    ) -> Result<(String, Done), ChatError> {
        let mut text = Collect::default();
        let stop = stop.unwrap_or_else(|| Stop::new().1);
        let done = self.inner.till.call(order, &mut text, stop).await;
        Ok((text.0, done.map_err(refused)?))
    }
}

/// This agent of a session, or its lead when that one cannot write or when it is
/// None. None when nobody can.
pub(in crate::services) fn writer(
    db: &impl Rows,
    session: &Id,
    wanted: Option<&str>,
) -> Result<Option<Id>, ChatError> {
    let all = participants(db, session)?.ok_or_else(send::no_session)?;
    let mut here = all.agents.iter().filter(|it| history::can_reply(it));
    let wanted = here.find(|it| Some(it.id.as_str()) == wanted);
    let wanted = wanted.map(|it| it.id.clone());
    Ok(wanted.or_else(|| history::lead(&all)))
}

/// The agent that writes a draft and what it sees. None when it cannot.
fn drafter(
    db: &impl Rows,
    place: &Place,
    purpose: DraftPurpose,
    agent: Option<Id>,
) -> Result<Option<(Id, View)>, ChatError> {
    let all = participants(db, &place.session)?.ok_or_else(send::no_session)?;
    threads::check_exists(db, place)?;
    let agent = match agent {
        Some(agent) => Some(agent),
        None => history::last_speaker(db, place)?.or_else(|| history::lead(&all)),
    };
    let Some(agent) = agent else {
        return Ok(None);
    };
    let (tools, only) = (history::Tools::None, purpose.made_from());
    let view = history::view_of(db, place, &agent, tools, only)?;
    Ok(view.map(|view| (agent, view)))
}

/// What the agent of this view answers with.
fn its_model(view: &View) -> ModelName {
    ModelName {
        provider: view.provider.as_str().to_owned(),
        model: view.model.clone(),
    }
}

/// Why a request was not sent, for somebody who cannot be asked.
fn refused(held: Held) -> ChatError {
    match held {
        Held::Dearer(pays, reserve) => {
            let now = match (pays, reserve) {
                (Pays::Plan, _) => "a request to a plan, which usage credits can pay".to_owned(),
                (Pays::Money, Some(reserve)) => format!("up to {reserve}"),
                (Pays::Money, None) => "nobody knows how much".to_owned(),
            };
            ChatError::refused(
                "price_changed",
                format!("what it can cost, or who pays, is not what was shown: {now}"),
            )
        }
        Held::Store(err) => ChatError::Store(err),
        Held::Refused(Refusal::LimitsNotSet) => settings::not_chosen(Pays::Money),
        Held::Refused(Refusal::PlanLimitsNotSet) => settings::not_chosen(Pays::Plan),
        Held::Refused(refusal) => {
            let message = match &refusal {
                Refusal::PriceUnknown => {
                    "nobody knows what the model costs; enter its price, or turn both limits off"
                        .to_owned()
                }
                Refusal::ContextFull { .. } => {
                    "the conversation is longer than the model can read".to_owned()
                }
                Refusal::DailyStop { spent, limit, .. } => {
                    format!("this could pass the limit of the day: {spent} of {limit} are spent")
                }
                Refusal::PlanDailyStop { used, limit } => format!(
                    "the limit of the day for plans is reached: {used} of {limit} requests are sent"
                ),
                Refusal::LimitsNotSet
                | Refusal::PlanLimitsNotSet
                | Refusal::Ask(_)
                | Refusal::PlanAsk(_) => "it needs a yes first".to_owned(),
            };
            ChatError::refused(refusal.code(), message)
        }
        Held::NoKey => ChatError::refused("no_key", "there is no API key for this provider"),
        Held::NoAddress => ChatError::refused("no_address", "there is no address for LiteLLM"),
        Held::NotChosen => ChatError::refused(
            "model_not_chosen",
            "the user has not chosen this model of LiteLLM",
        ),
        Held::Keys(code) => {
            ChatError::refused(code, "the place where keys are kept did not allow this")
        }
        Held::NoProvider => ChatError::refused(
            "provider_unavailable",
            "the engine could not set up a connection; its log says more",
        ),
        Held::Plan(held) => ChatError::refused(held.code, held.message),
        // The last three are for a reply that looks at files, which is no draft.
        Held::Stopped | Held::Rest(_) | Held::Full | Held::Changed(_) => {
            ChatError::refused("stopped", "it was stopped")
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Nothing is sent that costs more than the user has seen, or that is paid for in
    /// another way. That is also so when it would be less for them.
    #[test]
    fn covers_what_was_shown() {
        use UsageCredits::{Allowed, Asks, No};
        let plan = |shown| Shown::of(None, Some(true)).with_credits(shown);
        let money = |shown| Shown::of(shown, Some(false)).with_credits(No);
        let usd = |it: u64| Some(MicroUsd::new(it));
        for (shown, pays, credits, reserve, is_covered) in [
            (money(Some(9)), Pays::Money, No, usd(9), true),
            (money(Some(9)), Pays::Money, No, usd(10), false),
            (money(Some(9)), Pays::Money, No, None, false),
            (money(None), Pays::Money, No, None, true),
            (money(None), Pays::Money, No, usd(1), false),
            (money(Some(9)), Pays::Plan, No, None, false),
            (plan(No), Pays::Money, No, usd(0), false),
            (plan(No), Pays::Plan, No, None, true),
            (plan(No), Pays::Plan, Allowed, None, false),
            (plan(Asks), Pays::Plan, Allowed, None, true),
            (plan(Allowed), Pays::Plan, Allowed, None, true),
            (plan(Allowed), Pays::Plan, No, None, false),
            // For those who are not told of credits.
            (Shown::of(None, Some(true)), Pays::Plan, Allowed, None, true),
        ] {
            assert_eq!(
                shown.covers(pays, credits, reserve),
                is_covered,
                "{shown:?} {pays:?} {credits:?} {reserve:?}"
            );
        }
    }
}
