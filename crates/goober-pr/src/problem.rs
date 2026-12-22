//! Why there is no answer from `gh`.
//!
//! What it prints for people is never read: it can name accounts and addresses,
//! and its wording changes. So all that is known is how it ended.

use serde_json::Value;

use crate::version::OLDEST;

/// How a run of `gh` ended.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Ended {
    /// With this code.
    Exit(i32),
    /// Something ended it from outside.
    Signal,
    /// It took too long and was stopped.
    TimedOut,
    /// It printed more than is read and was stopped.
    TooMuch,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Problem {
    /// There is no `gh`.
    NotFound,
    /// Other users of this Mac can change the one that is there.
    NotSafe,
    /// It does not say which version it is.
    NoVersion,
    TooOld,
    NotSignedIn,
    Cancelled,
    TimedOut,
    TooMuch,
    /// With its exit code, if it has one.
    Failed(Option<i32>),
    /// The answer about pull requests is not what it should be.
    Unreadable,
    /// The answer about checks is missing, or not what it should be.
    ChecksUnreadable,
    /// There are so many pull requests for the branch that the one of the user
    /// may not be among those that were read.
    TooMany,
    /// A value that Goober does not pass on.
    InputRefused,
    NotGitHub,
    NoRemote,
    NoBranch,
}

impl Problem {
    /// Stable machine-readable code.
    pub fn code(self) -> &'static str {
        match self {
            Self::NotFound => "gh_not_found",
            Self::NotSafe => "gh_not_safe",
            Self::NoVersion => "gh_no_version",
            Self::TooOld => "gh_too_old",
            Self::NotSignedIn => "gh_not_signed_in",
            Self::Cancelled => "gh_cancelled",
            Self::TimedOut => "gh_timeout",
            Self::TooMuch => "gh_output_too_large",
            Self::Failed(_) => "gh_failed",
            Self::Unreadable => "pr_unreadable",
            Self::ChecksUnreadable => "checks_unreadable",
            Self::TooMany => "pr_too_many",
            Self::InputRefused => "pr_input_refused",
            Self::NotGitHub => "remote_not_github",
            Self::NoRemote => "no_remote",
            Self::NoBranch => "no_branch",
        }
    }

    /// For people. Never has anything in it that somebody else wrote.
    pub fn message(self) -> String {
        let said = match self {
            Self::NotFound => {
                "Goober did not find gh, the command line program of GitHub. Install it, and sign \
                 in with \"gh auth login\" in a terminal."
            }
            Self::NotSafe => {
                "Other users of this Mac can change the gh that is there, so Goober does not start \
                 it."
            }
            Self::NoVersion => {
                "The gh on this Mac does not say which version it is, so Goober does not use it."
            }
            Self::TooOld => {
                return format!(
                    "This gh is too old for Goober, which needs {OLDEST} or newer. Update it."
                );
            }
            Self::NotSignedIn => {
                "gh is not signed in to GitHub. Run \"gh auth login\" in a terminal. A token that \
                 only a file of your shell sets does not count."
            }
            Self::Cancelled => "gh was cancelled before it had an answer.",
            Self::TimedOut => "gh took too long and was stopped.",
            Self::TooMuch => "gh printed more than Goober reads, so none of it was used.",
            Self::Failed(code) => {
                let code = code.map_or_else(String::new, |it| format!(" (exit code {it})"));
                return format!(
                    "gh did not get an answer{code}. Your network, GitHub, or your access to this \
                     repository can be the reason."
                );
            }
            Self::Unreadable => "Goober could not read what gh answered.",
            Self::ChecksUnreadable => {
                "Goober could not read the checks. gh also ends like this when there are none yet."
            }
            Self::TooMany => {
                "There are more pull requests for a branch of this name than Goober reads, so it \
                 cannot say whether one of them is yours."
            }
            Self::InputRefused => {
                "The name of this repository or branch has characters that Goober does not pass \
                 on, so it asked nothing."
            }
            Self::NotGitHub => "Version one looks only at github.com.",
            Self::NoRemote => {
                "This repository has no remote, so there is nowhere to look for a pull request."
            }
            Self::NoBranch => "This folder is on no branch, so it has no pull request.",
        };
        said.to_owned()
    }
}

/// What to do with what was printed.
pub(crate) enum Printed<'a> {
    /// Read it. If that does not work, this is why there is no answer.
    Read(&'a [u8], Problem),
    /// There is nothing to read.
    Nothing(Problem),
}

/// Go by how it ended. `unreadable` is for an answer that should be there.
pub(crate) fn printed(ended: Ended, output: &[u8], unreadable: Problem) -> Printed<'_> {
    match ended {
        // For `gh pr checks`, 8 says that some have not ended.
        Ended::Exit(0 | 8) => Printed::Read(output, unreadable),
        // "Failure for any reason", which can be a check that has failed.
        Ended::Exit(1) => Printed::Read(output, Problem::Failed(Some(1))),
        Ended::Exit(2) => Printed::Nothing(Problem::Cancelled),
        Ended::Exit(4) => Printed::Nothing(Problem::NotSignedIn),
        Ended::Exit(code) => Printed::Nothing(Problem::Failed(Some(code))),
        Ended::Signal => Printed::Nothing(Problem::Failed(None)),
        Ended::TimedOut => Printed::Nothing(Problem::TimedOut),
        Ended::TooMuch => Printed::Nothing(Problem::TooMuch),
    }
}

/// A list of objects. An empty one only counts when `gh` says that all went well:
/// "there is none" must not come from a failure.
pub(crate) fn objects(ended: Ended, output: &[u8]) -> Option<Vec<serde_json::Map<String, Value>>> {
    let list: Vec<Value> = serde_json::from_slice(output).ok()?;
    if list.is_empty() && ended != Ended::Exit(0) {
        return None;
    }
    let objects = list.into_iter().map(|it| match it {
        Value::Object(fields) => Some(fields),
        _ => None,
    });
    objects.collect()
}
