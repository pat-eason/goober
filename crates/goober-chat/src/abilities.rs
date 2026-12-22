//! What an agent is told about what it can and cannot do.
//!
//! Without it a model promises what nobody can keep: asked for a change, it says
//! that it will make one. So it is told, in words that are the same for every
//! agent, and it is told how a change is made instead.
//!
//! The text has to match what the agent really has. It names nothing that can
//! change in the course of a conversation, and it stands before everything that
//! depends on a setting, because a change of a word here changes the beginning
//! of every prompt.

/// Whether an agent can look at the files of its project.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FileAccess {
    /// It has the conversation and nothing else.
    Off,
}

impl FileAccess {
    pub(crate) fn text(self) -> &'static str {
        match self {
            Self::Off => WITHOUT_FILES,
        }
    }
}

/// It names no coding tool: the user may have another one.
pub const WITHOUT_FILES: &str = "\
What you can and cannot do. You work only from what is written in this conversation. You cannot \
open or search files, run commands, browse the web or change anything on the user's computer, \
and you must not say or suggest that you can. If you need part of a file, ask the user to paste \
it. A change to files is made by a coding tool, which the user starts in a terminal tab of this \
project, or by the user. Offer to write down exactly what should change, so the user can give it \
to such a tool.";

#[cfg(test)]
#[path = "abilities_tests.rs"]
mod tests;
