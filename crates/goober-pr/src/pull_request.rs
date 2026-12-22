//! The pull requests of a branch, as `gh pr list` prints them.

use crate::Limits;
use crate::input::Number;
use crate::link::{Link, link};
use crate::problem::{Ended, Problem, objects, went_well};
use crate::summary::Counts;
use crate::text::short;
use crate::time::moment;
use crate::value::{Fields, text, yes};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PullRequest {
    pub number: Number,
    pub title: String,
    pub link: Option<Link>,
    pub state: State,
    /// None when nobody knows.
    pub draft: Option<bool>,
    /// The branch that it is for.
    pub base: String,
    /// The id of its newest commit. None when what came is no such id.
    pub head: Option<String>,
    pub mergeable: Mergeable,
    pub merge_state: MergeState,
    pub review: Review,
    pub(crate) updated_ms: i64,
    /// Whose repository its branch is in. None when that is gone.
    pub(crate) owner: Option<String>,
    /// That is another repository than the one it is for.
    pub(crate) from_a_fork: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum State {
    Open,
    Closed,
    Merged,
    Unknown,
}

/// Whether there are conflicts.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Mergeable {
    Yes,
    No,
    /// Also while GitHub has not found out.
    Unknown,
}

/// What GitHub says about merging as a whole.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MergeState {
    /// Nothing holds it.
    Clean,
    /// The same, with hooks that run at GitHub.
    Hooks,
    /// It could be merged, and some check has not passed.
    Unstable,
    Behind,
    Blocked,
    Conflicts,
    Draft,
    Unknown,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Review {
    Approved,
    ChangesRequested,
    Required,
    /// Nobody has decided, and nobody has to.
    None,
    Unknown,
}

/// What one look has found.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PullRequests {
    pub(crate) list: Vec<PullRequest>,
    /// `gh` listed as many as it was asked for, so there can be more.
    pub(crate) is_full: bool,
}

/// Read what `gh pr list` has printed. When it cannot be told which of them is
/// the user's, none is given: a wrong one would be worse.
pub fn read_pull_requests(ended: Ended, output: &[u8]) -> Result<PullRequests, Problem> {
    went_well(ended)?;
    let found = objects(ended, output).ok_or(Problem::Unreadable)?;
    let list: Option<Vec<_>> = found.iter().map(read).collect();
    let list = list.ok_or(Problem::Unreadable)?;
    Ok(PullRequests {
        is_full: list.len() >= Limits::PULL_REQUESTS,
        list,
    })
}

/// None when something is missing that says which pull request this is.
fn read(fields: &Fields) -> Option<PullRequest> {
    let number = Number::new(fields.get("number")?.as_u64()?).ok()?;
    let owner = match fields.get("headRepositoryOwner")? {
        serde_json::Value::Null => None,
        owner => Some(owner.get("login")?.as_str()?.to_owned()),
    };
    let head = text(fields, "headRefOid").filter(|it| is_id(it));
    Some(PullRequest {
        number,
        title: short(text(fields, "title").unwrap_or_default(), Limits::TITLE),
        link: text(fields, "url").and_then(link),
        state: match text(fields, "state")? {
            "OPEN" => State::Open,
            "CLOSED" => State::Closed,
            "MERGED" => State::Merged,
            _ => State::Unknown,
        },
        draft: yes(fields, "isDraft"),
        base: short(
            text(fields, "baseRefName").unwrap_or_default(),
            Limits::NAME,
        ),
        head: head.map(str::to_owned),
        mergeable: match text(fields, "mergeable") {
            Some("MERGEABLE") => Mergeable::Yes,
            Some("CONFLICTING") => Mergeable::No,
            _ => Mergeable::Unknown,
        },
        merge_state: match text(fields, "mergeStateStatus") {
            Some("CLEAN") => MergeState::Clean,
            Some("HAS_HOOKS") => MergeState::Hooks,
            Some("UNSTABLE") => MergeState::Unstable,
            Some("BEHIND") => MergeState::Behind,
            Some("BLOCKED") => MergeState::Blocked,
            Some("DIRTY") => MergeState::Conflicts,
            Some("DRAFT") => MergeState::Draft,
            _ => MergeState::Unknown,
        },
        review: match text(fields, "reviewDecision") {
            Some("APPROVED") => Review::Approved,
            Some("CHANGES_REQUESTED") => Review::ChangesRequested,
            Some("REVIEW_REQUIRED") => Review::Required,
            Some("") => Review::None,
            _ => Review::Unknown,
        },
        updated_ms: moment(text(fields, "updatedAt")?)?,
        owner,
        from_a_fork: yes(fields, "isCrossRepository")?,
    })
}

/// The whole id of a commit.
fn is_id(text: &str) -> bool {
    let is_hex = |it: u8| it.is_ascii_digit() || (b'a'..=b'f').contains(&it);
    matches!(text.len(), 40 | 64) && text.bytes().all(is_hex)
}

impl PullRequest {
    /// What else is known about merging it, in a word or two each. What Goober
    /// does not know is not in here, and no word says that it is ready.
    pub fn holds(&self) -> Vec<&'static str> {
        let mut words = Vec::new();
        if self.state != State::Open {
            return words;
        }
        if self.draft == Some(true) || self.merge_state == MergeState::Draft {
            words.push("Draft");
        }
        if self.mergeable == Mergeable::No || self.merge_state == MergeState::Conflicts {
            words.push("Has conflicts");
        }
        match self.review {
            Review::Required => words.push("Review required"),
            Review::ChangesRequested => words.push("Changes requested"),
            Review::Approved => words.push("Approved"),
            Review::None | Review::Unknown => {}
        }
        match self.merge_state {
            MergeState::Behind => words.push("Behind the base branch"),
            MergeState::Blocked => words.push("Merging is blocked"),
            _ => {}
        }
        words
    }

    /// Whether something about merging it is not known. That is also so when GitHub
    /// says that some check has not passed, and none of these is such a one.
    pub fn holds_unknown(&self, checks: Option<&Counts>) -> bool {
        let is_missing_one =
            self.merge_state == MergeState::Unstable && checks.is_some_and(Counts::are_all_good);
        self.state == State::Open
            && (self.draft.is_none()
                || self.mergeable == Mergeable::Unknown
                || self.merge_state == MergeState::Unknown
                || self.review == Review::Unknown
                || is_missing_one)
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use serde_json::{Value, json};

    use super::*;

    pub(crate) const HEAD: &str = "1234567890abcdef1234567890abcdef12345678";

    /// One of the account `acme`, with some fields changed.
    pub(crate) fn one(number: u32, change: Value) -> Value {
        let mut all = json!({
            "number": number,
            "title": "Sell more tea",
            "url": format!("https://github.com/acme/shop/pull/{number}"),
            "state": "OPEN",
            "isDraft": false,
            "isCrossRepository": false,
            "headRepositoryOwner": {"id": "O_1", "login": "acme"},
            "headRefOid": HEAD,
            "baseRefName": "main",
            "mergeable": "MERGEABLE",
            "mergeStateStatus": "CLEAN",
            "reviewDecision": "",
            "updatedAt": "2026-03-01T10:00:00Z",
        });
        for (name, value) in change.as_object().expect("an object") {
            all[name] = value.clone();
        }
        all
    }

    pub(crate) fn all(list: &[Value]) -> Result<PullRequests, Problem> {
        let text = Value::from(list.to_vec()).to_string();
        read_pull_requests(Ended::Exit(0), text.as_bytes())
    }

    fn only(change: Value) -> PullRequest {
        let mut found = all(&[one(41, change)]).expect("reads");
        found.list.pop().expect("one")
    }

    #[test]
    fn json_strict_pull_requests() {
        let found = only(json!({"more": {"x": [1]}}));
        assert_eq!(found.number.get(), 41);
        assert_eq!(found.title, "Sell more tea");
        assert_eq!(found.state, State::Open);
        assert_eq!(found.head.as_deref(), Some(HEAD));
        assert_eq!(found.link.expect("one").host, "github.com");

        // What says which pull request it is has to be there. Otherwise none of
        // them is given.
        for (field, wrong) in [
            ("number", json!("41")),
            ("number", json!(-1)),
            ("number", json!(0)),
            ("number", json!(1.5)),
            ("number", json!(5_000_000_000_u64)),
            ("state", json!(1)),
            ("isCrossRepository", json!("false")),
            ("headRepositoryOwner", json!("acme")),
            ("headRepositoryOwner", json!({"id": "x"})),
            ("updatedAt", json!("yesterday")),
            ("updatedAt", json!(1)),
        ] {
            let found = all(&[one(40, json!({})), one(41, json!({ field: wrong }))]);
            assert_eq!(found, Err(Problem::Unreadable), "{field}");
            let mut without = one(41, json!({}));
            without.as_object_mut().expect("an object").remove(field);
            assert_eq!(all(&[without]), Err(Problem::Unreadable), "{field}");
        }
        // All else is unknown.
        let odd = only(json!({
            "title": 1, "url": 2, "state": "LOCKED", "isDraft": "no", "headRefOid": "HEAD",
            "baseRefName": null, "mergeable": true, "mergeStateStatus": "READY",
            "reviewDecision": null,
        }));
        assert_eq!((odd.title.as_str(), odd.base.as_str()), ("", ""));
        assert_eq!((odd.link, odd.head, odd.draft), (None, None, None));
        assert_eq!(odd.state, State::Unknown);
        assert_eq!(odd.mergeable, Mergeable::Unknown);
        assert_eq!(odd.merge_state, MergeState::Unknown);
        assert_eq!(odd.review, Review::Unknown);

        for broken in [
            "",
            "{}",
            "null",
            "[",
            "[1]",
            "[null]",
            "[] []",
            "no pull requests",
        ] {
            let found = read_pull_requests(Ended::Exit(0), broken.as_bytes());
            assert_eq!(found, Err(Problem::Unreadable), "{broken:?}");
        }
        let deep = "[".repeat(100_000);
        let found = read_pull_requests(Ended::Exit(0), deep.as_bytes());
        assert_eq!(found, Err(Problem::Unreadable));
    }

    #[test]
    fn exit_codes_pull_requests() {
        let good = Value::from(vec![one(41, json!({}))]).to_string();
        let read = |ended, output: &str| read_pull_requests(ended, output.as_bytes());
        assert_eq!(read(Ended::Exit(0), &good).expect("reads").list.len(), 1);
        assert!(read(Ended::Exit(0), "[]").expect("none").list.is_empty());
        for (ended, output, why) in [
            // "There is none" never comes from a failure, and neither does one.
            (Ended::Exit(1), "[]", Problem::Failed(Some(1))),
            (Ended::Exit(1), "", Problem::Failed(Some(1))),
            (Ended::Exit(1), "oh no", Problem::Failed(Some(1))),
            (Ended::Exit(1), &good, Problem::Failed(Some(1))),
            (Ended::Exit(8), "[]", Problem::Failed(Some(8))),
            (Ended::Exit(8), &good, Problem::Failed(Some(8))),
            (Ended::Exit(2), &good, Problem::Cancelled),
            (Ended::Exit(4), &good, Problem::NotSignedIn),
            (Ended::Exit(3), &good, Problem::Failed(Some(3))),
            (Ended::Exit(127), &good, Problem::Failed(Some(127))),
            (Ended::Signal, &good, Problem::Failed(None)),
            (Ended::TimedOut, &good, Problem::TimedOut),
            (Ended::TooMuch, &good, Problem::TooMuch),
        ] {
            assert_eq!(read(ended, output), Err(why), "{ended:?}");
        }
        let message = Problem::Failed(Some(3)).message();
        assert!(message.contains("(exit code 3)"), "{message}");
        assert!(Problem::TooOld.message().contains("2.50.0"));
    }

    #[test]
    fn merge_holds() {
        let words = |change| only(change).holds();
        assert_eq!(words(json!({})), [""; 0]);
        for (field, value, word) in [
            ("isDraft", json!(true), "Draft"),
            ("mergeStateStatus", json!("DRAFT"), "Draft"),
            ("mergeable", json!("CONFLICTING"), "Has conflicts"),
            ("mergeStateStatus", json!("DIRTY"), "Has conflicts"),
            (
                "reviewDecision",
                json!("REVIEW_REQUIRED"),
                "Review required",
            ),
            (
                "reviewDecision",
                json!("CHANGES_REQUESTED"),
                "Changes requested",
            ),
            ("reviewDecision", json!("APPROVED"), "Approved"),
            (
                "mergeStateStatus",
                json!("BEHIND"),
                "Behind the base branch",
            ),
            ("mergeStateStatus", json!("BLOCKED"), "Merging is blocked"),
        ] {
            let found = only(json!({ field: value }));
            assert_eq!(found.holds(), [word], "{field}");
            assert!(!found.holds_unknown(None), "{field}");
        }
        assert_eq!(
            words(json!({
                "isDraft": true, "mergeable": "CONFLICTING", "mergeStateStatus": "DIRTY",
                "reviewDecision": "CHANGES_REQUESTED",
            })),
            ["Draft", "Has conflicts", "Changes requested"]
        );
        // Nothing is known, so nothing is said, least of all that it is ready.
        for field in ["isDraft", "mergeable", "mergeStateStatus", "reviewDecision"] {
            for odd in [json!("SOMETHING_NEW"), json!("UNKNOWN"), json!(null)] {
                let found = only(json!({ field: odd }));
                assert_eq!(found.holds(), [""; 0], "{field}");
                assert!(found.holds_unknown(None), "{field}");
            }
        }
        let merged = only(json!({"state": "MERGED", "isDraft": true, "mergeable": "UNKNOWN"}));
        assert!(merged.holds().is_empty() && !merged.holds_unknown(None));
    }

    /// GitHub says that some check has not passed. When all that are there have,
    /// there is one that Goober has not seen.
    #[test]
    fn unstable_beside_passed() {
        let good = Counts {
            pass: 2,
            skipping: 1,
            ..Counts::default()
        };
        let but = |change: fn(&mut Counts)| {
            let mut counts = good;
            change(&mut counts);
            counts
        };
        let unstable = only(json!({"mergeStateStatus": "UNSTABLE"}));
        assert!(unstable.holds_unknown(Some(&good)));
        assert!(unstable.holds_unknown(Some(&Counts::default())));
        assert!(!unstable.holds_unknown(None));
        for explained in [
            but(|it| it.fail = 1),
            but(|it| it.unknown = 1),
            but(|it| it.pending = 1),
            but(|it| it.cancel = 1),
        ] {
            assert!(!unstable.holds_unknown(Some(&explained)), "{explained:?}");
        }
        assert!(!only(json!({})).holds_unknown(Some(&good)));
        let merged = only(json!({"state": "MERGED", "mergeStateStatus": "UNSTABLE"}));
        assert!(!merged.holds_unknown(Some(&good)));
    }
}
