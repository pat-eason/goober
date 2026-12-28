//! Git repositories, the worktrees Goober makes from them, and the files it
//! copies into those.
//!
//! This code runs next to work that people have nowhere else. So:
//!
//! - It never changes a checkout it did not make: not its files, its index, its
//!   branch or its settings.
//! - It deletes nothing that somebody may have written. The exceptions are named
//!   in `scripts/check-git-commands.sh`: an empty directory and a half-written
//!   copy, both made by the same call a moment before, and an empty directory
//!   that an engine had just made for a worktree when it was stopped.
//! - A repository is untrusted. [`git`] says what is done about that.
//! - It uses no network, but for [`Git::fetch`], which the user asks for.
//! - It starts no process itself. Whoever uses it brings a [`Runner`], and so
//!   decides how programs are started and stopped.
//! - Names, paths and what git prints are somebody's content. An error is a
//!   code and a sentence from this source, and never has any of them in it. What
//!   git printed about a worktree it could not make is beside the error, in
//!   [`Failure::said`].

mod ancestor;
pub mod changes;
mod checkout;
mod copy;
pub mod diff;
mod error;
mod fetch;
mod filters;
pub mod git;
pub mod head;
mod ignored;
mod leave;
mod linked;
mod locks;
mod look;
mod marks;
mod names;
mod place;
mod pull;
mod record;
mod recover;
pub mod report;
mod repository;
mod runner;
#[cfg(test)]
mod testing;
mod worktree;

pub use changes::{Changed, Changes, Compare};
pub use checkout::Checkout;
pub use copy::{BadFile, CopyLimits, check_path as check_copy_path, check_sources, copy_files};
pub use diff::{Diff, Wanted};
pub use error::Refused;
pub use fetch::{Address, Fetched, IsMeant};
pub use git::{Git, GitLimits};
pub use leave::{Cleared, Rescued, has_record};
pub use linked::{Linked, Loose, Seen, look_at};
pub use locks::Locks;
pub use marks::{Mark, Marks};
pub use names::{BRANCH_BYTES, check_branch_name, check_ref_name, folder_name};
pub use place::{Place, open_stored, real_path};
pub use pull::{PullLink, host_of};
pub use record::{Record, find_record};
pub use recover::put_back;
pub use report::{Head, Report};
pub use repository::{Base, Existing, ORIGINS_OWN, Refs, Repository};
pub use runner::{End, Finished, Job, NotStarted, Pending, Runner};
pub use worktree::{Failure, Left, Made, NewWorktree, Start};
