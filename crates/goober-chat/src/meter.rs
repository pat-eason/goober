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
use crate::tokens::{KnownPrefix, length};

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

/// How many tokens each part has. Together they are the total.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Shares([u64; 5]);

impl Shares {
    pub fn of(&self, part: Part) -> u64 {
        self.0[part as usize]
    }

    /// Splits a number by size, so that the pieces add up to it again: each is
    /// rounded down, and what is left goes to those that lost the most.
    fn split(tokens: u64, sizes: [u64; 5]) -> Self {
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
        let mut order = [0, 1, 2, 3, 4];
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
    let (blocks, tokens) = known.map_or((0, 0), |known| (known.blocks, known.tokens));

    let mut before = [0; 5];
    let mut after = [0; 5];
    for (text, part) in request.system.iter().zip(&parts.system) {
        before[*part as usize] += length(text);
    }
    for (at, (block, part)) in request.blocks.iter().zip(&parts.blocks).enumerate() {
        let sizes = if at < blocks { &mut before } else { &mut after };
        sizes[*part as usize] += length(&block.text);
    }

    let own = |block: &crate::context::Block| block.role == Role::Assistant;
    let new = &request.blocks[blocks..];
    let counted =
        known.is_some_and(KnownPrefix::is_certain) && new.len() <= 1 && new.iter().all(own);
    let shares = if counted {
        context.tokens = tokens;
        Shares::split(tokens, before)
    } else if known.is_some() {
        let new = Shares::split(context.tokens - tokens, after);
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
