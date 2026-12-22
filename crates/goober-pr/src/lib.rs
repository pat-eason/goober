//! What Goober asks `gh` about the pull request of a branch, and what it makes of
//! the answers.
//!
//! This crate starts nothing, opens nothing and reaches no network. It has the
//! rules, and whoever starts the program has none:
//!
//! - [`Args`] are the only arguments that `gh` ever gets. There are four lists,
//!   all of them read, and nothing outside of this crate can make another one.
//! - [`Repo`], [`Branch`] and [`Number`] are the only values that go into them.
//!   Each is checked when it is made, and none can be read as an option.
//! - What comes back is read strictly. What cannot be read is unknown, and
//!   unknown never counts as passed or as ready.
//! - Titles, names, descriptions and links are what other people wrote. They are
//!   cut, and what hides in them is written out. They are for showing only.

mod args;
mod checks;
mod choose;
mod input;
mod link;
mod problem;
mod pull_request;
mod remote;
mod summary;
mod text;
mod time;
mod value;
mod version;

pub use args::Args;
pub use checks::{Bucket, Check, Checks, Required, RequiredNames, read_checks, read_required};
pub use choose::{Found, choose};
pub use input::{Branch, InputRefused, Number, Repo};
pub use link::{Link, link};
pub use problem::{Ended, Problem};
pub use pull_request::{
    MergeState, Mergeable, PullRequest, PullRequests, Review, State, read_pull_requests,
};
pub use remote::{Remote, remote};
pub use summary::{Counts, summary};
pub use version::{OLDEST, Version};

/// How much of an answer is kept.
pub struct Limits;

impl Limits {
    /// Pull requests that `gh` is asked for. When it lists as many, there can be
    /// more.
    pub const PULL_REQUESTS: usize = 20;
    /// Checks that are listed. The others are counted.
    pub const CHECKS: usize = 200;
    /// Characters of a title.
    pub const TITLE: usize = 300;
    /// Characters of the name of a check, of a workflow or of a branch.
    pub const NAME: usize = 200;
    /// Characters of what a check says about itself.
    pub const DESCRIPTION: usize = 500;
    /// Characters of a link. A longer one is left out, because half a link leads
    /// somewhere else.
    pub const LINK: usize = 2_000;
}
