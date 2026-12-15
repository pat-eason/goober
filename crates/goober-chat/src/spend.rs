//! Keeping to the spending limits.
//!
//! Before a request is sent, the most it can cost is set aside in a [`Ledger`].
//! If that does not fit under a limit, nothing is sent. Afterwards the amount
//! set aside is replaced by the real cost.

use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use crate::money::MicroUsd;

/// One spending limit. There is no amount in this crate: the user picks each.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Limit {
    /// The user has not decided. Nothing is sent until they do.
    Unset,
    /// The user wants no limit.
    Off,
    Amount(MicroUsd),
}

impl Limit {
    fn amount(self) -> Option<MicroUsd> {
        match self {
            Self::Amount(amount) => Some(amount),
            Self::Unset | Self::Off => None,
        }
    }
}

/// The user's limits, read anew for every request.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Limits {
    /// Above this, a burst stops and the user is asked.
    pub burst_ask: Limit,
    /// Above this, nothing is sent until the limit is raised or the day ends.
    pub daily_stop: Limit,
}

impl Limits {
    pub(crate) fn unset(&self) -> bool {
        [self.burst_ask, self.daily_stop].contains(&Limit::Unset)
    }

    /// Whether an amount has to be known.
    pub(crate) fn any(&self) -> bool {
        self.burst_ask.amount().is_some() || self.daily_stop.amount().is_some()
    }
}

/// Why the user is asked.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AskReason {
    /// This request could pass the limit.
    Limit,
    /// The last reply cost more than the most it was expected to, so the
    /// expectation for this one cannot be relied on.
    Overrun,
    /// Something in this burst had no price, so what was spent is not known.
    Unpriced,
}

/// A request that waits for the user to say yes. Cannot be copied, so that one
/// question has one answer.
#[derive(Debug, PartialEq, Eq)]
pub struct Ask {
    pub reason: AskReason,
    /// The most this request can cost. Show this one.
    pub reserve: MicroUsd,
    /// Spent in this burst so far.
    pub spent: MicroUsd,
    pub limit: MicroUsd,
}

impl Ask {
    /// The user said yes.
    pub fn approve(self) -> Approval {
        Approval(self.reserve)
    }
}

/// The user's yes to one request, up to the amount they were shown. Good for
/// one request: passing it on uses it up.
#[derive(Debug)]
pub struct Approval(MicroUsd);

/// What was spent on something, such as a burst or a day, and what may still be
/// spent by requests under way. Copies share the same numbers.
#[derive(Debug, Clone, Default)]
pub struct Ledger(Arc<Mutex<Amounts>>);

#[derive(Debug, Default)]
struct Amounts {
    spent: MicroUsd,
    reserved: MicroUsd,
    overrun: bool,
    unpriced: bool,
}

impl Amounts {
    fn with(&self, reserve: MicroUsd) -> MicroUsd {
        self.spent.plus(self.reserved).plus(reserve)
    }
}

impl Ledger {
    /// Starts with what was spent before, for example earlier today. Make a new
    /// one for a new day: requests under way stay in the ledger they began in.
    pub fn new(spent: MicroUsd) -> Self {
        Self(Arc::new(Mutex::new(Amounts {
            spent,
            ..Amounts::default()
        })))
    }

    pub fn spent(&self) -> MicroUsd {
        self.lock().spent
    }

    /// Held for requests under way.
    pub fn reserved(&self) -> MicroUsd {
        self.lock().reserved
    }

    fn lock(&self) -> MutexGuard<'_, Amounts> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

/// Why nothing was set aside.
#[derive(Debug, PartialEq, Eq)]
pub(crate) enum Over {
    Day { spent: MicroUsd, limit: MicroUsd },
    Burst(Ask),
}

/// An amount set aside for one request.
///
/// Dropped without [`settle`](Self::settle) it counts as spent if the request
/// was sent, because then nobody knows what became of it.
#[derive(Debug)]
pub(crate) struct Reservation {
    /// None when the model has no price.
    amount: Option<MicroUsd>,
    ledgers: Vec<Ledger>,
    open: bool,
    sent: bool,
}

impl Reservation {
    /// Checks both limits and sets the amount aside in both ledgers, or in
    /// neither. `amount` is None when the model has no price, which the caller
    /// has made sure is allowed.
    pub(crate) fn make(
        limits: &Limits,
        day: &Ledger,
        burst: Option<&Ledger>,
        amount: Option<MicroUsd>,
        approval: Option<Approval>,
    ) -> Result<Self, Over> {
        let reserve = amount.unwrap_or_default();
        // Both stay locked until the amount is in, so that two requests cannot
        // both take the last of a limit. Always in this order.
        let mut today = day.lock();
        if let Some(limit) = limits.daily_stop.amount()
            && today.with(reserve) > limit
        {
            return Err(Over::Day {
                spent: today.spent.plus(today.reserved),
                limit,
            });
        }
        if let Some(burst) = burst {
            let mut amounts = burst.lock();
            if let Some(limit) = limits.burst_ask.amount() {
                let reason = if amounts.overrun {
                    Some(AskReason::Overrun)
                } else if amounts.unpriced {
                    Some(AskReason::Unpriced)
                } else {
                    (amounts.with(reserve) > limit).then_some(AskReason::Limit)
                };
                if let Some(reason) = reason {
                    if approval.is_none_or(|Approval(amount)| reserve > amount) {
                        return Err(Over::Burst(Ask {
                            reason,
                            reserve,
                            spent: amounts.spent.plus(amounts.reserved),
                            limit,
                        }));
                    }
                    // Asked and answered.
                    amounts.overrun = false;
                }
            }
            amounts.reserved = amounts.reserved.plus(reserve);
        }
        today.reserved = today.reserved.plus(reserve);
        drop(today);
        Ok(Self {
            amount,
            ledgers: std::iter::once(day).chain(burst).cloned().collect(),
            open: true,
            sent: false,
        })
    }

    /// From now on it can cost something.
    pub(crate) fn sent(&mut self) {
        self.sent = true;
    }

    pub(crate) fn amount(&self) -> Option<MicroUsd> {
        self.amount
    }

    /// Replaces the amount with the real cost. None when that is not known,
    /// which happens only to a model without a price.
    pub(crate) fn settle(mut self, cost: Option<MicroUsd>) {
        self.close(cost);
    }

    fn close(&mut self, cost: Option<MicroUsd>) {
        if !std::mem::take(&mut self.open) {
            return;
        }
        let reserve = self.amount.unwrap_or_default();
        for ledger in &self.ledgers {
            let mut amounts = ledger.lock();
            amounts.reserved = amounts.reserved.minus(reserve);
            match cost {
                Some(cost) => {
                    amounts.spent = amounts.spent.plus(cost);
                    amounts.overrun |= cost > reserve;
                }
                None => amounts.unpriced = true,
            }
        }
    }
}

impl Drop for Reservation {
    fn drop(&mut self) {
        let cost = if self.sent {
            self.amount
        } else {
            Some(MicroUsd::ZERO)
        };
        self.close(cost);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn amount(micro: u64) -> MicroUsd {
        MicroUsd::new(micro)
    }

    fn limits(burst: Limit, day: Limit) -> Limits {
        Limits {
            burst_ask: burst,
            daily_stop: day,
        }
    }

    #[test]
    fn the_last_of_a_limit_goes_to_one_request() {
        let day = Ledger::new(amount(90));
        let limits = limits(Limit::Off, Limit::Amount(amount(100)));
        let taken: Vec<_> = std::thread::scope(|scope| {
            let threads: Vec<_> = (0..8)
                .map(|_| {
                    scope.spawn(|| {
                        let burst = Ledger::default();
                        Reservation::make(&limits, &day, Some(&burst), Some(amount(10)), None)
                    })
                })
                .collect();
            threads
                .into_iter()
                .map(|thread| thread.join().expect("no panic"))
                .collect()
        });
        assert_eq!(taken.iter().filter(|taken| taken.is_ok()).count(), 1);
        assert_eq!(day.reserved(), amount(10));
    }

    #[test]
    fn a_dropped_reservation_counts_as_spent_once_sent() {
        let (day, burst) = (Ledger::default(), Ledger::default());
        let off = limits(Limit::Off, Limit::Off);
        let make = || {
            Reservation::make(&off, &day, Some(&burst), Some(amount(7)), None).expect("no limit")
        };
        let unsent = make();
        assert_eq!((day.spent(), day.reserved()), (MicroUsd::ZERO, amount(7)));
        drop(unsent);
        assert_eq!(
            (day.spent(), day.reserved()),
            (MicroUsd::ZERO, MicroUsd::ZERO)
        );
        let mut sent = make();
        sent.sent();
        drop(sent);
        assert_eq!((day.spent(), day.reserved()), (amount(7), MicroUsd::ZERO));
        assert_eq!(
            (burst.spent(), burst.reserved()),
            (amount(7), MicroUsd::ZERO)
        );
        make().settle(Some(amount(2)));
        assert_eq!((day.spent(), day.reserved()), (amount(9), MicroUsd::ZERO));
    }

    #[test]
    fn a_refused_request_sets_nothing_aside() {
        let (day, burst) = (Ledger::default(), Ledger::default());
        let tight = limits(Limit::Amount(amount(5)), Limit::Amount(amount(50)));
        for reserve in [10, 60] {
            Reservation::make(&tight, &day, Some(&burst), Some(amount(reserve)), None)
                .expect_err("over a limit");
            assert_eq!(day.reserved(), MicroUsd::ZERO);
            assert_eq!(burst.reserved(), MicroUsd::ZERO);
        }
    }

    #[test]
    fn a_yes_is_for_the_amount_that_was_shown() {
        let (day, burst) = (Ledger::default(), Ledger::default());
        let ask_always = limits(Limit::Amount(MicroUsd::ZERO), Limit::Amount(amount(15)));
        let make = |reserve, approval| {
            Reservation::make(
                &ask_always,
                &day,
                Some(&burst),
                Some(amount(reserve)),
                approval,
            )
        };
        let yes = || match make(10, None) {
            Err(Over::Burst(ask)) => {
                assert_eq!(ask.reserve, amount(10));
                Some(ask.approve())
            }
            other => panic!("asks: {other:?}"),
        };
        // The request grew after the user saw the amount.
        assert!(matches!(make(11, yes()), Err(Over::Burst(_))));
        // A yes to the burst does not lift the limit of the day.
        let approval = yes();
        let _held = make(10, yes()).expect("approved");
        assert!(matches!(make(10, approval), Err(Over::Day { .. })));
    }
}
