//! The checks of a pull request, as `gh pr checks` prints them.

use std::collections::HashSet;

use crate::Limits;
use crate::link::{Link, link};
use crate::problem::{Ended, Problem, objects, went_well};
use crate::pull_request::MergeState;
use crate::summary::Counts;
use crate::text::short;
use crate::time::moment;
use crate::value::{Fields, text};

/// What has become of a check. In the order in which they are listed.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Bucket {
    Fail,
    /// Goober cannot tell. Never the same as passed.
    Unknown,
    Pending,
    Cancel,
    Pass,
    Skipping,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Required {
    Yes,
    No,
    Unknown,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Check {
    pub bucket: Bucket,
    pub name: String,
    pub workflow: String,
    pub description: String,
    pub started_ms: Option<i64>,
    pub completed_ms: Option<i64>,
    pub required: Required,
    pub link: Option<Link>,
    /// Its name and its workflow as they came.
    key: Key,
}

type Key = (String, String);

impl Check {
    /// How long it took. None while it runs.
    pub fn duration_ms(&self) -> Option<u64> {
        let (started, completed) = self.started_ms.zip(self.completed_ms)?;
        u64::try_from(completed - started).ok()
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Checks {
    /// Those that have failed first.
    pub list: Vec<Check>,
    /// How many there are beside the ones in the list.
    pub more: u32,
    /// Of all of them.
    pub counts: Counts,
    /// When the last one of all of them ended. None when one of them does not say.
    ended_ms: Option<i64>,
}

/// How long the last check has to be over before no other one is expected.
const CALM_MS: i64 = 5 * 60 * 1000;

/// The checks that have to pass, by what `gh pr checks --required` prints.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RequiredNames(HashSet<Key>);

/// Read what `gh pr checks` has printed.
pub fn read_checks(ended: Ended, output: &[u8]) -> Result<Checks, Problem> {
    has_answer(ended)?;
    // It fails like this when there are no checks, but it also does when
    // something went wrong. Nobody can tell from outside, so it is neither.
    let is_silent = output.iter().all(u8::is_ascii_whitespace);
    let why = if ended == Ended::Exit(1) && !is_silent && !output.starts_with(b"[]") {
        Problem::Failed(Some(1))
    } else {
        Problem::ChecksUnreadable
    };
    let found = objects(ended, output).ok_or(why)?;
    let mut list: Vec<_> = found.iter().map(read).collect();
    let counts = Counts::of(&list);
    // It says that not all is well, and nothing in the list says why.
    if ended != Ended::Exit(0) && counts.are_all_good() {
        return Err(Problem::ChecksUnreadable);
    }
    let ends: Option<Vec<_>> = list.iter().map(|it| it.completed_ms).collect();
    let ended_ms = ends.and_then(|it| it.into_iter().max());
    // Nothing else changes places, so two with the same name stay as they were.
    list.sort_by_key(|it| it.bucket);
    let more = list.len().saturating_sub(Limits::CHECKS);
    list.truncate(Limits::CHECKS);
    Ok(Checks {
        list,
        more: u32::try_from(more).unwrap_or(u32::MAX),
        counts,
        ended_ms,
    })
}

/// `gh pr checks` also prints its answer when one of them has failed, which is 1
/// like any other failure, and when one has not ended, which is 8.
fn has_answer(ended: Ended) -> Result<(), Problem> {
    match ended {
        Ended::Exit(1 | 8) => Ok(()),
        _ => went_well(ended),
    }
}

/// Read which checks are required. None when that is not known: `gh` also fails
/// when none is.
pub fn read_required(ended: Ended, output: &[u8]) -> Option<RequiredNames> {
    has_answer(ended).ok()?;
    let found = objects(ended, output)?;
    let keys = found.iter().map(|it| {
        let name = text(it, "name")?;
        Some((name.to_owned(), text(it, "workflow")?.to_owned()))
    });
    keys.collect::<Option<_>>().map(RequiredNames)
}

impl Checks {
    /// Mark which of them are required, or that nobody knows.
    pub fn mark_required(&mut self, required: Option<&RequiredNames>) {
        for check in &mut self.list {
            check.required = match required {
                None => Required::Unknown,
                Some(names) if names.0.contains(&check.key) => Required::Yes,
                Some(_) => Required::No,
            };
        }
    }

    /// Whether these, which were read at `read_ms`, will most likely stay as they
    /// are. That each of them has ended is not enough: a slow one, or one that
    /// waits for another, is only listed later. So the last one has to be over for
    /// a while, and what GitHub says about merging must not speak of another one.
    pub fn are_settled(&self, merge_state: MergeState, read_ms: i64) -> bool {
        let is_calm = |ended: i64| ended <= read_ms.saturating_sub(CALM_MS);
        let speaks_of_another = matches!(
            merge_state,
            MergeState::Unstable | MergeState::Blocked | MergeState::Unknown
        );
        self.counts.are_over()
            && self.ended_ms.is_some_and(is_calm)
            && !(self.counts.are_all_good() && speaks_of_another)
    }

    /// What to say below the list when it does not have all of them.
    pub fn and_more(&self) -> Option<String> {
        (self.more > 0).then(|| format!("and {} more", self.more))
    }
}

fn read(fields: &Fields) -> Check {
    let name = text(fields, "name").unwrap_or_default();
    let workflow = text(fields, "workflow").unwrap_or_default();
    let shown = match short(name, Limits::NAME) {
        shown if shown.is_empty() => "A check without a name".to_owned(),
        shown => shown,
    };
    let time = |field: &str| text(fields, field).and_then(moment);
    Check {
        bucket: bucket(fields),
        name: shown,
        workflow: short(workflow, Limits::NAME),
        description: short(
            text(fields, "description").unwrap_or_default(),
            Limits::DESCRIPTION,
        ),
        started_ms: time("startedAt"),
        completed_ms: time("completedAt"),
        required: Required::Unknown,
        link: text(fields, "link").and_then(link),
        key: (name.to_owned(), workflow.to_owned()),
    }
}

/// What `gh` says has become of it, and what GitHub says has to agree. When they
/// do not, or when something is not as it should be, nobody knows, unless one of
/// them says that it failed.
fn bucket(fields: &Fields) -> Bucket {
    let bucket = match text(fields, "bucket") {
        // The worst that can be said is never doubted.
        Some("fail") => return Bucket::Fail,
        Some("pass") => Bucket::Pass,
        Some("pending") => Bucket::Pending,
        Some("skipping") => Bucket::Skipping,
        Some("cancel") => Bucket::Cancel,
        _ => Bucket::Unknown,
    };
    let state = match text(fields, "state") {
        Some("ERROR" | "FAILURE" | "TIMED_OUT" | "ACTION_REQUIRED" | "STARTUP_FAILURE") => {
            return Bucket::Fail;
        }
        Some("SUCCESS") => Bucket::Pass,
        Some("SKIPPED" | "NEUTRAL") => Bucket::Skipping,
        Some("CANCELLED") => Bucket::Cancel,
        Some(
            "EXPECTED" | "REQUESTED" | "WAITING" | "QUEUED" | "PENDING" | "IN_PROGRESS" | "STALE",
        ) => Bucket::Pending,
        _ => Bucket::Unknown,
    };
    let rest = [
        "name",
        "workflow",
        "description",
        "event",
        "link",
        "startedAt",
        "completedAt",
    ];
    let is_whole = rest.iter().all(|it| text(fields, it).is_some());
    if bucket == state && is_whole {
        bucket
    } else {
        Bucket::Unknown
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use serde_json::{Value, json};

    use super::*;

    /// A check as `gh` prints it, with some fields changed.
    pub(crate) fn one(name: &str, bucket: &str, change: Value) -> Value {
        let state = match bucket {
            "pass" => "SUCCESS",
            "fail" => "FAILURE",
            "pending" => "IN_PROGRESS",
            "skipping" => "SKIPPED",
            "cancel" => "CANCELLED",
            _ => "SUCCESS",
        };
        let completed = match bucket {
            "pending" => "0001-01-01T00:00:00Z",
            _ => "2026-03-01T10:02:30Z",
        };
        let mut all = json!({
            "bucket": bucket,
            "completedAt": completed,
            "description": "",
            "event": "pull_request",
            "link": "https://github.com/acme/shop/actions/runs/1/job/2",
            "name": name,
            "startedAt": "2026-03-01T10:00:00Z",
            "state": state,
            "workflow": "CI",
        });
        for (name, value) in change.as_object().expect("an object") {
            all[name] = value.clone();
        }
        all
    }

    pub(crate) fn all(list: &[Value]) -> Checks {
        let text = Value::from(list.to_vec()).to_string();
        read_checks(Ended::Exit(0), text.as_bytes()).expect("reads")
    }

    fn only(check: Value) -> Check {
        all(&[check]).list.pop().expect("one")
    }

    #[test]
    fn json_strict_checks() {
        let good = only(one("build", "pass", json!({"more": 1})));
        assert_eq!(good.bucket, Bucket::Pass);
        assert_eq!(
            (good.name.as_str(), good.workflow.as_str()),
            ("build", "CI")
        );
        assert_eq!(good.duration_ms(), Some(150_000));
        assert_eq!(good.link.expect("one").host, "github.com");
        assert_eq!(good.required, Required::Unknown);
        let runs = only(one("build", "pending", json!({})));
        assert_eq!((runs.bucket, runs.completed_ms), (Bucket::Pending, None));
        assert_eq!(runs.duration_ms(), None);
        let backwards = json!({"completedAt": "2026-03-01T09:00:00Z"});
        let backwards = only(one("build", "pass", backwards));
        assert_eq!(backwards.duration_ms(), None);

        // Never passed, whatever is wrong with it.
        for bucket in ["pass", "pending", "skipping", "cancel"] {
            let fields = one("build", bucket, json!({}));
            for (field, _) in fields.as_object().expect("an object") {
                for wrong in [json!(1), json!(null), json!(["pass"]), json!(true)] {
                    let found = only(one("build", bucket, json!({ field: wrong })));
                    assert_eq!(found.bucket, Bucket::Unknown, "{bucket} {field}");
                }
                let mut without = fields.clone();
                without.as_object_mut().expect("an object").remove(field);
                assert_eq!(only(without).bucket, Bucket::Unknown, "{bucket} {field}");
            }
            for (field, odd) in [
                ("bucket", "passed"),
                ("bucket", "PASS"),
                ("bucket", ""),
                ("state", "GREAT"),
                ("state", "success"),
                ("state", ""),
            ] {
                let found = only(one("build", bucket, json!({ field: odd })));
                assert_eq!(found.bucket, Bucket::Unknown, "{bucket} {field}");
            }
        }
        // They do not agree.
        for (bucket, state, is) in [
            ("pass", "IN_PROGRESS", Bucket::Unknown),
            ("pass", "FAILURE", Bucket::Fail),
            ("pending", "STARTUP_FAILURE", Bucket::Fail),
            ("skipping", "SUCCESS", Bucket::Unknown),
            ("fail", "SUCCESS", Bucket::Fail),
            ("fail", "SOMETHING_NEW", Bucket::Fail),
        ] {
            let found = only(one("build", bucket, json!({"state": state})));
            assert_eq!(found.bucket, is, "{bucket} {state}");
        }
        let nameless = only(one("", "pass", json!({})));
        assert_eq!(nameless.name, "A check without a name");
    }

    #[test]
    fn exit_codes_checks() {
        let good = Value::from(vec![one("build", "fail", json!({}))]).to_string();
        let read = |ended, output: &str| read_checks(ended, output.as_bytes());
        for code in [0, 1, 8] {
            let found = read(Ended::Exit(code), &good).expect("reads");
            assert_eq!(found.counts.fail, 1);
        }
        assert!(read(Ended::Exit(0), "[]\n").expect("none").list.is_empty());
        // It says that something is wrong, so something in the list has to be.
        for bucket in ["fail", "pending", "cancel", "odd"] {
            let some = [
                one("build", "pass", json!({})),
                one("it", bucket, json!({})),
            ];
            let some = Value::from(some.to_vec()).to_string();
            for code in [1, 8] {
                assert!(read(Ended::Exit(code), &some).is_ok(), "{bucket} {code}");
            }
        }
        let fine = [
            one("build", "pass", json!({})),
            one("it", "skipping", json!({})),
        ];
        let fine = Value::from(fine.to_vec()).to_string();
        assert_eq!(read(Ended::Exit(0), &fine).expect("reads").counts.all(), 2);
        let failed = |code| Problem::Failed(Some(code));
        for (ended, output, why) in [
            (Ended::Exit(1), "", Problem::ChecksUnreadable),
            (Ended::Exit(1), " \n", Problem::ChecksUnreadable),
            (Ended::Exit(1), "[]", Problem::ChecksUnreadable),
            (Ended::Exit(8), "[]", Problem::ChecksUnreadable),
            (Ended::Exit(1), &fine, Problem::ChecksUnreadable),
            (Ended::Exit(8), &fine, Problem::ChecksUnreadable),
            (Ended::Exit(0), "", Problem::ChecksUnreadable),
            (Ended::Exit(0), "{}", Problem::ChecksUnreadable),
            (Ended::Exit(0), "[1]", Problem::ChecksUnreadable),
            (Ended::Exit(0), "[{\"bucket\":", Problem::ChecksUnreadable),
            (Ended::Exit(1), "no checks reported", failed(1)),
            (Ended::Exit(1), "[{\"bucket\":", failed(1)),
            (Ended::Exit(2), &good, Problem::Cancelled),
            (Ended::Exit(4), &good, Problem::NotSignedIn),
            (Ended::Exit(5), &good, failed(5)),
            (Ended::Signal, &good, Problem::Failed(None)),
            (Ended::TimedOut, &good, Problem::TimedOut),
            (Ended::TooMuch, &good, Problem::TooMuch),
        ] {
            assert_eq!(read(ended, output), Err(why), "{ended:?} {output}");
        }
    }

    /// A check that is only listed later must not be missed for long.
    #[test]
    fn settled_checks() {
        let end = moment("2026-03-01T10:02:30Z").expect("a time");
        let calm = end + 5 * 60 * 1000;
        let pass = || one("build", "pass", json!({}));
        let at = |time: &str| one("late", "pass", json!({ "completedAt": time }));
        let settled = |list: &[Value], read_ms| all(list).are_settled(MergeState::Clean, read_ms);

        assert!(settled(&[pass()], calm));
        assert!(settled(&[pass()], i64::MAX));
        for early in [calm - 1, end, end - 1, 0, i64::MIN] {
            assert!(!settled(&[pass()], early), "{early}");
        }
        // The last one counts, wherever it is.
        let last = at("2026-03-01T10:02:31Z");
        for list in [[pass(), last.clone()], [last, pass()]] {
            assert!(!settled(&list, calm + 999));
            assert!(settled(&list, calm + 1000));
        }
        // Also when it is one of those that are only counted.
        let mut many = vec![pass(); Limits::CHECKS];
        many.push(at("2026-03-01T10:09:00Z"));
        assert!(!settled(&many, calm));
        // One without an end is not over, whatever it says.
        for none in ["0001-01-01T00:00:00Z", "", "soon"] {
            assert!(!settled(&[pass(), at(none)], i64::MAX), "{none}");
        }
        for (bucket, is) in [
            ("fail", true),
            ("cancel", true),
            ("skipping", true),
            ("odd", false),
            ("pending", false),
        ] {
            let it = one("it", bucket, json!({"completedAt": "2026-03-01T10:00:00Z"}));
            assert_eq!(settled(&[pass(), it], calm), is, "{bucket}");
        }
        assert!(!settled(&[], i64::MAX));
    }

    /// GitHub says that something is missing, and nothing in the list is it.
    #[test]
    fn merging_speaks_of_another_check() {
        let fine = all(&[
            one("build", "pass", json!({})),
            one("it", "skipping", json!({})),
        ]);
        let failed = all(&[
            one("build", "pass", json!({})),
            one("it", "fail", json!({})),
        ]);
        for (state, is) in [
            (MergeState::Clean, true),
            (MergeState::Hooks, true),
            (MergeState::Behind, true),
            (MergeState::Conflicts, true),
            (MergeState::Draft, true),
            (MergeState::Unstable, false),
            (MergeState::Blocked, false),
            (MergeState::Unknown, false),
        ] {
            assert_eq!(fine.are_settled(state, i64::MAX), is, "{state:?}");
            assert!(failed.are_settled(state, i64::MAX), "{state:?}");
        }
    }

    #[test]
    fn which_are_required() {
        let mut checks = all(&[
            one("build", "pass", json!({})),
            one("build", "pass", json!({"workflow": "Nightly"})),
            one("lint", "fail", json!({})),
        ]);
        let marks = |checks: &Checks| -> Vec<_> {
            let marks = checks.list.iter();
            marks.map(|it| (it.name.clone(), it.required)).collect()
        };
        let read = |ended, value: Value| read_required(ended, value.to_string().as_bytes());
        let some = json!([{"name": "build", "workflow": "CI"}]);
        for code in [0, 1, 8] {
            let names = read(Ended::Exit(code), some.clone()).expect("reads");
            checks.mark_required(Some(&names));
            let [lint, first, second] = marks(&checks).try_into().expect("three");
            assert_eq!(lint, ("lint".to_owned(), Required::No));
            assert_eq!(first, ("build".to_owned(), Required::Yes));
            assert_eq!(second, ("build".to_owned(), Required::No));
        }
        checks.mark_required(None);
        assert!(marks(&checks).iter().all(|it| it.1 == Required::Unknown));
        let none = read(Ended::Exit(0), json!([])).expect("none is");
        checks.mark_required(Some(&none));
        assert!(marks(&checks).iter().all(|it| it.1 == Required::No));

        for (ended, value) in [
            (Ended::Exit(1), json!([])),
            (Ended::Exit(1), json!("no required checks")),
            (Ended::Exit(0), json!([{"name": "build"}])),
            (Ended::Exit(0), json!([{"name": "build", "workflow": 1}])),
            (Ended::Exit(4), some.clone()),
            (Ended::TimedOut, some),
        ] {
            assert_eq!(read(ended, value), None, "{ended:?}");
        }
    }

    #[test]
    fn untrusted_text() {
        let hostile = format!("\u{202E}<img src=x>{}", "\n".repeat(10_000));
        let check = only(one(
            &hostile,
            "pass",
            json!({
                "workflow": hostile, "description": hostile,
                "link": "https://me:pw@github.com/x",
            }),
        ));
        assert_eq!(check.link, None);
        for (text, most) in [
            (&check.name, Limits::NAME),
            (&check.workflow, Limits::NAME),
            (&check.description, Limits::DESCRIPTION),
        ] {
            assert_eq!(text.chars().count(), most);
            assert!(text.starts_with("<U+202E><img src=x><U+000A>"), "{text}");
            assert!(!goober_text::has_hidden(text) && text.ends_with('\u{2026}'));
        }
    }
}
