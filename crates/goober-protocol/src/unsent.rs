//! What the user is still writing and has given to nobody yet.
//!
//! The app has all of it. The engine keeps a copy, so that it is there again after
//! Goober was quit or has crashed, and knows nothing about what is in it.

use serde::{Deserialize, Serialize};
#[cfg(test)]
use ts_rs::TS;

/// The most that is kept.
pub struct UnsentLimits;

impl UnsentLimits {
    /// Characters of a name. They are letters, digits, dashes, dots and slashes.
    pub const NAME: usize = 200;
    /// Bytes of one text, as it stands in an answer, with its name.
    pub const TEXT: usize = 1024 * 1024;
    /// The same for all of them together, so that they go into one answer.
    pub const ALL: usize = 3 * 1024 * 1024;
}

/// The answer of `unsent.list`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(test, derive(TS), ts(export, export_to = "unsent.ts"))]
pub struct UnsentTexts {
    pub items: Vec<UnsentText>,
}

#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(test, derive(TS), ts(export, export_to = "unsent.ts"))]
pub struct UnsentText {
    /// The app's own name for it. It has the ids of what it is about.
    pub name: String,
    pub text: String,
}

// Without the text, which must not get into a log.
impl std::fmt::Debug for UnsentText {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let mut it = f.debug_struct("UnsentText");
        it.field("name", &self.name).finish_non_exhaustive()
    }
}

/// Parameters of `unsent.keep`.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
#[cfg_attr(test, derive(TS), ts(export, export_to = "unsent.ts"))]
pub struct KeepUnsent {
    pub name: String,
    /// Null when there is nothing any more.
    pub text: Option<String>,
}

impl std::fmt::Debug for KeepUnsent {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let mut it = f.debug_struct("KeepUnsent");
        it.field("name", &self.name).finish_non_exhaustive()
    }
}

/// The answer of `unsent.keep`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(test, derive(TS), ts(export, export_to = "unsent.ts"))]
pub struct UnsentKept {
    /// False when there was no room for it, by `UNSENT_LIMITS`. Then only the app has
    /// it, and what was kept with this name before is gone.
    pub kept: bool,
}
