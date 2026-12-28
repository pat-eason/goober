//! Keeping to the spending limits.
//!
//! Before a request is sent, the most it can cost is set aside in a [`Ledger`].
//! If that does not fit under a limit, nothing is sent. Afterwards the amount
//! set aside is replaced by the real cost.
//!
//! What a request to a monthly plan costs nobody can say. So those are counted:
//! each takes one from its limits before it is sent.

use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use crate::money::MicroUsd;

/// How a request is paid for. It decides what is counted and which limits hold.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Pays {
    /// By the token, in dollars.
    Money,
    /// By a monthly plan that the user has with the company.
    Plan,
}

/// One limit, in dollars or in requests. There is no amount in this crate: the
/// user picks each.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Limit<T = MicroUsd> {
    /// The user has not decided. Nothing is sent until they do.
    Unset,
    /// The user wants no limit.
    Off,
    Amount(T),
}

impl<T: Copy> Limit<T> {
    /// None when there is none, whether the user has said so or not.
    pub fn amount(self) -> Option<T> {
        match self {
            Self::Amount(amount) => Some(amount),
            Self::Unset | Self::Off => None,
        }
    }

    fn is_unset(self) -> bool {
        matches!(self, Self::Unset)
    }

    /// The same limit with its amount as something else.
    pub fn map<U>(self, change: impl FnOnce(T) -> U) -> Limit<U> {
        match self {
            Self::Unset => Limit::Unset,
            Self::Off => Limit::Off,
            Self::Amount(amount) => Limit::Amount(change(amount)),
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
    pub plan: PlanLimits,
}

/// The same two for what a plan pays for, in requests.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PlanLimits {
    pub burst_ask: Limit<u64>,
    pub daily_stop: Limit<u64>,
}

impl PlanLimits {
    pub const UNSET: Self = Self {
        burst_ask: Limit::Unset,
        daily_stop: Limit::Unset,
    };

    /// Whether one more request could be sent now. Counts nothing, so another one
    /// can still take the last of them.
    pub(crate) fn check(&self, day: &Ledger, burst: Option<&Ledger>) -> Result<(), OverPlan> {
        let today = day.lock();
        let amounts = burst.map(|ledger| (ledger, ledger.lock()));
        self.room(
            &today,
            amounts.as_ref().map(|(ledger, it)| (*ledger, &**it)),
        )
    }

    fn room(&self, today: &Amounts, burst: Option<(&Ledger, &Amounts)>) -> Result<(), OverPlan> {
        if let Some(limit) = self.daily_stop.amount()
            && today.requests >= limit
        {
            return Err(OverPlan::Day {
                used: today.requests,
                limit,
            });
        }
        if let Some((ledger, amounts)) = burst
            && let Some(limit) = self.burst_ask.amount()
            && amounts.requests >= limit.max(amounts.allowed)
        {
            let day = self.daily_stop.amount();
            let left = day.map_or(u64::MAX, |day| day - today.requests);
            return Err(OverPlan::Burst(PlanAsk {
                used: amounts.requests,
                limit,
                // Not more than there are today, and not none: that would be asked
                // for forever.
                more: limit.max(1).min(left),
                burst: ledger.clone(),
            }));
        }
        Ok(())
    }
}

impl Limits {
    /// Whether the user has still to decide on one of the two that hold for a
    /// request that is paid like this. The others don't matter to it.
    pub fn unset(&self, pays: Pays) -> bool {
        match pays {
            Pays::Money => self.burst_ask.is_unset() || self.daily_stop.is_unset(),
            Pays::Plan => self.plan.burst_ask.is_unset() || self.plan.daily_stop.is_unset(),
        }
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

/// A request to a plan that waits for the user to say yes. Cannot be copied, so
/// that one question has one answer.
#[derive(Debug, PartialEq, Eq)]
pub struct PlanAsk {
    /// Requests of this burst so far.
    pub used: u64,
    pub limit: u64,
    /// How many more a yes allows. Show this one.
    pub more: u64,
    burst: Ledger,
}

impl PlanAsk {
    /// The user said yes to that many more, whoever in the burst sends them.
    ///
    /// The burst keeps it, and not the reply: there each reply of an agent is a
    /// few requests, and a limit that is reached would ask before every one.
    pub fn approve(self) {
        let mut amounts = self.burst.lock();
        amounts.allowed = amounts.allowed.max(self.used.saturating_add(self.more));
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
    /// Requests to a plan, those under way included.
    requests: u64,
    /// Up to how many of them the user has said yes to, for a burst.
    allowed: u64,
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

    /// And with the requests to a plan from before.
    #[must_use]
    pub fn with_requests(self, requests: u64) -> Self {
        self.lock().requests = requests;
        self
    }

    /// Requests to a plan, those under way included.
    pub fn requests(&self) -> u64 {
        self.lock().requests
    }

    /// So many more can have gone to a plan, and nobody was asked. They count even when
    /// that is more than a limit allows.
    pub fn count_further(&self, requests: u64) {
        let mut amounts = self.lock();
        amounts.requests = amounts.requests.saturating_add(requests);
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

/// Why a request to a plan was not counted, and so cannot be sent.
#[derive(Debug, PartialEq, Eq)]
pub(crate) enum OverPlan {
    Day { used: u64, limit: u64 },
    Burst(PlanAsk),
}

#[derive(Debug, Clone, Copy)]
enum Held {
    /// The most it can cost. None when the model has no price.
    Money(Option<MicroUsd>),
    /// One request to a plan.
    Request,
}

/// What became of a request.
enum End {
    /// It was never sent, or clearly refused.
    Free,
    /// What it cost. None when that is not known.
    Cost(Option<MicroUsd>),
}

/// An amount set aside for one request, or the request itself if a plan pays.
///
/// Dropped without [`settle`](Self::settle) it counts as spent if the request
/// was sent, because then nobody knows what became of it.
#[derive(Debug)]
pub(crate) struct Reservation {
    held: Held,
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
        Ok(Self::of(Held::Money(amount), day, burst, approval))
    }

    /// The same for a request that a plan pays for: it takes one from both
    /// limits, or none from either. That it is counted before it is sent makes
    /// sure that several at once cannot share the last one.
    pub(crate) fn on_a_plan(
        limits: &PlanLimits,
        day: &Ledger,
        burst: Option<&Ledger>,
    ) -> Result<Self, OverPlan> {
        // Locked in the same order as above.
        let mut today = day.lock();
        let mut amounts = burst.map(|ledger| (ledger, ledger.lock()));
        limits.room(
            &today,
            amounts.as_ref().map(|(ledger, it)| (*ledger, &**it)),
        )?;
        if let Some((_, amounts)) = &mut amounts {
            amounts.requests = amounts.requests.saturating_add(1);
        }
        today.requests = today.requests.saturating_add(1);
        drop(amounts);
        drop(today);
        Ok(Self::of(Held::Request, day, burst, None))
    }

    fn of(held: Held, day: &Ledger, burst: Option<&Ledger>, approval: Option<Approval>) -> Self {
        Self {
            held,
            ledgers: std::iter::once(day).chain(burst).cloned().collect(),
            approval,
            open: true,
            sent: false,
        }
    }

    /// From now on it can cost something.
    pub(crate) fn sent(&mut self) {
        self.sent = true;
    }

    /// So many more requests can have been made for this one. See
    /// [`Ledger::count_further`].
    pub(crate) fn with_further(&mut self, requests: u64) {
        if let Held::Request = self.held {
            for ledger in &self.ledgers {
                ledger.count_further(requests);
            }
        }
    }

    /// The most it can cost. None when nobody knows, or a plan pays.
    pub(crate) fn amount(&self) -> Option<MicroUsd> {
        match self.held {
            Held::Money(amount) => amount,
            Held::Request => None,
        }
    }

    /// Replaces the amount with the real cost. None when that is not known,
    /// which happens only to a model without a price and to a plan. Gives back
    /// what is left of a yes that is good for more than this request.
    pub(crate) fn settle(mut self, cost: Option<MicroUsd>) -> Option<Approval> {
        self.close(End::Cost(cost));
        let reserve = self.amount().unwrap_or_default();
        self.approval.take()?.after(reserve, cost?)
    }

    /// The request was clearly refused, so it counts for nothing.
    pub(crate) fn give_back(mut self) -> Option<Approval> {
        self.close(End::Free);
        let reserve = self.amount().unwrap_or_default();
        self.approval.take()?.after(reserve, MicroUsd::ZERO)
    }

    fn close(&mut self, end: End) {
        if !std::mem::take(&mut self.open) {
            return;
        }
        for ledger in &self.ledgers {
            let mut amounts = ledger.lock();
            let reserve = match (self.held, &end) {
                (Held::Money(reserve), _) => reserve.unwrap_or_default(),
                (Held::Request, End::Free) => {
                    amounts.requests = amounts.requests.saturating_sub(1);
                    continue;
                }
                // It was counted when it was let through.
                (Held::Request, End::Cost(_)) => continue,
            };
            amounts.reserved = amounts.reserved.minus(reserve);
            match end {
                End::Free => {}
                End::Cost(Some(cost)) => {
                    amounts.spent = amounts.spent.plus(cost);
                    amounts.overrun |= cost > reserve;
                }
                End::Cost(None) => amounts.unpriced = true,
            }
        }
    }
}

impl Drop for Reservation {
    fn drop(&mut self) {
        let end = if self.sent {
            End::Cost(self.amount())
        } else {
            End::Free
        };
        self.close(end);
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
            plan: PlanLimits::UNSET,
        }
    }

    fn plan_limits(burst: Limit<u64>, day: Limit<u64>) -> PlanLimits {
        PlanLimits {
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

    /// Whoever comes first has the last of them. What is held for one that was
    /// not sent goes to the next.
    #[test]
    fn requests_to_a_plan_are_counted_before_they_are_sent() {
        let day = Ledger::default().with_requests(7);
        let limits = plan_limits(Limit::Off, Limit::Amount(10));
        let make = || Reservation::on_a_plan(&limits, &day, Some(&Ledger::default()));
        let taken: Vec<_> = std::thread::scope(|scope| {
            let threads: Vec<_> = (0..10).map(|_| scope.spawn(make)).collect();
            threads
                .into_iter()
                .filter_map(|thread| thread.join().expect("no panic").ok())
                .collect()
        });
        assert_eq!(taken.len(), 3);
        assert_eq!(day.requests(), 10);
        let full = OverPlan::Day {
            used: 10,
            limit: 10,
        };
        assert_eq!(make().expect_err("the day is full"), full);

        // One is sent and lost, one is never sent, one is refused.
        let mut taken = taken.into_iter();
        let mut next = || taken.next().expect("three");
        let mut lost = next();
        lost.sent();
        drop(lost);
        assert_eq!(day.requests(), 10);
        drop(next());
        assert_eq!(day.requests(), 9);
        let mut refused = next();
        refused.sent();
        assert_eq!(refused.give_back(), None);
        assert_eq!(day.requests(), 8);
        // No money is in it anywhere.
        let mut answered = make().expect("there is room");
        answered.sent();
        assert_eq!(answered.settle(None), None);
        assert_eq!(day.requests(), 9);
        assert_eq!(
            (day.spent(), day.reserved()),
            (MicroUsd::ZERO, MicroUsd::ZERO)
        );
    }

    /// A yes is for as many more as the question said, whoever sends them, and
    /// it says nothing about the day.
    #[test]
    fn a_yes_to_a_plan_is_for_the_rest_of_the_burst() {
        let (day, burst) = (Ledger::default(), Ledger::default());
        let make = |burst_ask, daily_stop| {
            let limits = plan_limits(burst_ask, daily_stop);
            Reservation::on_a_plan(&limits, &day, Some(&burst)).map(|mut it| {
                it.sent();
                drop(it);
            })
        };
        let two = Limit::Amount(2);
        let asked = |result| match result {
            Err(OverPlan::Burst(ask)) => ask,
            other => panic!("asks: {other:?}"),
        };
        make(two, Limit::Off).expect("the first");
        make(two, Limit::Off).expect("the second");
        // Asked twice is not said yes twice.
        let again = asked(make(two, Limit::Off));
        let ask = asked(make(two, Limit::Off));
        assert_eq!((ask.used, ask.limit, ask.more), (2, 2, 2));
        assert_eq!((day.requests(), burst.requests()), (2, 2));
        ask.approve();
        again.approve();
        make(two, Limit::Amount(4)).expect("the third");
        make(two, Limit::Amount(4)).expect("the fourth");
        assert_eq!(
            make(two, Limit::Amount(4)),
            Err(OverPlan::Day { used: 4, limit: 4 })
        );
        assert_eq!(asked(make(two, Limit::Off)).used, 4);

        // Nobody is told of more than there still are today.
        assert_eq!(asked(make(two, Limit::Amount(5))).more, 1);

        // Less than what was sent already: a yes is good for one more all the
        // same.
        let ask = asked(make(Limit::Amount(0), Limit::Off));
        assert_eq!((ask.used, ask.limit, ask.more), (4, 0, 1));
        ask.approve();
        make(Limit::Amount(0), Limit::Off).expect("the fifth");
        assert_eq!(asked(make(Limit::Amount(0), Limit::Off)).used, 5);
        // Another burst begins at nothing.
        let limits = plan_limits(two, Limit::Off);
        assert!(Reservation::on_a_plan(&limits, &day, Some(&Ledger::default())).is_ok());
    }

    /// Which limits hold depends on who pays.
    #[test]
    fn money_and_plans_have_limits_of_their_own() {
        let mut both = limits(Limit::Off, Limit::Amount(amount(1)));
        assert!(!both.unset(Pays::Money));
        assert!(both.unset(Pays::Plan));
        both.plan = plan_limits(Limit::Amount(3), Limit::Unset);
        assert!(both.unset(Pays::Plan));
        both.plan = plan_limits(Limit::Unset, Limit::Off);
        assert!(both.unset(Pays::Plan));
        both.plan = plan_limits(Limit::Amount(3), Limit::Off);
        assert!(!both.unset(Pays::Plan));
        both.burst_ask = Limit::Unset;
        assert!(both.unset(Pays::Money));
        assert!(!both.unset(Pays::Plan));

        // Requests to a plan use up no money, and the other way round.
        let (day, burst) = (Ledger::default(), Ledger::default());
        let tight = limits(Limit::Amount(amount(5)), Limit::Amount(amount(5)));
        let request = Reservation::on_a_plan(&both.plan, &day, Some(&burst));
        let money = Reservation::make(&tight, &day, Some(&burst), Some(amount(5)), None);
        assert_eq!((day.requests(), day.reserved()), (1, amount(5)));
        money.expect("fits").settle(Some(amount(5)));
        drop(request);
        assert_eq!((burst.requests(), burst.spent()), (0, amount(5)));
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
