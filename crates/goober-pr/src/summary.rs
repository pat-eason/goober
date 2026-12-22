//! One line about all checks.

use crate::checks::{Bucket, Check};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Counts {
    pub fail: u32,
    pub unknown: u32,
    pub pending: u32,
    pub cancel: u32,
    pub pass: u32,
    pub skipping: u32,
}

impl Counts {
    pub(crate) fn of(checks: &[Check]) -> Self {
        let mut counts = Self::default();
        for check in checks {
            *match check.bucket {
                Bucket::Fail => &mut counts.fail,
                Bucket::Unknown => &mut counts.unknown,
                Bucket::Pending => &mut counts.pending,
                Bucket::Cancel => &mut counts.cancel,
                Bucket::Pass => &mut counts.pass,
                Bucket::Skipping => &mut counts.skipping,
            } += 1;
        }
        counts
    }

    pub fn all(&self) -> u32 {
        self.fail + self.unknown + self.pending + self.cancel + self.pass + self.skipping
    }

    /// Whether each of them has ended. Checks appear one by one after a push, so
    /// none at all is no end.
    pub fn are_over(&self) -> bool {
        self.all() > 0 && self.pending == 0 && self.unknown == 0
    }

    /// Whether there is nothing but checks that have passed or were skipped.
    pub fn are_all_good(&self) -> bool {
        self.fail + self.unknown + self.pending + self.cancel == 0
    }
}

/// The worst comes first, and "passed" is only said when nothing else is left.
pub fn summary(counts: &Counts) -> String {
    let all = counts.all();
    let of = |count: u32, one: &str, many: &str| match count {
        1 => format!("1 check {one}"),
        _ => format!("{count} checks {many}"),
    };
    let every = |one: &str, many: &str| match all {
        1 => format!("1 check {one}"),
        _ => format!("All {all} checks {many}"),
    };
    if all == 0 {
        "No checks reported".to_owned()
    } else if counts.fail > 0 {
        of(counts.fail, "failed", "failed")
    } else if counts.unknown > 0 {
        format!("Unknown: {} of {all}", counts.unknown)
    } else if counts.pending > 0 {
        format!("Running: {} of {all} done", all - counts.pending)
    } else if counts.cancel > 0 {
        of(counts.cancel, "was canceled", "were canceled")
    } else if counts.pass == 0 {
        every("was skipped", "were skipped")
    } else if counts.skipping > 0 {
        every("passed", "passed or skipped")
    } else {
        every("passed", "passed")
    }
}

#[cfg(test)]
mod tests {
    use serde_json::{Value, json};

    use super::*;
    use crate::Limits;
    use crate::checks::tests::{all, one};

    /// So many of each: fail, unknown, pending, cancel, pass, skipping.
    fn mix(counts: [usize; 6]) -> Vec<Value> {
        let buckets = ["fail", "odd", "pending", "cancel", "pass", "skipping"];
        let some = buckets.iter().zip(counts);
        some.flat_map(|(bucket, count)| {
            (0..count).map(move |it| one(&format!("{bucket} {it}"), bucket, json!({})))
        })
        .rev()
        .collect()
    }

    #[test]
    fn summary_sentences() {
        for (counts, said) in [
            ([0, 0, 0, 0, 9, 0], "All 9 checks passed"),
            ([0, 0, 0, 0, 7, 2], "All 9 checks passed or skipped"),
            ([0, 0, 0, 0, 0, 9], "All 9 checks were skipped"),
            ([0, 0, 0, 0, 1, 0], "1 check passed"),
            ([0, 0, 0, 0, 0, 1], "1 check was skipped"),
            ([1, 0, 0, 0, 8, 0], "1 check failed"),
            ([1, 1, 3, 1, 2, 1], "1 check failed"),
            ([2, 0, 7, 0, 0, 0], "2 checks failed"),
            ([0, 1, 0, 0, 8, 0], "Unknown: 1 of 9"),
            ([0, 1, 4, 1, 3, 0], "Unknown: 1 of 9"),
            ([0, 0, 4, 0, 5, 0], "Running: 5 of 9 done"),
            ([0, 0, 4, 1, 3, 1], "Running: 5 of 9 done"),
            ([0, 0, 9, 0, 0, 0], "Running: 0 of 9 done"),
            ([0, 0, 0, 1, 8, 0], "1 check was canceled"),
            ([0, 0, 0, 2, 7, 0], "2 checks were canceled"),
            ([0, 0, 0, 0, 0, 0], "No checks reported"),
            ([0, 0, 0, 0, 200, 0], "All 200 checks passed"),
            ([0, 0, 0, 0, 201, 0], "All 201 checks passed"),
        ] {
            let checks = all(&mix(counts));
            assert_eq!(summary(&checks.counts), said, "{counts:?}");
            let only_good = counts[..4] == [0; 4] && counts[4..] != [0; 2];
            assert_eq!(
                checks.counts.are_over(),
                counts[1] + counts[2] == 0 && counts != [0; 6]
            );
            assert_eq!(checks.counts.are_all_good(), counts[..4] == [0; 4]);
            assert_eq!(said.contains("passed"), only_good && counts[4] > 0);
        }
    }

    #[test]
    fn those_that_failed_come_first_and_all_are_counted() {
        let checks = all(&mix([1, 1, 1, 1, 200, 1]));
        assert_eq!(checks.list.len(), Limits::CHECKS);
        assert_eq!(checks.more, 5);
        assert_eq!((checks.counts.all(), checks.counts.pass), (205, 200));
        let first: Vec<_> = checks.list.iter().map(|it| it.bucket).take(5).collect();
        assert_eq!(
            first,
            [
                Bucket::Fail,
                Bucket::Unknown,
                Bucket::Pending,
                Bucket::Cancel,
                Bucket::Pass,
            ]
        );
        assert_eq!(checks.and_more().as_deref(), Some("and 5 more"));
        let one_more = all(&mix([0, 0, 0, 0, 201, 0]));
        assert_eq!(one_more.and_more().as_deref(), Some("and 1 more"));
        assert_eq!(all(&mix([0, 0, 0, 0, 200, 0])).and_more(), None);

        let twins = all(&[
            one("build", "pass", json!({"workflow": "One"})),
            one("build", "pass", json!({"workflow": "Two"})),
        ]);
        let of: Vec<_> = twins.list.iter().map(|it| it.workflow.as_str()).collect();
        assert_eq!(of, ["One", "Two"]);
    }
}
