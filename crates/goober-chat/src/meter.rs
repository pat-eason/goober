//! How much of what an agent can read is in use, and by what.
//!
//! There is no second way to count here. The total is what [`quote`] says about
//! the very request that the agent would get now, which is also what decides
//! whether that request still fits. Every text in it got its [`Part`] where it
//! was written, so the parts have all of the total between them, whatever is
//! added to a prompt later.
//!
//! A provider counts a prompt as a whole and says nothing about what is in it.
//! So the parts are always an estimate: each has the share of the total that it
//! has of the text. The total itself is either one or the other, and
//! [`Reading::counted`] says which.

use crate::call::{ContextUse, quote};
use crate::context::{Part, Parts, Role};
use crate::prices::Prices;
use crate::provider::{ProviderId, ProviderRequest};
use crate::tokens::{KnownPrefix, bytes_of_a_round, bytes_of_the_end, bytes_of_tools, length};

/// What one agent has to read.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Reading {
    pub context: ContextUse,
    /// The provider counted exactly this, for the last reply of the agent, and
    /// the only thing that came after it is that reply. Anything else is an
    /// estimate, also when most of it goes by such a count.
    pub counted: bool,
    pub shares: Shares,
}

/// One number for each part.
type Sizes = [u64; Part::ALL.len()];

/// How many tokens each part has. Together they are the total.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Shares(Sizes);

impl Shares {
    pub fn of(&self, part: Part) -> u64 {
        self.0[part as usize]
    }

    /// Splits a number by size, so that the pieces add up to it again: each is
    /// rounded down, and what is left goes to those that lost the most.
    fn split(tokens: u64, sizes: Sizes) -> Self {
        let all: u128 = sizes.iter().copied().map(u128::from).sum();
        if all == 0 {
            // A provider that counts something where there is no text.
            let mut shares = Self::default();
            shares.0[Part::Instructions as usize] = tokens;
            return shares;
        }
        let exact = sizes.map(|size| u128::from(size) * u128::from(tokens));
        // No larger than `tokens`.
        let mut shares = exact.map(|it| u64::try_from(it / all).unwrap_or(tokens));
        let mut left = tokens - shares.iter().sum::<u64>();
        let mut order = Part::ALL.map(|part| part as usize);
        order.sort_by_key(|at| std::cmp::Reverse(exact[*at] % all));
        for at in order {
            if left == 0 {
                break;
            }
            shares[at] += 1;
            left -= 1;
        }
        Self(shares)
    }

    fn plus(self, other: Self) -> Self {
        let mut sum = self.0;
        for (sum, more) in sum.iter_mut().zip(other.0) {
            *sum += more;
        }
        Self(sum)
    }
}

/// `parts` are those of the view that became this request, and `known` is what
/// the request would be sent with.
pub fn read(
    provider: ProviderId,
    request: &ProviderRequest,
    parts: &Parts,
    prices: &Prices,
    known: Option<&KnownPrefix>,
) -> Reading {
    let mut context = quote(provider, request, prices, known).context;
    let known = known.filter(|known| known.begins(request));
    // Blocks first, and then rounds.
    let (counts, tokens) = known.map_or((0, 0), |known| (known.blocks, known.tokens));

    let mut before = Sizes::default();
    let mut after = Sizes::default();
    for (text, part) in request.system.iter().zip(&parts.system) {
        before[*part as usize] += length(text);
    }
    before[Part::Instructions as usize] += bytes_of_tools(request);
    // The list of plan documents comes with the request and not with the view.
    let of_blocks = parts.blocks.iter().copied();
    let of_blocks = of_blocks.chain(request.has_list.then_some(Part::Plan));
    let blocks = request.blocks.iter().zip(of_blocks);
    let blocks = blocks.map(|(block, part)| (part, length(&block.text)));
    let rounds = request.rounds.iter();
    let rounds = rounds.map(|round| (Part::Files, bytes_of_a_round(request, round)));
    for (at, (part, size)) in blocks.chain(rounds).enumerate() {
        let sizes = if at < counts { &mut before } else { &mut after };
        sizes[part as usize] += size;
    }
    after[Part::Instructions as usize] += bytes_of_the_end(request);

    let own = |block: &crate::context::Block| block.role == Role::Assistant;
    let new = request.blocks.get(counts..).unwrap_or_default();
    let ended = request.blocks.len() + request.rounds.len() == counts + new.len();
    let counted = known.is_some_and(KnownPrefix::is_exact)
        && ended
        && !request.is_last()
        && new.len() <= 1
        && new.iter().all(own);
    let shares = if counted {
        context.tokens = tokens;
        Shares::split(tokens, before)
    } else if known.is_some() {
        let new = Shares::split(context.tokens.saturating_sub(tokens), after);
        Shares::split(tokens, before).plus(new)
    } else {
        let mut all = before;
        for (all, more) in all.iter_mut().zip(after) {
            *all += more;
        }
        Shares::split(context.tokens, all)
    };
    Reading {
        context,
        counted,
        shares,
    }
}

#[cfg(test)]
#[path = "meter_tests.rs"]
mod tests;
