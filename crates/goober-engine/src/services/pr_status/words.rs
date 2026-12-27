//! What the app and the assistant are told.

use goober_pr::{
    Bucket, Check, Checks, Counts, Link, MergeState, Mergeable, Problem, Repo, Required, Review,
    State, summary,
};
use goober_protocol::pr_status::{
    PrAsked, PrBucket, PrCheck, PrChecks, PrCommit, PrCounts, PrFreshness, PrLink, PrMergeState,
    PrMergeable, PrProblem, PrRead, PrRequired, PrReview, PrState, PrStatus, PrWords, PullRequest,
};
use goober_store::Id;
use goober_worktree::head::Standing;

use super::{Asked, Good, NotAsked, OfChecks};

/// What was read longer ago than this may not look like the state of things.
const OLD: i64 = 10 * MINUTE;
/// Clocks are put right by a little all the time. By more than this, and nobody
/// knows how old anything is.
const BACK: i64 = MINUTE;
const MINUTE: i64 = 60_000;

pub(super) fn asked(folder: &Id, asked: &Asked) -> PrAsked {
    PrAsked {
        folder_id: folder.to_string(),
        owner: asked.repo.owner().to_owned(),
        name: asked.repo.name().to_owned(),
        branch: asked.branch.as_str().to_owned(),
    }
}

/// What to say before the user turns it on.
pub(super) fn notice(asks: &[PrAsked]) -> String {
    let about = |it: &PrAsked| format!("{}/{} and the branch {}", it.owner, it.name, it.branch);
    let mut all: Vec<String> = Vec::new();
    for one in asks.iter().map(about) {
        // Two folders can have the same branch.
        if !all.contains(&one) {
            all.push(one);
        }
    }
    let about = match all.as_slice() {
        [] => "the repository and the branch in the folder".to_owned(),
        [one] => one.clone(),
        [some @ .., last] => format!("{}, and about {last}", some.join(", about ")),
    };
    format!(
        "To show the pull request and its checks, Goober asks GitHub, through your own gh \
         program, about {about}. Nothing else is sent, and Goober never sees your GitHub sign-in. \
         This also goes for branches and folders that you add later."
    )
}

pub(super) fn problem(why: NotAsked, asked: Option<PrAsked>) -> PrStatus {
    let problem = match why {
        NotAsked::Problem(why) => of(why),
        NotAsked::Refused(why) => PrProblem {
            code: why.code.to_owned(),
            message: why.message.to_owned(),
        },
    };
    PrStatus::Problem { problem, asked }
}

fn of(why: Problem) -> PrProblem {
    PrProblem {
        code: why.code().to_owned(),
        message: why.message(),
    }
}

/// What was read, and how far it can be trusted now.
pub(super) fn read(
    asked: PrAsked,
    repo: &Repo,
    good: Good,
    problem: Option<Problem>,
    standing: Option<Standing>,
    now: i64,
) -> PrStatus {
    let Good {
        found,
        read_at,
        checks,
    } = good;
    let state = found.shown.as_ref().map(|it| it.state);
    // What is over does not wait for a commit, and where there is none there is
    // nothing to compare. One whose state is unknown can be open.
    let is_over = matches!(state, None | Some(State::Closed | State::Merged));
    let commit = match standing {
        Some(Standing::Same) => PrCommit::Same,
        Some(Standing::Ahead) => PrCommit::Ahead,
        Some(Standing::Apart) => PrCommit::Other,
        Some(Standing::Missing) => PrCommit::Missing,
        None => PrCommit::Unknown,
    };
    let checks_read_at = checks.as_ref().and_then(|it| it.good.as_ref());
    let checks_read_at = checks_read_at.map(|(_, at)| *at);
    let checks_problem = checks.as_ref().and_then(|it| it.problem);
    let is_old = is_old(read_at, now) || checks_read_at.is_some_and(|it| is_old(it, now));
    let is_from_before =
        problem.is_some() || (checks_problem.is_some() && checks_read_at.is_some());
    let is_about_this = commit == PrCommit::Same || is_over;
    let counts = checks.as_ref().and_then(|it| it.good.as_ref());
    let counts = counts.map(|(checks, _)| checks.counts);
    let freshness = PrFreshness {
        is_current: is_about_this && !is_old && !is_from_before && checks_problem.is_none(),
        commit,
        note: (!is_over)
            .then(|| note(commit, checks_read_at.is_some()))
            .flatten()
            .map(str::to_owned),
        read_at,
        is_old,
        is_from_before,
    };
    PrStatus::Read(Box::new(PrRead {
        asked,
        summary: line(state, checks.as_ref()),
        freshness,
        notes: found.sentences(repo),
        other_open: found.other_open.clone(),
        pull_request: found.shown.map(|it| pull_request(it, counts.as_ref())),
        checks: checks.and_then(|it| it.good).map(of_checks),
        checks_problem: checks_problem.map(of),
        problem: problem.map(of),
    }))
}

/// The same without what people wrote at GitHub.
pub(super) fn without_texts(mut read: Box<PrRead>) -> Box<PrRead> {
    read.notes.clear();
    if let Some(it) = &mut read.pull_request {
        it.title.clear();
        it.base.clear();
        it.link = None;
    }
    if let Some(it) = &mut read.checks {
        it.list.clear();
        it.more = None;
    }
    read
}

fn is_old(read_at: i64, now: i64) -> bool {
    let age = now.saturating_sub(read_at);
    !(-BACK..=OLD).contains(&age)
}

fn line(state: Option<State>, checks: Option<&OfChecks>) -> String {
    let said = match state {
        None => "No pull request for this branch",
        Some(State::Merged) => "Merged",
        Some(State::Closed) => "Closed",
        Some(State::Unknown) => "The state of the pull request is unknown",
        Some(State::Open) => match checks.and_then(|it| it.good.as_ref()) {
            Some((checks, _)) => return summary(&checks.counts),
            None => "Checks are unreadable",
        },
    };
    said.to_owned()
}

/// What to say when the pull request is not about the commit in the folder.
fn note(commit: PrCommit, has_checks: bool) -> Option<&'static str> {
    Some(match (commit, has_checks) {
        (PrCommit::Same, _) => return None,
        (PrCommit::Ahead, true) => {
            "Your folder has commits that are not on GitHub yet. These checks are for an earlier \
             commit."
        }
        (PrCommit::Ahead, false) => "Your folder has commits that are not on GitHub yet.",
        (PrCommit::Missing, true) => "The checks are for a commit that this folder does not have.",
        (PrCommit::Missing, false) => {
            "The pull request has a commit that this folder does not have."
        }
        (PrCommit::Other, true) => "The checks are for another commit than the one in this folder.",
        (PrCommit::Other, false) => {
            "The pull request is at another commit than the one in this folder."
        }
        (PrCommit::Unknown, true) => "Goober cannot tell which commit the checks are for.",
        (PrCommit::Unknown, false) => "Goober cannot tell which commit the pull request is at.",
    })
}

fn pull_request(it: goober_pr::PullRequest, checks: Option<&Counts>) -> PullRequest {
    PullRequest {
        number: it.number.get(),
        holds: it.holds().into_iter().map(str::to_owned).collect(),
        holds_unknown: it.holds_unknown(checks),
        title: it.title,
        link: it.link.map(link),
        state: match it.state {
            State::Open => PrState::Open,
            State::Closed => PrState::Closed,
            State::Merged => PrState::Merged,
            State::Unknown => PrState::Unknown,
        },
        draft: it.draft,
        base: it.base,
        head: it.head,
        mergeable: match it.mergeable {
            Mergeable::Yes => PrMergeable::Yes,
            Mergeable::No => PrMergeable::No,
            Mergeable::Unknown => PrMergeable::Unknown,
        },
        merge_state: match it.merge_state {
            MergeState::Clean => PrMergeState::Clean,
            MergeState::Hooks => PrMergeState::Hooks,
            MergeState::Unstable => PrMergeState::Unstable,
            MergeState::Behind => PrMergeState::Behind,
            MergeState::Blocked => PrMergeState::Blocked,
            MergeState::Conflicts => PrMergeState::Conflicts,
            MergeState::Draft => PrMergeState::Draft,
            MergeState::Unknown => PrMergeState::Unknown,
        },
        review: match it.review {
            Review::Approved => PrReview::Approved,
            Review::ChangesRequested => PrReview::ChangesRequested,
            Review::Required => PrReview::Required,
            Review::None => PrReview::None,
            Review::Unknown => PrReview::Unknown,
        },
    }
}

fn link(it: Link) -> PrLink {
    PrLink {
        address: it.address,
        host: it.host,
    }
}

fn of_checks((checks, read_at): (Checks, i64)) -> PrChecks {
    PrChecks {
        more: checks.and_more(),
        counts: counts(&checks.counts),
        list: checks.list.into_iter().map(check).collect(),
        read_at,
    }
}

fn counts(it: &Counts) -> PrCounts {
    PrCounts {
        fail: it.fail,
        unknown: it.unknown,
        pending: it.pending,
        cancel: it.cancel,
        pass: it.pass,
        skipping: it.skipping,
    }
}

fn check(it: Check) -> PrCheck {
    PrCheck {
        duration_ms: it.duration_ms(),
        bucket: match it.bucket {
            Bucket::Fail => PrBucket::Fail,
            Bucket::Unknown => PrBucket::Unknown,
            Bucket::Pending => PrBucket::Pending,
            Bucket::Cancel => PrBucket::Cancel,
            Bucket::Pass => PrBucket::Pass,
            Bucket::Skipping => PrBucket::Skipping,
        },
        name: it.name,
        workflow: it.workflow,
        description: it.description,
        started_at: it.started_ms,
        completed_at: it.completed_ms,
        required: match it.required {
            Required::Yes => PrRequired::Yes,
            Required::No => PrRequired::No,
            Required::Unknown => PrRequired::Unknown,
        },
        link: it.link.map(link),
    }
}

/// Said beside "All 3 checks passed", so that nobody takes that for ready.
const MORE_HOLDS: &str = "GitHub did not say everything that can be in the way of a merge.";

/// The same without anything that somebody else wrote: no name, no title, no
/// branch, no link and no number of a pull request.
pub(super) fn for_assistant(status: PrStatus, now: i64) -> PrWords {
    let only = |words: String| PrWords {
        words: vec![words],
        is_current: false,
        counts: None,
    };
    match status {
        PrStatus::Off { .. } => only(
            "The pull request status is turned off for this project. Only the user can turn it on."
                .to_owned(),
        ),
        PrStatus::Problem { problem, .. } => only(problem.message),
        PrStatus::NotRead { .. } => {
            only("Goober has not looked for a pull request of this branch yet.".to_owned())
        }
        PrStatus::Read(read) => {
            let PrRead {
                summary,
                freshness,
                pull_request,
                checks,
                checks_problem,
                problem,
                ..
            } = *read;
            let mut words = vec![summary];
            if let Some(it) = pull_request {
                words.extend(it.holds);
                words.extend(it.holds_unknown.then(|| MORE_HOLDS.to_owned()));
            }
            words.extend(freshness.note);
            let oldest = checks
                .as_ref()
                .map_or(freshness.read_at, |it| it.read_at.min(freshness.read_at));
            words.push(match now.saturating_sub(oldest) / MINUTE {
                ..0 => "Nobody knows how long ago this was read.".to_owned(),
                0 => "Read less than a minute ago.".to_owned(),
                1 => "Read 1 minute ago.".to_owned(),
                minutes => format!("Read {minutes} minutes ago."),
            });
            if let Some(why) = problem.or(checks_problem) {
                words.push(format!("The last look did not work. {}", why.message));
            }
            PrWords {
                words,
                is_current: freshness.is_current,
                counts: checks.map(|it| it.counts),
            }
        }
    }
}
