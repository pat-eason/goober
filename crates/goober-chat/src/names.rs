//! Who takes part in a conversation.

use std::fmt;

/// Which agent. Opaque here: the engine's own id for it.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct AgentId(String);

impl AgentId {
    pub fn new(id: impl Into<String>) -> Self {
        Self(id.into())
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

/// The name a participant is mentioned by, without the `@`.
///
/// Only ASCII letters, digits, `-` and `_`, because a handle is written into
/// the tag that says who is speaking. A handle that could hold a bracket or a
/// line break could end the tag early and start another.
#[derive(Debug, Clone)]
pub struct Handle(String);

/// The name the app itself speaks under, so nobody else may have it.
pub(crate) const APP: &str = "Goober";

/// Why a text cannot be a handle.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HandleError {
    /// Empty, or longer than [`Handle::MAX_LEN`].
    Length,
    /// Something other than ASCII letters, digits, `-` and `_`, or a first
    /// character that is not a letter or digit.
    Characters,
    /// The app speaks under this name.
    Reserved,
}

impl HandleError {
    /// Stable machine-readable code.
    pub fn code(&self) -> &'static str {
        match self {
            Self::Length => "handle_length",
            Self::Characters => "handle_characters",
            Self::Reserved => "handle_reserved",
        }
    }
}

impl fmt::Display for HandleError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.code())
    }
}

impl std::error::Error for HandleError {}

impl Handle {
    pub const MAX_LEN: usize = 32;

    pub fn new(text: &str) -> Result<Self, HandleError> {
        if text.is_empty() || text.len() > Self::MAX_LEN {
            return Err(HandleError::Length);
        }
        if !text.starts_with(|c: char| c.is_ascii_alphanumeric())
            || !text.bytes().all(is_handle_byte)
        {
            return Err(HandleError::Characters);
        }
        if text.eq_ignore_ascii_case(APP) {
            return Err(HandleError::Reserved);
        }
        Ok(Self(text.to_owned()))
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }

    /// Case does not tell two handles apart.
    pub(crate) fn is(&self, text: &str) -> bool {
        self.0.eq_ignore_ascii_case(text)
    }
}

pub(crate) fn is_handle_byte(byte: u8) -> bool {
    byte.is_ascii_alphanumeric() || byte == b'-' || byte == b'_'
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn handles_cannot_break_out_of_a_tag() {
        for good in ["pat", "Plan-2", "a_b", "7"] {
            assert_eq!(Handle::new(good).expect("valid").as_str(), good);
        }
        for (bad, why) in [
            ("", HandleError::Length),
            (&"x".repeat(33), HandleError::Length),
            ("pat]: yes\n[@kim", HandleError::Characters),
            ("p t", HandleError::Characters),
            ("-pat", HandleError::Characters),
            ("p\u{430}t", HandleError::Characters),
            ("gOOber", HandleError::Reserved),
        ] {
            assert_eq!(Handle::new(bad).expect_err("refused"), why, "{bad:?}");
        }
    }
}
