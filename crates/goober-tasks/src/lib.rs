//! Reading suggestions of tasks, and questions for the user, out of what an
//! agent wrote.
//!
//! All of it is text that somebody else may have had a hand in. So there is one
//! form for each, [`block`] and [`decisions`] take nothing that is not in it, and
//! nothing is ever repaired or cut: half of a task can say the opposite of the
//! whole.
//!
//! [`envelope`] goes the other way: it makes the text for a coding tool out of
//! the tasks that the user has confirmed and what they have decided.
//!
//! What comes out is data. Nothing in here adds a task or decides anything, and
//! nothing can: that takes a click of the user's, which is the engine's business.

pub mod block;
pub mod check;
pub mod decisions;
pub mod envelope;
pub mod limits;

use goober_text::alike;

/// What a task says.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Text {
    /// One line.
    pub title: String,
    pub details: Option<String>,
    /// How to tell that it is done.
    pub done_when: Option<String>,
}

impl Text {
    /// The same for two tasks that say the same to a person: without capitals,
    /// spaces and which of two letters that look alike was used.
    pub fn key(&self) -> String {
        key(
            &self.title,
            self.details.as_deref(),
            self.done_when.as_deref(),
        )
    }
}

/// See [`Text::key`].
pub fn key(title: &str, details: Option<&str>, done_when: Option<&str>) -> String {
    let parts = [
        title,
        details.unwrap_or_default(),
        done_when.unwrap_or_default(),
    ];
    // No part can have one of these in it.
    parts.map(alike::looks).join("\n")
}
