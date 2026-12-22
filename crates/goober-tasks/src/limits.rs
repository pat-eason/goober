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

pub const QUESTION: usize = 200;
pub const ANSWER: usize = 200;
/// Why somebody would take one of the answers.
pub const WHY: usize = 300;

/// Answers to one question. There are at least two.
pub const ANSWERS: usize = 4;

/// Decisions of a project that wait for the user.
pub const OPEN: usize = 5;
/// The same from one agent.
pub const OPEN_PER_AGENT: usize = 2;
/// What one agent can bring up in a project before the user writes something
/// there. Without this it could go on as fast as the user answers.
pub const RAISED_IN_A_ROW: usize = 5;

/// Decisions that were made and that one build is given, the newest first.
pub const DECIDED_FOR_BUILD: usize = 40;
