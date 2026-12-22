//! How often GitHub is asked. All times are what a [`Clock`](super::Clock) has
//! run, in milliseconds.

use std::collections::VecDeque;

const MINUTE: u64 = 60_000;

/// Between two looks at one folder.
pub(super) const EVERY: u64 = MINUTE;
/// Between two looks at one folder while they fail.
pub(super) const LONGEST: u64 = 15 * MINUTE;
/// Between two times that the user asks for one.
pub(super) const CLICKS: u64 = 10_000;
/// Between two looks at checks that have all ended, for the same commit. They
/// can be started again.
pub(super) const ENDED: u64 = 10 * MINUTE;
/// How often `gh` is started within a minute, for all folders together.
pub(super) const CALLS: usize = 6;

/// How long to wait after so many failures in a row.
pub(super) fn wait(failures: u32) -> u64 {
    (EVERY << failures.min(4)).min(LONGEST)
}

/// When to look at a folder. It outlives whoever watches it, so that opening and
/// closing something on the screen does not make GitHub be asked more often.
#[derive(Debug, Default)]
pub(super) struct Pace {
    /// When the last look began.
    began: Option<u64>,
    /// It was stopped before it had come to anything.
    is_cut_short: bool,
    failures: u32,
    /// When the user last asked for one.
    clicked: Option<u64>,
    /// They have, and it has not begun.
    is_wanted: bool,
}

impl Pace {
    /// When the next look may begin.
    pub(super) fn due(&self) -> u64 {
        match self.began {
            _ if self.is_wanted => 0,
            None => 0,
            Some(began) if self.is_cut_short => began + CLICKS,
            Some(began) => began + wait(self.failures),
        }
    }

    /// The user asks for a look. When it is too early, returns how long it is
    /// until they may.
    pub(super) fn click(&mut self, now: u64) -> Result<(), u64> {
        let free = self.clicked.map_or(0, |it| it + CLICKS);
        if free > now {
            return Err(free - now);
        }
        self.clicked = Some(now);
        self.is_wanted = true;
        Ok(())
    }

    /// A look begins. Returns whether the user has asked for it.
    pub(super) fn begin(&mut self, now: u64) -> bool {
        self.began = Some(now);
        self.is_cut_short = true;
        std::mem::take(&mut self.is_wanted)
    }

    pub(super) fn end(&mut self, worked: bool) {
        self.is_cut_short = false;
        self.failures = if worked { 0 } else { self.failures + 1 };
    }

    /// The next look is about something else, so what failed says nothing about
    /// it. Returns whether that makes a difference.
    pub(super) fn forgive(&mut self) -> bool {
        std::mem::take(&mut self.failures) > 0
    }
}

/// The starts of the last minute.
#[derive(Debug, Default)]
pub(super) struct Budget(VecDeque<u64>);

impl Budget {
    /// When the next one is allowed.
    pub(super) fn free(&mut self, now: u64) -> u64 {
        while self.0.front().is_some_and(|it| it + MINUTE <= now) {
            self.0.pop_front();
        }
        match self.0.front() {
            Some(first) if self.0.len() >= CALLS => first + MINUTE,
            _ => now,
        }
    }

    pub(super) fn spend(&mut self, now: u64) {
        self.0.push_back(now);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn once_a_minute_and_less_often_after_errors() {
        let mut pace = Pace::default();
        assert_eq!(pace.due(), 0, "at once the first time");
        let mut now = 5_000;
        assert!(!pace.begin(now));
        pace.end(true);
        assert_eq!(pace.due(), now + MINUTE);
        for minutes in [2, 4, 8, 15, 15, 15] {
            now = pace.due();
            pace.begin(now);
            pace.end(false);
            assert_eq!(pace.due(), now + minutes * MINUTE);
        }
        pace.begin(now);
        pace.end(true);
        assert_eq!(pace.due(), now + MINUTE);

        pace.end(false);
        assert!(pace.forgive() && !pace.forgive());
        assert_eq!(pace.due(), now + MINUTE);

        // Whoever comes back to one that was cut short does not wait a minute.
        pace.begin(now);
        assert_eq!(pace.due(), now + 10_000);
    }

    #[test]
    fn clicks() {
        let mut pace = Pace::default();
        pace.begin(0);
        pace.end(false);
        assert_eq!(pace.click(1_000), Ok(()));
        assert_eq!(pace.due(), 0);
        assert_eq!(pace.click(1_001), Err(9_999));
        assert_eq!(pace.click(10_999), Err(1));
        assert!(pace.begin(2_000), "it is the one that was asked for");
        pace.end(true);
        assert_eq!(pace.due(), 62_000);
        assert_eq!(pace.click(11_000), Ok(()));
        // One that comes while a look goes on is not lost.
        pace.begin(11_000);
        assert_eq!(pace.click(21_000), Ok(()));
        pace.end(true);
        assert_eq!(pace.due(), 0);
    }

    #[test]
    fn six_in_a_minute() {
        let mut budget = Budget::default();
        for now in [0, 10, 20, 30, 40, 50] {
            assert_eq!(budget.free(now), now);
            budget.spend(now);
        }
        assert_eq!(budget.free(50), MINUTE);
        assert_eq!(budget.free(MINUTE - 1), MINUTE);
        assert_eq!(budget.free(MINUTE), MINUTE);
        budget.spend(MINUTE);
        assert_eq!(budget.free(MINUTE), MINUTE + 10);
        assert_eq!(budget.free(10 * MINUTE), 10 * MINUTE);
    }
}
