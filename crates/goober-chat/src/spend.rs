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
    burst: Ledger,
}

impl Ask {
    /// The user said yes to this request.
    pub fn approve(self) -> Approval {
        Approval {
            left: self.reserve,
            rest_in: None,
        }
    }

    /// What to show for the rest of a reply that takes several requests, when it
    /// can cost at most `rest`.
    ///
    /// This is a promise: nothing goes past it. So it has room for the user's
    /// limit once more, and on top of that for what the next request has to set
    /// aside and mostly gives back. Without that part a long conversation would
    /// be asked about again after each request, although hardly anything was
    /// spent.
    pub fn up_to(&self, rest: MicroUsd) -> MicroUsd {
        rest.min(self.limit.plus(self.reserve)).max(self.reserve)
    }

    /// The user said yes to the rest of the reply, up to the amount that they
    /// were shown. See [`up_to`](Self::up_to).
    pub fn approve_rest(self, shown: MicroUsd) -> Approval {
        Approval {
            left: shown,
            rest_in: Some(self.burst),
        }
    }
}

/// The user's yes, up to the amount they were shown. Good for one request:
/// passing it on uses it up.
///
/// One for the rest of a reply comes back with the settlement of the request,
/// less what that has cost. There is only ever one of it, so it stays with the
/// reply that the user was asked about:
///
/// ```compile_fail,E0382
/// # use goober_chat::spend::Approval;
/// # fn send(approval: Approval) {}
/// fn twice(approval: Approval) {
///     send(approval);
///     send(approval);
/// }
/// ```
#[derive(Debug, PartialEq, Eq)]
pub struct Approval {
    left: MicroUsd,
    /// The burst that it is for, when it is for more than one request.
    rest_in: Option<Ledger>,
}

impl Approval {
    fn covers(&self, reserve: MicroUsd, burst: &Ledger) -> bool {
        reserve <= self.left && self.rest_in.as_ref().is_none_or(|it| it == burst)
    }

    /// What is left of it after a request. Nothing after one that cost more than
    /// it was expected to, because then the user has to know.
    fn after(self, reserve: MicroUsd, cost: MicroUsd) -> Option<Self> {
        self.rest_in.as_ref()?;
        (cost <= reserve).then_some(Self {
            left: self.left.minus(cost),
            ..self
        })
    }

    /// How much of it there still is.
    pub fn left(&self) -> MicroUsd {
        self.left
    }
}

/// What was spent on something, such as a burst or a day, and what may still be
/// spent by requests under way. Copies share the same numbers.
#[derive(Debug, Clone, Default)]
pub struct Ledger(Arc<Mutex<Amounts>>);

/// Whether they share their numbers, and not whether those are the same.
impl PartialEq for Ledger {
    fn eq(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.0, &other.0)
    }
}

impl Eq for Ledger {}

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
    approval: Option<Approval>,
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
        if let Some(ledger) = burst {
            let mut amounts = ledger.lock();
            if let Some(limit) = limits.burst_ask.amount() {
                let reason = if amounts.overrun {
                    Some(AskReason::Overrun)
                } else if amounts.unpriced {
                    Some(AskReason::Unpriced)
                } else {
                    (amounts.with(reserve) > limit).then_some(AskReason::Limit)
                };
                if let Some(reason) = reason {
                    let said_yes = approval.as_ref();
                    if !said_yes.is_some_and(|it| it.covers(reserve, ledger)) {
                        return Err(Over::Burst(Ask {
                            reason,
                            reserve,
                            spent: amounts.spent.plus(amounts.reserved),
                            limit,
                            burst: ledger.clone(),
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
            approval,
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
    /// which happens only to a model without a price. Gives back what is left of
    /// a yes that is good for more than this request.
    pub(crate) fn settle(mut self, cost: Option<MicroUsd>) -> Option<Approval> {
        self.close(cost);
        let reserve = self.amount.unwrap_or_default();
        self.approval.take()?.after(reserve, cost?)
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
        assert_eq!(make().settle(Some(amount(2))), None);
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
        // It was for one request, also if that one was cheaper.
        let once = make(10, yes()).expect("approved");
        assert_eq!(once.settle(Some(MicroUsd::ZERO)), None);
        // A yes to the burst does not lift the limit of the day.
        let approval = yes();
        let _held = make(10, yes()).expect("approved");
        assert!(matches!(make(10, approval), Err(Over::Day { .. })));
    }

    /// It gets smaller by what is really spent, it is worth nothing elsewhere,
    /// and it never goes past what was shown.
    #[test]
    fn a_yes_for_the_rest_is_used_up_by_what_is_spent() {
        let day = Ledger::default();
        let (burst, other) = (Ledger::default(), Ledger::default());
        let tight = limits(Limit::Amount(amount(20)), Limit::Amount(amount(1_000)));
        let make = |burst, reserve, approval| {
            Reservation::make(&tight, &day, Some(burst), Some(amount(reserve)), approval)
        };
        let asked = |result| match result {
            Err(Over::Burst(ask)) => ask,
            other => panic!("asks: {other:?}"),
        };
        let ask = asked(make(&burst, 30, None));
        // The limit again and what this one sets aside, or less if less is
        // possible, and never too little for this one.
        assert_eq!(ask.up_to(amount(1_000)), amount(50));
        assert_eq!(ask.up_to(amount(41)), amount(41));
        assert_eq!(ask.up_to(amount(1)), amount(30));

        let shown = ask.up_to(amount(1_000));
        let elsewhere = asked(make(&burst, 30, None)).approve_rest(shown);
        assert!(make(&other, 30, Some(elsewhere)).is_err(), "another burst");

        let yes = ask.approve_rest(shown);
        let rest = make(&burst, 30, Some(yes)).expect("covered");
        let yes = rest.settle(Some(amount(4))).expect("some is left");
        assert_eq!(yes.left(), amount(46));
        // One that cost nothing takes nothing.
        let free = make(&burst, 46, Some(yes)).expect("covered");
        let yes = free.settle(Some(MicroUsd::ZERO)).expect("all is left");
        let rest = make(&burst, 46, Some(yes)).expect("to the last of it");
        let yes = rest.settle(Some(amount(40))).expect("some is left");
        assert_eq!(burst.spent(), amount(44), "never more than was shown");
        let ask = asked(make(&burst, 7, Some(yes)));
        assert_eq!(ask.spent, amount(44));

        // More than the most it could be: the next one is asked about.
        let yes = ask.approve_rest(amount(60));
        let surprise = make(&burst, 7, Some(yes)).expect("covered");
        assert_eq!(surprise.settle(Some(amount(8))), None);
        assert_eq!(asked(make(&burst, 1, None)).reason, AskReason::Overrun);
    }

    /// The limit of the day is not the user's to pass with one word.
    #[test]
    fn a_yes_for_the_rest_does_not_lift_the_limit_of_the_day() {
        let (day, burst) = (Ledger::new(amount(90)), Ledger::default());
        let tight = limits(Limit::Amount(MicroUsd::ZERO), Limit::Amount(amount(100)));
        let make =
            |approval| Reservation::make(&tight, &day, Some(&burst), Some(amount(6)), approval);
        let Err(Over::Burst(ask)) = make(None) else {
            panic!("asks")
        };
        let yes = ask.approve_rest(amount(1_000));
        let first = make(Some(yes)).expect("fits");
        let yes = first.settle(Some(amount(6)));
        assert!(yes.is_some());
        assert!(matches!(make(yes), Err(Over::Day { .. })));
    }
}
