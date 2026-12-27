//! What the replies have said about how much is left of the plan. In memory only.
//!
//! A plan that is used up can go on with usage credits, which the user pays for, if
//! they have turned those on in their account. The program says so once it has
//! begun to use them, and not before. From then on no other reply starts, until the
//! user has said yes.
//!
//! A yes is for one session with its threads, because that is where the user was
//! asked. It is good for this one time that the plan is used up, and never for
//! longer than the question said.
//!
//! Two replies can be written at once, and one that began earlier can end later. So
//! only a reply that began after the last change can say that all is well again. And
//! once credits were used, a reply that says nothing about them says nothing: it can
//! have been paid with them.

use std::collections::HashMap;

use goober_protocol::claude_plan::{PlanUsedUp, UsageCredits};
use goober_store::Id;

/// What the user has to be asked: whether credits may pay, for one time that the
/// plan is used up.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) struct Ask {
    /// Tells it from every other time.
    since: u64,
    /// Until when, as the user is told. Milliseconds since 1970.
    pub(super) resets_at: Option<i64>,
}

/// When a reply began, compared with the changes here.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) struct Began(u64);

#[derive(Debug, Default)]
pub(super) struct Usage {
    used_up: Option<UsedUp>,
    changes: u64,
}

#[derive(Debug)]
struct UsedUp {
    /// Milliseconds since 1970.
    resets_at: Option<i64>,
    /// A reply has said that credits pay.
    credits: bool,
    /// The sessions in which the user has said yes, and until when that is good. None
    /// for as long as this lasts.
    yes: HashMap<Id, Option<i64>>,
    since: u64,
}

/// A moment that has not come yet, or that nobody knows.
fn is_ahead(moment: Option<i64>, now: i64) -> bool {
    moment.is_none_or(|at| at > now)
}

impl Usage {
    /// None as long as nothing says that it is used up.
    pub(super) fn used_up(&mut self, now: i64) -> Option<PlanUsedUp> {
        self.look(now).map(|it| PlanUsedUp {
            resets_at: it.resets_at,
            credits: match it.credits {
                false => UsageCredits::No,
                true if it.yes.values().any(|until| is_ahead(*until, now)) => UsageCredits::Allowed,
                true => UsageCredits::Asks,
            },
        })
    }

    /// What the user has to be asked before anything is sent for this session. What
    /// is in none is always held back: there is no place where they could say yes.
    pub(super) fn asks(&mut self, now: i64, session: Option<&Id>) -> Option<Ask> {
        let it = self.look(now)?;
        let yes = session.and_then(|session| it.yes.get(session));
        let is_allowed = yes.is_some_and(|until| is_ahead(*until, now));
        (it.credits && !is_allowed).then_some(Ask {
            since: it.since,
            resets_at: it.resets_at,
        })
    }

    /// The user has said yes in this session. It changes nothing when they were asked
    /// about an earlier time.
    pub(super) fn allow(&mut self, ask: Ask, session: Id) {
        if let Some(it) = &mut self.used_up
            && it.since == ask.since
        {
            it.yes.insert(session, ask.resets_at);
        }
    }

    pub(super) fn began(&self) -> Began {
        Began(self.changes)
    }

    /// There is something left, says a reply that began then.
    pub(super) fn is_fine(&mut self, began: Began) {
        if self.used_up.as_ref().is_some_and(|it| began.0 >= it.since) {
            self.used_up = None;
        }
    }

    /// A reply that began then has all of its answer, and has said nothing about how
    /// much is left. So there was something: of the plan, or credits.
    pub(super) fn has_answered(&mut self, began: Began) {
        if self.used_up.as_ref().is_some_and(|it| !it.credits) {
            self.is_fine(began);
        }
    }

    /// There is nothing left. With `credits` the user pays for this reply.
    pub(super) fn is_used_up(&mut self, now: i64, resets_at: Option<i64>, credits: bool) {
        if self.look(now).is_none() {
            self.changes += 1;
        }
        let since = self.changes;
        let it = self.used_up.get_or_insert_with(|| UsedUp {
            resets_at,
            credits: false,
            yes: HashMap::new(),
            since,
        });
        it.resets_at = resets_at.or(it.resets_at);
        if credits && !it.credits {
            it.credits = true;
            // Those that began before this do not know about it.
            self.changes += 1;
            it.since = self.changes;
        }
    }

    /// It is over when the plan has usage again.
    fn look(&mut self, now: i64) -> Option<&UsedUp> {
        self.used_up.take_if(|it| !is_ahead(it.resets_at, now));
        self.used_up.as_ref()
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
        let here = Id::new();
        let mut usage = Usage::default();
        assert_eq!(usage.used_up(NOW), None);
        assert_eq!(usage.asks(NOW, Some(&here)), None);

        usage.is_used_up(NOW, Some(5_000), true);
        assert_eq!(credits(&mut usage, NOW), Some(UsageCredits::Asks));
        let ask = usage.asks(NOW, Some(&here)).expect("asks");
        assert_eq!(ask.resets_at, Some(5_000));
        usage.allow(ask, here.clone());
        assert_eq!(usage.asks(NOW, Some(&here)), None);
        // The next reply says the same, and nobody is asked again here.
        usage.is_used_up(NOW, Some(5_000), true);
        assert_eq!(credits(&mut usage, NOW), Some(UsageCredits::Allowed));
        assert_eq!(usage.asks(NOW, Some(&here)), None);

        // It is used up again after there was more.
        assert_eq!(usage.used_up(5_000), None);
        usage.is_used_up(5_000, None, true);
        let again = usage.asks(5_000, Some(&here)).expect("asks");
        assert_ne!(ask, again);
        // A yes to the old question comes too late.
        usage.allow(ask, here.clone());
        assert_eq!(usage.asks(5_000, Some(&here)), Some(again));
        assert_eq!(credits(&mut usage, 5_000), Some(UsageCredits::Asks));
    }

    #[test]
    fn a_yes_is_for_one_session() {
        let (here, there) = (Id::new(), Id::new());
        let mut usage = Usage::default();
        usage.is_used_up(NOW, None, true);
        let ask = usage.asks(NOW, Some(&here)).expect("asks");
        assert_eq!(usage.asks(NOW, Some(&there)), Some(ask));
        usage.allow(ask, here.clone());
        assert_eq!(usage.asks(NOW, Some(&here)), None);
        assert_eq!(usage.asks(NOW, Some(&there)), Some(ask));
        assert_eq!(usage.asks(NOW, None), Some(ask));
        assert_eq!(credits(&mut usage, NOW), Some(UsageCredits::Allowed));
        usage.allow(ask, there.clone());
        assert_eq!(usage.asks(NOW, Some(&there)), None);
        assert_eq!(usage.asks(NOW, None), Some(ask));
    }

    /// A plan can have more than one limit. When another one is reached meanwhile it
    /// lasts longer than the user was told.
    #[test]
    fn a_yes_is_good_for_as_long_as_the_question_said() {
        let here = Id::new();
        let mut usage = Usage::default();
        usage.is_used_up(NOW, Some(5_000), true);
        let ask = usage.asks(NOW, Some(&here)).expect("asks");
        usage.allow(ask, here.clone());
        usage.is_used_up(NOW, Some(9_000), true);
        assert_eq!(usage.asks(4_999, Some(&here)), None);
        assert_eq!(credits(&mut usage, 4_999), Some(UsageCredits::Allowed));
        let again = usage.asks(5_000, Some(&here)).expect("asks");
        assert_eq!(again.resets_at, Some(9_000));
        assert_eq!(credits(&mut usage, 5_000), Some(UsageCredits::Asks));
        usage.allow(again, here.clone());
        assert_eq!(usage.asks(8_999, Some(&here)), None);
        assert_eq!(usage.used_up(9_000), None);
    }

    /// Two replies at once: the first says that credits are used, and the second,
    /// which began before that, says that all is well.
    #[test]
    fn a_reply_that_began_earlier_knows_less() {
        let here = Id::new();
        let mut usage = Usage::default();
        let began = usage.began();
        usage.is_used_up(NOW, None, true);
        usage.is_fine(began);
        let ask = usage.asks(NOW, Some(&here)).expect("still asks");
        usage.allow(ask, here.clone());
        usage.is_fine(began);
        assert_eq!(credits(&mut usage, NOW), Some(UsageCredits::Allowed));
        usage.is_fine(usage.began());
        assert_eq!(usage.used_up(NOW), None);
    }

    /// It can have been paid with credits. Without them it can't.
    #[test]
    fn a_reply_that_says_nothing_about_credits() {
        let (here, there) = (Id::new(), Id::new());
        let mut usage = Usage::default();
        usage.is_used_up(NOW, None, true);
        let ask = usage.asks(NOW, Some(&here)).expect("asks");
        usage.allow(ask, here.clone());
        usage.has_answered(usage.began());
        assert_eq!(usage.asks(NOW, Some(&there)), Some(ask));
        assert_eq!(usage.asks(NOW, Some(&here)), None);

        let mut usage = Usage::default();
        let began = usage.began();
        usage.is_used_up(NOW, None, false);
        usage.has_answered(began);
        assert_eq!(credits(&mut usage, NOW), Some(UsageCredits::No));
        usage.has_answered(usage.began());
        assert_eq!(usage.used_up(NOW), None);
    }

    #[test]
    fn credits_can_begin_later() {
        let here = Id::new();
        let mut usage = Usage::default();
        usage.is_used_up(NOW, Some(9_000), false);
        assert_eq!(credits(&mut usage, NOW), Some(UsageCredits::No));
        assert_eq!(usage.asks(NOW, Some(&here)), None);
        let began = usage.began();
        usage.is_used_up(NOW, None, true);
        let ask = usage.asks(NOW, Some(&here)).expect("asks");
        assert_eq!(ask.resets_at, Some(9_000));
        usage.is_fine(began);
        assert!(usage.asks(NOW, Some(&here)).is_some());

        let mut usage = Usage::default();
        usage.is_used_up(NOW, None, false);
        usage.is_fine(usage.began());
        assert_eq!(usage.used_up(NOW), None);
    }
}
