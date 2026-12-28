//! What the replies have said about how much is left of the plan. In memory only.
//!
//! A plan that is used up can go on with usage credits, which the user pays for, if
//! they have turned those on in their account. The program says so once it has
//! begun to use them, and not before. From then on no other reply starts, until the
//! user has said yes.
//!
//! A yes is for one session with its threads, because that is where the user was
//! asked. It is good for this one time that the plan is used up, never for longer
//! than the question said, and for a day at most.
//!
//! Two replies can be written at once, and one that began earlier can end later. So
//! only a reply that began after the last change can say that all is well again. And
//! once credits were used, a reply that says nothing about them says nothing: it can
//! have been paid with them.

use std::collections::HashMap;

use goober_protocol::claude_plan::{ClaudePlanUsedUp, PlanUsedUp, UsageCredits};
use goober_store::Id;

/// How long a yes is good at most, in milliseconds. A plan can be used up for weeks,
/// and nobody says until when for sure. All replies of that time must not cost money
/// because of one click.
const LONGEST_YES: i64 = 24 * 60 * 60 * 1_000;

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
pub(super) struct Began {
    changes: u64,
    /// Credits paid at that time, and it had a yes.
    credits: bool,
}

#[derive(Debug, Default)]
pub(super) struct Usage {
    used_up: Option<UsedUp>,
    changes: u64,
    /// The last change that credits began with. None so far is 0.
    credits_began: u64,
}

#[derive(Debug)]
struct UsedUp {
    /// Milliseconds since 1970. A plan has more than one limit, for some hours and for
    /// the week, and a message is about one of them. This is the last of those that
    /// were said.
    resets_at: Option<i64>,
    /// A reply has shown that credits pay.
    credits: bool,
    /// The sessions in which the user has said yes, and until when that is good.
    yes: HashMap<Id, i64>,
    since: u64,
}

impl Usage {
    /// None as long as nothing says that it is used up.
    pub(super) fn used_up(&mut self, now: i64) -> Option<PlanUsedUp> {
        self.look(now).map(|it| PlanUsedUp {
            resets_at: it.resets_at,
            credits: match it.credits {
                false => UsageCredits::No,
                true if it.yes.values().any(|until| *until > now) => UsageCredits::Allowed,
                true => UsageCredits::Asks,
            },
        })
    }

    /// The same for one session, with until when a yes there is good. Nobody has said
    /// yes in one that has yet to begin.
    pub(super) fn used_up_in(&mut self, now: i64, session: Option<&Id>) -> ClaudePlanUsedUp {
        let asks = self.asks(now, session).is_some();
        let Some(it) = self.look(now) else {
            return ClaudePlanUsedUp {
                used_up: None,
                yes_until: None,
            };
        };
        let is_allowed = it.credits && !asks;
        let yes = session.and_then(|session| it.yes.get(session));
        ClaudePlanUsedUp {
            used_up: Some(PlanUsedUp {
                resets_at: it.resets_at,
                credits: match it.credits {
                    false => UsageCredits::No,
                    true if is_allowed => UsageCredits::Allowed,
                    true => UsageCredits::Asks,
                },
            }),
            yes_until: yes.copied().filter(|_| is_allowed),
        }
    }

    /// What the user has to be asked before anything is sent for this session. What
    /// is in none is always held back: there is no place where they could say yes.
    pub(super) fn asks(&mut self, now: i64, session: Option<&Id>) -> Option<Ask> {
        let it = self.look(now)?;
        let yes = session.and_then(|session| it.yes.get(session));
        let is_allowed = yes.is_some_and(|until| *until > now);
        (it.credits && !is_allowed).then_some(Ask {
            since: it.since,
            resets_at: it.resets_at,
        })
    }

    /// The user has said yes in this session. It changes nothing when they were asked
    /// about an earlier time.
    pub(super) fn allow(&mut self, now: i64, ask: Ask, session: Id) {
        if let Some(it) = &mut self.used_up
            && it.since == ask.since
        {
            let longest = now.saturating_add(LONGEST_YES);
            let until = ask.resets_at.map_or(longest, |at| at.min(longest));
            it.yes.insert(session, until);
        }
    }

    /// The user has deleted what they said yes to in this session.
    pub(super) fn forget(&mut self, session: &Id) {
        if let Some(it) = &mut self.used_up {
            it.yes.remove(session);
        }
    }

    pub(super) fn began(&mut self, now: i64) -> Began {
        Began {
            credits: self.look(now).is_some_and(|it| it.credits),
            changes: self.changes,
        }
    }

    /// Whether nobody has seen that credits pay, neither when this reply began nor
    /// since then. Only then the plan has paid for it.
    pub(super) fn no_credits(&self, began: Began) -> bool {
        !began.credits && self.credits_began <= began.changes
    }

    /// The plan pays, says a reply that began then.
    pub(super) fn is_fine(&mut self, began: Began) {
        let is_later = |it: &UsedUp| began.changes >= it.since;
        self.used_up.take_if(|it| is_later(it));
    }

    /// A reply that began then has all of its answer, and has said nothing about who
    /// has paid for it. So there was something: of the plan, or credits.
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
        // Some is more than none.
        it.resets_at = it.resets_at.max(resets_at);
        if credits && !it.credits {
            it.credits = true;
            // Those that began before this do not know about it.
            self.changes += 1;
            it.since = self.changes;
            self.credits_began = self.changes;
        }
    }

    /// It is over when the plan has usage again.
    fn look(&mut self, now: i64) -> Option<&UsedUp> {
        self.used_up
            .take_if(|it| it.resets_at.is_some_and(|at| at <= now));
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
        usage.allow(NOW, ask, here.clone());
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
        usage.allow(5_000, ask, here.clone());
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
        usage.allow(NOW, ask, here.clone());
        assert_eq!(usage.asks(NOW, Some(&here)), None);
        assert_eq!(usage.asks(NOW, Some(&there)), Some(ask));
        assert_eq!(usage.asks(NOW, None), Some(ask));
        assert_eq!(credits(&mut usage, NOW), Some(UsageCredits::Allowed));
        usage.allow(NOW, ask, there.clone());
        assert_eq!(usage.asks(NOW, Some(&there)), None);
        assert_eq!(usage.asks(NOW, None), Some(ask));
        // What is said in one of them is deleted.
        usage.forget(&here);
        assert_eq!(usage.asks(NOW, Some(&here)), Some(ask));
        assert_eq!(usage.asks(NOW, Some(&there)), None);
        // Nothing is known about any yes when the plan is not used up.
        Usage::default().forget(&here);
    }

    /// What a session is told is what happens there: it has a yes when nobody would be
    /// asked, and for exactly as long.
    #[test]
    fn what_one_session_is_told() {
        let (here, there) = (Id::new(), Id::new());
        let mut usage = Usage::default();
        let nothing = ClaudePlanUsedUp {
            used_up: None,
            yes_until: None,
        };
        let told = |resets_at, credits, yes_until| ClaudePlanUsedUp {
            used_up: Some(PlanUsedUp { resets_at, credits }),
            yes_until,
        };
        assert_eq!(usage.used_up_in(NOW, Some(&here)), nothing);
        usage.is_used_up(NOW, Some(5_000), false);
        let no = told(Some(5_000), UsageCredits::No, None);
        assert_eq!(usage.used_up_in(NOW, Some(&here)), no);

        usage.is_used_up(NOW, Some(5_000), true);
        let ask = usage.asks(NOW, Some(&here)).expect("asks");
        usage.allow(NOW, ask, here.clone());
        // Another limit is reached, and that one is over later than the yes.
        usage.is_used_up(NOW, Some(9_000), true);
        let yes = told(Some(9_000), UsageCredits::Allowed, Some(5_000));
        let asks = told(Some(9_000), UsageCredits::Asks, None);
        assert_eq!(usage.used_up_in(4_999, Some(&here)), yes);
        assert_eq!(usage.used_up_in(4_999, Some(&there)), asks);
        assert_eq!(usage.used_up_in(4_999, None), asks, "it has yet to begin");
        assert_eq!(usage.used_up_in(5_000, Some(&here)), asks);
        assert_eq!(usage.used_up_in(9_000, Some(&here)), nothing);

        usage.is_used_up(9_000, None, true);
        let ask = usage.asks(9_000, Some(&here)).expect("asks");
        usage.allow(9_000, ask, here.clone());
        let until = Some(9_000 + LONGEST_YES);
        let yes = told(None, UsageCredits::Allowed, until);
        assert_eq!(usage.used_up_in(9_000, Some(&here)), yes);
        usage.forget(&here);
        let asks = told(None, UsageCredits::Asks, None);
        assert_eq!(usage.used_up_in(9_000, Some(&here)), asks);
    }

    /// A plan can have more than one limit. When another one is reached meanwhile it
    /// lasts longer than the user was told.
    #[test]
    fn a_yes_is_good_for_as_long_as_the_question_said() {
        let here = Id::new();
        let mut usage = Usage::default();
        usage.is_used_up(NOW, Some(5_000), true);
        let ask = usage.asks(NOW, Some(&here)).expect("asks");
        usage.allow(NOW, ask, here.clone());
        usage.is_used_up(NOW, Some(9_000), true);
        assert_eq!(usage.asks(4_999, Some(&here)), None);
        assert_eq!(credits(&mut usage, 4_999), Some(UsageCredits::Allowed));
        let again = usage.asks(5_000, Some(&here)).expect("asks");
        assert_eq!(again.resets_at, Some(9_000));
        assert_eq!(credits(&mut usage, 5_000), Some(UsageCredits::Asks));
        usage.allow(5_000, again, here.clone());
        assert_eq!(usage.asks(8_999, Some(&here)), None);
        assert_eq!(usage.used_up(9_000), None);
    }

    /// Whether nobody has said until when, or it is in weeks.
    #[test]
    fn a_yes_is_good_for_a_day_at_most() {
        const DAY: i64 = 86_400_000;
        let here = Id::new();
        for resets_at in [None, Some(NOW + 20 * DAY)] {
            let mut usage = Usage::default();
            usage.is_used_up(NOW, resets_at, true);
            // It counts from the click, and not from when the question came up.
            let clicked = NOW + 3 * DAY;
            let ask = usage.asks(clicked, Some(&here)).expect("asks");
            usage.allow(clicked, ask, here.clone());
            let last = clicked + DAY - 1;
            assert_eq!(usage.asks(last, Some(&here)), None);
            assert_eq!(credits(&mut usage, last), Some(UsageCredits::Allowed));
            assert_eq!(usage.asks(last + 1, Some(&here)), Some(ask));
            assert_eq!(credits(&mut usage, last + 1), Some(UsageCredits::Asks));
        }
    }

    /// One limit is for some hours and one for the week. When the first is over the
    /// plan is still used up.
    #[test]
    fn the_later_of_two_times() {
        let here = Id::new();
        for times in [
            [Some(5_000), Some(9_000)],
            [Some(9_000), Some(5_000)],
            [Some(9_000), None],
            [None, Some(9_000)],
        ] {
            let mut usage = Usage::default();
            for resets_at in times {
                usage.is_used_up(NOW, resets_at, true);
            }
            let ask = usage.asks(8_999, Some(&here)).expect("asks");
            assert_eq!(ask.resets_at, Some(9_000), "{times:?}");
            assert_eq!(usage.used_up(9_000), None);
        }
    }

    /// Before it began, or while it was written, whoever has shown it.
    #[test]
    fn whether_credits_were_seen_during_a_reply() {
        let mut usage = Usage::default();
        let first = usage.began(NOW);
        assert!(usage.no_credits(first));
        usage.is_used_up(NOW, Some(5_000), false);
        assert!(usage.no_credits(first), "that is not about credits");
        let second = usage.began(NOW);
        usage.is_used_up(NOW, None, true);
        let third = usage.began(NOW);
        // It is over, and that changes nothing about those.
        assert_eq!(usage.used_up(5_000), None);
        for began in [first, second, third] {
            assert!(!usage.no_credits(began), "{began:?}");
        }
        let fourth = usage.began(5_000);
        assert!(usage.no_credits(fourth));
        usage.is_used_up(5_000, None, true);
        assert!(!usage.no_credits(fourth));
    }

    /// Two replies at once: the first says that credits are used, and the second,
    /// which began before that, says that all is well.
    #[test]
    fn a_reply_that_began_earlier_knows_less() {
        let here = Id::new();
        let mut usage = Usage::default();
        let began = usage.began(NOW);
        usage.is_used_up(NOW, None, true);
        usage.is_fine(began);
        let ask = usage.asks(NOW, Some(&here)).expect("still asks");
        usage.allow(NOW, ask, here.clone());
        usage.is_fine(began);
        assert_eq!(credits(&mut usage, NOW), Some(UsageCredits::Allowed));
        let later = usage.began(NOW);
        usage.is_fine(later);
        assert_eq!(usage.used_up(NOW), None);
    }

    /// It can have been paid with credits. Without them it can't.
    #[test]
    fn a_reply_that_says_nothing_about_credits() {
        let (here, there) = (Id::new(), Id::new());
        let mut usage = Usage::default();
        usage.is_used_up(NOW, None, true);
        let ask = usage.asks(NOW, Some(&here)).expect("asks");
        usage.allow(NOW, ask, here.clone());
        let later = usage.began(NOW);
        usage.has_answered(later);
        assert_eq!(usage.asks(NOW, Some(&there)), Some(ask));
        assert_eq!(usage.asks(NOW, Some(&here)), None);

        let mut usage = Usage::default();
        let began = usage.began(NOW);
        usage.is_used_up(NOW, None, false);
        usage.has_answered(began);
        assert_eq!(credits(&mut usage, NOW), Some(UsageCredits::No));
        let later = usage.began(NOW);
        usage.has_answered(later);
        assert_eq!(usage.used_up(NOW), None);
    }

    #[test]
    fn credits_can_begin_later() {
        let here = Id::new();
        let mut usage = Usage::default();
        usage.is_used_up(NOW, Some(9_000), false);
        assert_eq!(credits(&mut usage, NOW), Some(UsageCredits::No));
        assert_eq!(usage.asks(NOW, Some(&here)), None);
        let began = usage.began(NOW);
        usage.is_used_up(NOW, None, true);
        let ask = usage.asks(NOW, Some(&here)).expect("asks");
        assert_eq!(ask.resets_at, Some(9_000));
        usage.is_fine(began);
        assert!(usage.asks(NOW, Some(&here)).is_some());

        let mut usage = Usage::default();
        usage.is_used_up(NOW, None, false);
        let later = usage.began(NOW);
        usage.is_fine(later);
        assert_eq!(usage.used_up(NOW), None);
    }
}
