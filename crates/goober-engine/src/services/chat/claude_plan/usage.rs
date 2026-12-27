//! What the replies have said about how much is left of the plan. In memory only.
//!
//! A plan that is used up can go on with usage credits, which the user pays for, if
//! they have turned those on in their account. The program says so once it has
//! begun to use them, and not before. From then on no other reply starts, until the
//! user has said yes. That holds for this one time that the plan is used up.
//!
//! Two replies can be written at once, and one that began earlier can end later. So
//! only a reply that began after the last change can say that all is well again.

use goober_protocol::claude_plan::{PlanUsedUp, UsageCredits};

/// Stands for one time that the plan is used up.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) struct Time(u64);

/// When a reply began, compared with the changes here.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) struct Began(u64);

#[derive(Debug, Default)]
pub(super) struct Usage {
    used_up: Option<UsedUp>,
    changes: u64,
}

#[derive(Debug, Clone, Copy)]
struct UsedUp {
    /// Milliseconds since 1970.
    resets_at: Option<i64>,
    credits: UsageCredits,
    since: u64,
}

impl Usage {
    /// None as long as nothing says that it is used up.
    pub(super) fn used_up(&mut self, now: i64) -> Option<PlanUsedUp> {
        self.look(now).map(|it| PlanUsedUp {
            resets_at: it.resets_at,
            credits: it.credits,
        })
    }

    /// What the user has to be asked before anything else is sent.
    pub(super) fn asks(&mut self, now: i64) -> Option<(Time, Option<i64>)> {
        let it = self.look(now)?;
        (it.credits == UsageCredits::Asks).then_some((Time(it.since), it.resets_at))
    }

    /// The user has said yes. It changes nothing when they were asked about an
    /// earlier time.
    pub(super) fn allow(&mut self, time: Time) {
        if let Some(it) = &mut self.used_up
            && Time(it.since) == time
            && it.credits == UsageCredits::Asks
        {
            it.credits = UsageCredits::Allowed;
        }
    }

    pub(super) fn began(&self) -> Began {
        Began(self.changes)
    }

    /// There is something left, says a reply that began then.
    pub(super) fn is_fine(&mut self, began: Began) {
        if self.used_up.is_some_and(|it| began.0 >= it.since) {
            self.used_up = None;
        }
    }

    /// There is nothing left. With `credits` the user pays for this reply.
    pub(super) fn is_used_up(&mut self, now: i64, resets_at: Option<i64>, credits: bool) {
        if self.look(now).is_none() {
            self.changes += 1;
        }
        let since = self.changes;
        let it = self.used_up.get_or_insert(UsedUp {
            resets_at,
            credits: UsageCredits::No,
            since,
        });
        it.resets_at = resets_at.or(it.resets_at);
        if credits && it.credits == UsageCredits::No {
            it.credits = UsageCredits::Asks;
            // Those that began before this do not know about it.
            self.changes += 1;
            it.since = self.changes;
        }
    }

    /// It is over when the plan has usage again.
    fn look(&mut self, now: i64) -> Option<UsedUp> {
        self.used_up = self
            .used_up
            .filter(|it| it.resets_at.is_none_or(|at| at > now));
        self.used_up
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const NOW: i64 = 1_000;

    fn credits(usage: &mut Usage, now: i64) -> Option<UsageCredits> {
        usage.used_up(now).map(|it| it.credits)
    }

    #[test]
    fn a_yes_is_for_one_time() {
        let mut usage = Usage::default();
        assert_eq!(usage.used_up(NOW), None);
        assert_eq!(usage.asks(NOW), None);

        usage.is_used_up(NOW, Some(5_000), true);
        let (time, resets_at) = usage.asks(NOW).expect("asks");
        assert_eq!(resets_at, Some(5_000));
        usage.allow(time);
        assert_eq!(usage.asks(NOW), None);
        // The next reply says the same, and nobody is asked again.
        usage.is_used_up(NOW, Some(5_000), true);
        assert_eq!(credits(&mut usage, NOW), Some(UsageCredits::Allowed));
        assert_eq!(usage.asks(NOW), None);

        // It is used up again after there was more.
        assert_eq!(usage.used_up(5_000), None);
        usage.is_used_up(5_000, None, true);
        let (again, _) = usage.asks(5_000).expect("asks");
        assert_ne!(time, again);
        // A yes to the old question comes too late.
        usage.allow(time);
        assert_eq!(credits(&mut usage, 5_000), Some(UsageCredits::Asks));
    }

    /// Two replies at once: the first says that credits are used, and the second,
    /// which began before that, says that all is well.
    #[test]
    fn a_reply_that_began_earlier_knows_less() {
        let mut usage = Usage::default();
        let began = usage.began();
        usage.is_used_up(NOW, None, true);
        usage.is_fine(began);
        let (time, _) = usage.asks(NOW).expect("still asks");
        usage.allow(time);
        usage.is_fine(began);
        assert_eq!(credits(&mut usage, NOW), Some(UsageCredits::Allowed));
        usage.is_fine(usage.began());
        assert_eq!(usage.used_up(NOW), None);
    }

    #[test]
    fn credits_can_begin_later() {
        let mut usage = Usage::default();
        usage.is_used_up(NOW, Some(9_000), false);
        assert_eq!(credits(&mut usage, NOW), Some(UsageCredits::No));
        assert_eq!(usage.asks(NOW), None);
        let began = usage.began();
        usage.is_used_up(NOW, None, true);
        assert_eq!(usage.asks(NOW).expect("asks").1, Some(9_000));
        usage.is_fine(began);
        assert!(usage.asks(NOW).is_some());

        let mut usage = Usage::default();
        usage.is_used_up(NOW, None, false);
        usage.is_fine(usage.began());
        assert_eq!(usage.used_up(NOW), None);
    }
}
