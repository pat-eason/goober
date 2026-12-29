//! Reading the files of a folder, such as a workspace.
//!
//! What is in the folder can come from anybody: a repository that somebody
//! cloned, or an agent that works in it right now. So:
//!
//! - Nothing outside of the folder is ever read. A path is walked from the open
//!   folder one name at a time, no link is followed, and what is read is what
//!   was opened. A name that comes to mean something else in between changes
//!   nothing. See [`open`].
//! - Nothing is run, and no setting in the folder is looked at. What is in `.git`
//!   is not shown.
//! - Everything has a limit: how much of a file is read, how many names of a
//!   directory are kept, how many changes are remembered. See [`limits`].
//! - Nothing is written. `scripts/check-git-commands.sh` makes sure of that.
//! - An error is one of a fixed list, and never has a name in it. The text of a
//!   file, its name and its path are for whoever asked and for nobody else, so
//!   nothing here is logged.
//!
//! An agent gets less than the owner of the files: see [`Root::open_for_agents`]
//! and [`Root::search_for_agents`].
//!
//! The one thing outside of such a folder that is read is a skill of the user's
//! own, in the few places of the home folder that [`skills`] names.
//!
//! A hard link looks like any other file. Whoever can make one to a file outside
//! of the folder could read that file before.

mod agents;
mod error;
mod keys;
pub mod limits;
mod list;
pub mod open;
mod read;
mod search;
mod secrets;
pub mod skills;
mod stream;
#[cfg(test)]
mod testing;
mod there;
mod watch;

pub use agents::{AgentListing, AgentText, ForAgents};
pub use error::Refused;
pub use keys::{MASK, looks_like_key};
pub use list::{Entry, Kind, Listing};
pub use open::{Opened, Root};
pub use read::{Content, FileRead, LongLine, Text};
pub use search::{AgentFiles, Ended, Match, Most, NoQuery, Query, Searched};
pub use secrets::{kept_from_agents, may_hold_secrets};
pub use there::{Contents, There};
pub use watch::{Changes, Watch, sift};
