//! The most there can be of something. Lengths are in characters.

pub const TITLE: usize = 200;
pub const DETAILS: usize = 2_000;
pub const DONE_WHEN: usize = 1_000;

/// Tasks of a project that are still to be done.
pub const LIVE: usize = 60;

/// Suggestions that are taken out of one message, or one check.
pub const PER_MESSAGE: usize = 10;
/// Suggestions of a project that wait for the user.
pub const WAITING: usize = 30;
/// The same from one agent, so that no agent can take up all of that.
pub const WAITING_PER_AGENT: usize = 10;
