//! One request to a provider, within the spending limits.
//!
//! [`Call::admit`] decides whether a request may be sent at all, and sets aside
//! what it can cost. [`Call::start`] gives the [`Reply`], which sends the
//! request when it is first read. [`Reply::finish`] says what it cost, however
//! it ended: complete, broken off, or stopped by the user.

use std::{error, fmt};

use goober_secrets::Secret;

use crate::money::MicroUsd;
use crate::prices::{Price, Prices};
use crate::provider::{
    Billed, BoxFuture, ChatProvider, ChatStream, Chunk, ProviderError, ProviderId, ProviderRequest,
    Usage,
};
use crate::spend::{Approval, Ask, Ledger, Limits, Over, OverPlan, Pays, PlanAsk, Reservation};
use crate::tokens::{KnownPrefix, estimate, most_of_any_round, most_of_the_end};
use crate::tools::{Room, TEXT_PER_ROUND};

/// From this share of what a model can read on, the conversation is getting too
/// long for it.
const WARN_PERCENT: u64 = 80;

/// How many tokens a prompt on a plan can have beside what Goober sent, and how
/// many a reply can have there. Both are more than there ever are.
const PLAN_PROMPT: u64 = 20_000;
const PLAN_REPLY: u64 = 200_000;

/// Why a request was not sent.
#[derive(Debug, PartialEq, Eq)]
pub enum Refusal {
    /// The user has not decided on both limits yet.
    LimitsNotSet,
    /// A limit is on, and nobody knows what the model costs.
    PriceUnknown,
    /// The conversation is longer than the model can read.
    ContextFull { tokens: u64, window: u64 },
    /// The user has to say yes first. See [`Ask::approve`].
    Ask(Ask),
    /// The request could pass the limit of the day.
    DailyStop {
        reserve: MicroUsd,
        spent: MicroUsd,
        limit: MicroUsd,
    },
    /// A plan pays, and the user has not decided on both limits for that yet.
    PlanLimitsNotSet,
    /// The user has to say yes to more requests first. See [`PlanAsk::approve`].
    PlanAsk(PlanAsk),
    /// As many requests as there can be on one day went to plans.
    PlanDailyStop { used: u64, limit: u64 },
}

impl Refusal {
    /// That the limits are not chosen which hold for a request paid like this.
    pub fn not_set(pays: Pays) -> Self {
        match pays {
            Pays::Money => Self::LimitsNotSet,
            Pays::Plan => Self::PlanLimitsNotSet,
        }
    }

    /// Stable machine-readable code.
    pub fn code(&self) -> &'static str {
        match self {
            Self::LimitsNotSet => "limits_not_set",
            Self::PriceUnknown => "price_unknown",
            Self::ContextFull { .. } => "context_full",
            Self::Ask(_) => "ask_to_continue",
            Self::DailyStop { .. } => "daily_stop",
            Self::PlanLimitsNotSet => "plan_limits_not_set",
            Self::PlanAsk(_) => "plan_ask_to_continue",
            Self::PlanDailyStop { .. } => "plan_daily_stop",
        }
    }
}

impl fmt::Display for Refusal {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.code())?;
        match self {
            Self::LimitsNotSet | Self::PriceUnknown | Self::PlanLimitsNotSet => Ok(()),
            Self::ContextFull { tokens, window } => write!(f, ": {tokens} of {window} tokens"),
            Self::Ask(ask) => write!(f, ": up to {} more", ask.reserve),
            Self::DailyStop { spent, limit, .. } => write!(f, ": {spent} of {limit}"),
            Self::PlanAsk(ask) => write!(f, ": up to {} more requests", ask.more),
            Self::PlanDailyStop { used, limit } => write!(f, ": {used} of {limit} requests"),
        }
    }
}

impl error::Error for Refusal {}

/// How full the model is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ContextUse {
    /// About how many tokens the prompt has.
    pub tokens: u64,
    /// How many it can have. None when that is not known for the model.
    pub window: Option<u64>,
}

impl ContextUse {
    /// Time to warn, and to suggest a new session.
    pub fn nearly_full(&self) -> bool {
        self.window.is_some_and(|window| {
            u128::from(self.tokens) * 100 >= u128::from(window) * u128::from(WARN_PERCENT)
        })
    }
}

/// How a cost was found.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CostBasis {
    /// From the tokens the provider reported.
    Measured,
    /// The provider did not report all of them. The amount is the most it can
    /// have been.
    Estimated,
    /// Nobody knows: the model has no price, or it was for a plan and may have been
    /// paid for in another way.
    Unknown,
    /// A plan of the user's pays. There is no amount, and there never will be.
    Plan,
}

impl CostBasis {
    /// Stable name, as stored.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Measured => "measured",
            Self::Estimated => "estimated",
            Self::Unknown => "unknown",
            Self::Plan => "plan",
        }
    }
}

/// How a request ended, for the books.
#[derive(Debug, PartialEq, Eq)]
pub struct Settlement {
    /// False when the provider refused the request or never got it. Then it was
    /// free, and there is no usage to write down.
    pub billed: bool,
    /// As far as the provider reported it.
    pub usage: Usage,
    /// None when the model has no price or it was for a plan. Never zero for not
    /// knowing.
    pub cost: Option<MicroUsd>,
    /// [`CostBasis::Plan`] only when it is known that the plan has paid.
    pub basis: CostBasis,
    /// Requests that whoever answers for a plan can have made by itself, beyond this
    /// one. The ledgers have them, and who has paid for one paid for the others.
    pub further: u64,
    /// Pass it with the agent's next request, for a closer estimate.
    pub known: Option<KnownPrefix>,
    /// Whether the model can use tools, if this has shown it: it asked for
    /// something, or it answered only once there were none. See
    /// [`Support::of`](crate::tools::Support::of).
    pub takes_tools: Option<bool>,
    /// It was refused with marks and answered without. See [`Call::marking`].
    pub refused_marks: bool,
    /// What is left of a yes to the rest of the reply. It belongs to the next
    /// request of the same reply.
    pub approval: Option<Approval>,
}

/// What [`Call::admit`] goes by.
pub struct Terms<'a> {
    pub prices: &'a Prices,
    pub limits: &'a Limits,
    /// Everything spent today, by the whole app.
    pub day: &'a Ledger,
    /// The burst this request is part of. None for a draft or a key test.
    pub burst: Option<&'a Ledger>,
    /// From the agent's last reply.
    pub known: Option<&'a KnownPrefix>,
    /// The user's answer to an earlier [`Refusal::Ask`].
    pub approval: Option<Approval>,
}

/// What a request is like before it is sent.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Quote {
    /// The most it can cost. None when the model has no price or a plan pays.
    pub reserve: Option<MicroUsd>,
    pub context: ContextUse,
}

/// What [`Call::admit`] would set aside for a request. Sends nothing and sets
/// nothing aside, so it can be shown to the user first.
pub fn quote(
    provider: ProviderId,
    request: &ProviderRequest,
    prices: &Prices,
    known: Option<&KnownPrefix>,
) -> Quote {
    let model = prices.model(provider, &request.model);
    let estimate = estimate(request, known);
    let price = price_of(provider, model.price);
    Quote {
        reserve: price.map(|it| it.reserve(provider, estimate.at_most, request.max_tokens)),
        context: ContextUse {
            tokens: estimate.likely,
            window: model.context,
        },
    }
}

/// A plan has no price for one request, whatever the table says.
fn price_of(provider: ProviderId, price: Option<Price>) -> Option<Price> {
    price.filter(|_| provider.pays() == Pays::Money)
}

/// The most that a reply can still cost, from this request on: each round is
/// longer than the one before by what the agent wrote and by what its tools
/// brought, and at the end comes one more that allows no calls. None when the
/// model has no price.
///
/// This is the one place where that is worked out. What is set aside for the
/// requests of a reply is together never more.
pub fn reply_ceiling(
    provider: ProviderId,
    request: &ProviderRequest,
    prices: &Prices,
    known: Option<&KnownPrefix>,
    room: Room,
) -> Option<MicroUsd> {
    let price = price_of(provider, prices.model(provider, &request.model).price)?;
    let mut prompt = estimate(request, known).at_most;
    let mut text = u64::try_from(room.text).unwrap_or(u64::MAX);
    let mut sum = MicroUsd::ZERO;
    let mut add = |prompt| {
        let most = price.reserve(provider, prompt, request.max_tokens);
        sum = sum.plus(most);
    };
    if request.has_tools() {
        for _ in 0..room.rounds {
            add(prompt);
            let brought = text.min(TEXT_PER_ROUND as u64);
            text -= brought;
            let more = most_of_any_round(request.max_tokens) + brought;
            prompt = prompt.saturating_add(more);
        }
        prompt = prompt.saturating_add(most_of_the_end());
    }
    add(prompt);
    Some(sum)
}

/// Whether the limits have room for one more request to a plan. For whoever has
/// something else to do before [`Call::admit`], which says it again: nothing is
/// counted here.
pub fn check_plan(limits: &Limits, day: &Ledger, burst: Option<&Ledger>) -> Result<(), Refusal> {
    if limits.unset(Pays::Plan) {
        return Err(Refusal::PlanLimitsNotSet);
    }
    limits.plan.check(day, burst).map_err(over_a_plan)
}

fn over_a_plan(over: OverPlan) -> Refusal {
    match over {
        OverPlan::Burst(ask) => Refusal::PlanAsk(ask),
        OverPlan::Day { used, limit } => Refusal::PlanDailyStop { used, limit },
    }
}

/// A request that may be sent. Dropping it gives back what was set aside.
pub struct Call<'a> {
    provider: &'a dyn ChatProvider,
    request: ProviderRequest,
    price: Option<Price>,
    reservation: Reservation,
    context: ContextUse,
}

impl<'a> Call<'a> {
    /// Checks a request against the limits and sets aside what it can cost.
    /// Nothing is sent yet, and nothing ever is after a refusal.
    pub fn admit(
        provider: &'a dyn ChatProvider,
        request: ProviderRequest,
        terms: Terms<'_>,
    ) -> Result<Self, Refusal> {
        let id = provider.id();
        let pays = id.pays();
        if terms.limits.unset(pays) {
            return Err(Refusal::not_set(pays));
        }
        let model = terms.prices.model(id, &request.model);
        let price = price_of(id, model.price);
        if pays == Pays::Money && price.is_none() && terms.limits.any() {
            return Err(Refusal::PriceUnknown);
        }
        let Quote { reserve, context } = quote(id, &request, terms.prices, terms.known);
        if let Some(window) = context.window
            && context.tokens > window
        {
            return Err(Refusal::ContextFull {
                tokens: context.tokens,
                window,
            });
        }
        let Terms {
            limits,
            day,
            burst,
            approval,
            ..
        } = terms;
        let reservation = match pays {
            Pays::Money => Reservation::make(limits, day, burst, reserve, approval).map_err(
                |over| match over {
                    Over::Burst(ask) => Refusal::Ask(ask),
                    Over::Day { spent, limit } => Refusal::DailyStop {
                        reserve: reserve.unwrap_or_default(),
                        spent,
                        limit,
                    },
                },
            )?,
            Pays::Plan => Reservation::on_a_plan(&limits.plan, day, burst).map_err(over_a_plan)?,
        };
        Ok(Self {
            provider,
            request,
            price,
            reservation,
            context,
        })
    }

    /// Tells a proxy up to where to cache, for a model that is known to be
    /// Anthropic's: see [`LiteLlm::is_marked`](crate::provider::LiteLlm::is_marked).
    /// What was set aside stays, because it is for a prompt that nobody has cached.
    /// If the proxy refuses it, the request goes out once more without.
    #[must_use]
    pub fn marking(mut self) -> Self {
        self.request.marked = true;
        self
    }

    /// The most it can cost. None when the model has no price or a plan pays.
    pub fn reserve(&self) -> Option<MicroUsd> {
        self.reservation.amount()
    }

    pub fn context(&self) -> ContextUse {
        self.context
    }

    /// The request is sent when [`Reply::next`] is first awaited.
    pub fn start(self, key: &'a Secret) -> Reply<'a> {
        Reply {
            call: self,
            key,
            stage: Stage::NotSent,
            usage: Usage::default(),
            came: false,
            refused_marks: false,
            refused_tools: false,
            takes_tools: None,
            on_plan: false,
            further: 0,
        }
    }
}

/// A reply on its way.
///
/// To stop it, stop reading and call [`finish`](Self::finish). Dropping it
/// closes the connection as well, and counts the most it can have cost.
pub struct Reply<'a> {
    call: Call<'a>,
    key: &'a Secret,
    stage: Stage<'a>,
    usage: Usage,
    /// Something of the reply was there, or shows that the model had begun.
    came: bool,
    /// It was sent once more without marks.
    refused_marks: bool,
    /// It was sent once more without tools.
    refused_tools: bool,
    takes_tools: Option<bool>,
    /// It has ended, and it is known that a plan has paid for it.
    on_plan: bool,
    /// It has ended, and so many more requests can have been made for it.
    further: u64,
}

enum Stage<'a> {
    NotSent,
    Waiting(BoxFuture<'a, Result<ChatStream, ProviderError>>),
    Streaming(ChatStream),
    Ended(Billed),
}

impl Reply<'_> {
    /// The next piece, or None after the last one. Nothing is lost when the
    /// future is dropped before it is ready, so it can wait next to a signal to
    /// stop.
    pub async fn next(&mut self) -> Option<Chunk> {
        loop {
            match &mut self.stage {
                Stage::NotSent => {
                    self.call.reservation.sent();
                    let sending = self.call.provider.stream(&self.call.request, self.key);
                    self.stage = Stage::Waiting(sending);
                }
                Stage::Waiting(sending) => match sending.await {
                    Ok(stream) => self.stage = Stage::Streaming(stream),
                    Err(error) if self.can_do_with_less(error) => self.leave_out(error),
                    Err(error) => {
                        self.stage = Stage::Ended(error.billed());
                        return Some(Chunk::Error(error));
                    }
                },
                Stage::Streaming(stream) => {
                    let mut chunk = stream.next().await;
                    if matches!(chunk, None | Some(Chunk::Done(_) | Chunk::Error(_))) {
                        // Before anything is said to be free. A model that has only
                        // thought is paid for too.
                        self.came |= stream.may_have_begun();
                        self.on_plan = stream.on_plan();
                        self.further = stream.further();
                    }
                    match &mut chunk {
                        Some(Chunk::Usage(usage)) => {
                            self.usage = *usage;
                            self.came = true;
                        }
                        Some(Chunk::Text(_)) => self.works(),
                        Some(Chunk::Asks(asked)) => {
                            asked.wrote = self.usage.output_tokens;
                            self.takes_tools = Some(true);
                            self.came = true;
                        }
                        // A proxy can have said that all is well before it knew.
                        Some(Chunk::Error(error)) if self.can_do_with_less(*error) => {
                            self.leave_out(*error);
                            continue;
                        }
                        Some(Chunk::Error(ProviderError::Plan(fault))) if fault.is_unread() => {
                            self.stage = Stage::Ended(Billed::No);
                        }
                        // It was not read either. The program of a plan sees that by
                        // itself and doesn't even ask.
                        Some(Chunk::Error(ProviderError::ContextFull)) if !self.came => {
                            self.stage = Stage::Ended(Billed::No);
                        }
                        // Whatever the error, the model had begun to work.
                        Some(Chunk::Error(_)) | None => {
                            self.stage = Stage::Ended(Billed::Maybe);
                        }
                        Some(Chunk::Done(_)) => {
                            self.works();
                            self.stage = Stage::Ended(Billed::Maybe);
                        }
                    }
                    return chunk;
                }
                Stage::Ended(_) => return None,
            }
        }
    }

    fn works(&mut self) {
        self.came = true;
        if self.refused_tools {
            self.takes_tools = Some(false);
        }
    }

    /// Only as long as nothing came. What came was paid for, and the user may
    /// have read it.
    ///
    /// Every model on a plan of Claude's takes tools, and its program was started for
    /// this one try.
    fn can_do_with_less(&self, error: ProviderError) -> bool {
        let request = &self.call.request;
        let is_worth_it =
            request.can_do_without_marks(error) || request.can_do_without_tools(error);
        !self.came && !self.call.provider.id().is_a_program() && is_worth_it
    }

    /// The same once more on what was set aside for the first try, which was
    /// refused, so it cost nothing. First without marks, which nobody misses. If
    /// that doesn't help, without tools and without a word that there are any.
    fn leave_out(&mut self, error: ProviderError) {
        let request = &mut self.call.request;
        if request.can_do_without_marks(error) {
            request.marked = false;
            self.refused_marks = true;
        } else {
            request.take_back_tools();
            self.refused_tools = true;
        }
        self.stage = Stage::NotSent;
    }

    /// Ends the reply, closing the connection if it is still open, and puts its
    /// cost into the ledgers.
    pub fn finish(self) -> Settlement {
        let id = self.call.provider.id();
        let believed = id.counts_truly() || is_possible(id.pays(), &self.call.request, &self.usage);
        let Call {
            request,
            price,
            mut reservation,
            ..
        } = self.call;
        let (billed, on_plan, further) = match self.stage {
            Stage::NotSent => (Billed::No, false, 0),
            Stage::Waiting(_) => (Billed::Maybe, false, 0),
            Stage::Streaming(mut stream) => {
                let on_plan = stream.on_plan();
                (Billed::Maybe, on_plan, stream.further())
            }
            Stage::Ended(billed) => (billed, self.on_plan, self.further),
        };
        if billed == Billed::No {
            return Settlement {
                billed: false,
                usage: Usage::default(),
                cost: Some(MicroUsd::ZERO),
                basis: CostBasis::Measured,
                further: 0,
                known: None,
                takes_tools: None,
                refused_marks: false,
                approval: reservation.give_back(),
            };
        }
        let usage = if believed {
            self.usage
        } else {
            let provider = id.as_str();
            tracing::warn!(
                provider,
                "a provider reported more tokens than the request can have used"
            );
            Usage::default()
        };
        let price = price.map(|it| if request.marked { it.with_marks() } else { it });
        let measured = |price: &Price| price.of(&usage, usage.output_tokens?);
        let (cost, basis) = match &price {
            None if id.pays() == Pays::Plan && on_plan => (None, CostBasis::Plan),
            None => (None, CostBasis::Unknown),
            Some(price) => match measured(price) {
                Some(cost) => (Some(cost), CostBasis::Measured),
                // With the length of the prompt known, only the reply is
                // guessed. Otherwise it is what was set aside.
                None => (
                    price
                        .of(&usage, u64::from(request.max_tokens))
                        .or(reservation.amount()),
                    CostBasis::Estimated,
                ),
            },
        };
        // The end of the last request is in its count and in no other request.
        let known = usage.prompt_tokens().filter(|_| !request.is_last());
        reservation.with_further(further);
        Settlement {
            billed: true,
            usage,
            cost,
            basis,
            further,
            known: known.map(|tokens| KnownPrefix::new(&request, tokens)),
            takes_tools: self.takes_tools,
            // If tools had to go as well, it was those.
            refused_marks: self.refused_marks && !self.refused_tools && self.came,
            approval: reservation.settle(cost),
        }
    }
}

/// Whether a request can have used this much: no more than one token for each
/// byte of the prompt, and a reply no longer than the longest asked for.
/// Measured without what was said about earlier prompts, so that a number that
/// was too low once does not make the right one impossible later.
///
/// Who answers for a plan can't be asked for a shorter reply, and puts something of
/// its own before the conversation.
fn is_possible(pays: Pays, request: &ProviderRequest, usage: &Usage) -> bool {
    let prompt = usage.prompt_tokens().unwrap_or(0);
    let reply = usage.output_tokens.unwrap_or(0);
    let (more, longest) = match pays {
        Pays::Money => (0, u64::from(request.max_tokens)),
        Pays::Plan => (PLAN_PROMPT, PLAN_REPLY),
    };
    prompt <= estimate(request, None).at_most.saturating_add(more) && reply <= longest
}

#[cfg(test)]
#[path = "call_round_tests.rs"]
mod round_tests;
#[cfg(test)]
#[path = "call_tests.rs"]
mod tests;
