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
use crate::spend::{Approval, Ask, Ledger, Limits, Over, Reservation};
use crate::tokens::{KnownPrefix, estimate};

/// From this share of what a model can read on, the conversation is getting too
/// long for it.
const WARN_PERCENT: u64 = 80;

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
}

impl Refusal {
    /// Stable machine-readable code.
    pub fn code(&self) -> &'static str {
        match self {
            Self::LimitsNotSet => "limits_not_set",
            Self::PriceUnknown => "price_unknown",
            Self::ContextFull { .. } => "context_full",
            Self::Ask(_) => "ask_to_continue",
            Self::DailyStop { .. } => "daily_stop",
        }
    }
}

impl fmt::Display for Refusal {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.code())?;
        match self {
            Self::LimitsNotSet | Self::PriceUnknown => Ok(()),
            Self::ContextFull { tokens, window } => write!(f, ": {tokens} of {window} tokens"),
            Self::Ask(ask) => write!(f, ": up to {} more", ask.reserve),
            Self::DailyStop { spent, limit, .. } => write!(f, ": {spent} of {limit}"),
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
    /// The model has no price.
    Unknown,
}

impl CostBasis {
    /// Stable name, as stored.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Measured => "measured",
            Self::Estimated => "estimated",
            Self::Unknown => "unknown",
        }
    }
}

/// How a request ended, for the books.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Settlement {
    /// False when the provider refused the request or never got it. Then it was
    /// free, and there is no usage to write down.
    pub billed: bool,
    /// As far as the provider reported it.
    pub usage: Usage,
    /// None when the model has no price. Never zero for not knowing.
    pub cost: Option<MicroUsd>,
    pub basis: CostBasis,
    /// Pass it with the agent's next request, for a closer estimate.
    pub known: Option<KnownPrefix>,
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
    /// The most it can cost. None when the model has no price.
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
    let price = model.price;
    Quote {
        reserve: price.map(|it| it.reserve(provider, estimate.at_most, request.max_tokens)),
        context: ContextUse {
            tokens: estimate.likely,
            window: model.context,
        },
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
        if terms.limits.unset() {
            return Err(Refusal::LimitsNotSet);
        }
        let id = provider.id();
        let model = terms.prices.model(id, &request.model);
        if model.price.is_none() && terms.limits.any() {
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
        let reservation = Reservation::make(
            terms.limits,
            terms.day,
            terms.burst,
            reserve,
            terms.approval,
        )
        .map_err(|over| match over {
            Over::Burst(ask) => Refusal::Ask(ask),
            Over::Day { spent, limit } => Refusal::DailyStop {
                reserve: reserve.unwrap_or_default(),
                spent,
                limit,
            },
        })?;
        Ok(Self {
            provider,
            request,
            price: model.price,
            reservation,
            context,
        })
    }

    /// The most it can cost. None when the model has no price.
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
                    Err(error) => {
                        self.stage = Stage::Ended(error.billed());
                        return Some(Chunk::Error(error));
                    }
                },
                Stage::Streaming(stream) => {
                    let chunk = stream.next().await;
                    match &chunk {
                        Some(Chunk::Usage(usage)) => self.usage = *usage,
                        Some(Chunk::Text(_)) => {}
                        // Whatever the error, the model had begun to work.
                        Some(Chunk::Done(_) | Chunk::Error(_)) | None => {
                            self.stage = Stage::Ended(Billed::Maybe);
                        }
                    }
                    return chunk;
                }
                Stage::Ended(_) => return None,
            }
        }
    }

    /// Ends the reply, closing the connection if it is still open, and puts its
    /// cost into the ledgers.
    pub fn finish(self) -> Settlement {
        let trusted = self.call.provider.id().counts_truly();
        let believed = trusted || is_possible(&self.call.request, &self.usage);
        let Call {
            request,
            price,
            reservation,
            ..
        } = self.call;
        let billed = match self.stage {
            Stage::NotSent => Billed::No,
            Stage::Waiting(_) | Stage::Streaming(_) => Billed::Maybe,
            Stage::Ended(billed) => billed,
        };
        if billed == Billed::No {
            reservation.settle(Some(MicroUsd::ZERO));
            return Settlement {
                billed: false,
                usage: Usage::default(),
                cost: Some(MicroUsd::ZERO),
                basis: CostBasis::Measured,
                known: None,
            };
        }
        let usage = if believed {
            self.usage
        } else {
            tracing::warn!("a proxy reported more tokens than the request can have used");
            Usage::default()
        };
        let measured = |price: &Price| price.of(&usage, usage.output_tokens?);
        let (cost, basis) = match &price {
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
        reservation.settle(cost);
        Settlement {
            billed: true,
            usage,
            cost,
            basis,
            known: usage
                .prompt_tokens()
                .map(|tokens| KnownPrefix::new(&request, tokens)),
        }
    }
}

/// Whether a request can have used this much: no more than one token for each
/// byte of the prompt, and a reply no longer than the longest asked for.
/// Measured without what was said about earlier prompts, so that a number that
/// was too low once does not make the right one impossible later.
fn is_possible(request: &ProviderRequest, usage: &Usage) -> bool {
    let prompt = usage.prompt_tokens().unwrap_or(0);
    let reply = usage.output_tokens.unwrap_or(0);
    prompt <= estimate(request, None).at_most && reply <= u64::from(request.max_tokens)
}

#[cfg(test)]
#[path = "call_tests.rs"]
mod tests;
