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
    /// Other users of this Mac own the one that is there, or can change it.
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
                 it. Install one of your own."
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
            Self::Cancelled => "gh was canceled before it had an answer.",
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

/// Go by how it ended. When it did not go well, nothing that it printed is read.
pub(crate) fn went_well(ended: Ended) -> Result<(), Problem> {
    Err(match ended {
        Ended::Exit(0) => return Ok(()),
        Ended::Exit(2) => Problem::Cancelled,
        Ended::Exit(4) => Problem::NotSignedIn,
        Ended::Exit(code) => Problem::Failed(Some(code)),
        Ended::Signal => Problem::Failed(None),
        Ended::TimedOut => Problem::TimedOut,
        Ended::TooMuch => Problem::TooMuch,
    })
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
