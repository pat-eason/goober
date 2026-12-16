//! Why a command was not carried out.

use std::{error, fmt};

use goober_protocol::message::{ErrorBody, ErrorCode};
use goober_store::StoreError;

/// Nothing a failed command did is kept.
#[derive(Debug)]
pub enum WorkspaceError {
    /// It cannot be done as asked. For the client to see, so it names fields
    /// and never repeats what is in them.
    Refused(ErrorBody),
    /// A fault in the engine.
    Store(StoreError),
}

impl WorkspaceError {
    /// `message` is for people. Never put a name, a path or any other text of
    /// the user's into it.
    pub fn refused(code: &'static str, message: impl Into<String>) -> Self {
        Self::Refused(ErrorBody::new(code, message))
    }

    /// Stable machine-readable code.
    pub fn code(&self) -> &str {
        match self {
            Self::Refused(body) => &body.code,
            Self::Store(err) => err.code(),
        }
    }
}

impl fmt::Display for WorkspaceError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Refused(body) => body.fmt(f),
            Self::Store(err) => err.fmt(f),
        }
    }
}

impl error::Error for WorkspaceError {}

impl From<StoreError> for WorkspaceError {
    fn from(err: StoreError) -> Self {
        Self::Store(err)
    }
}

impl From<WorkspaceError> for ErrorBody {
    fn from(err: WorkspaceError) -> Self {
        match err {
            WorkspaceError::Refused(body) => body,
            WorkspaceError::Store(err) => {
                // Errors of the store carry no values from the database.
                tracing::error!(%err, "a command failed");
                Self::new(
                    ErrorCode::Internal,
                    "the engine failed to handle this; its log says more",
                )
            }
        }
    }
}

/// There is no such agent, channel and so on. An id that is not even an id is
/// answered in the same way.
pub(super) fn not_found(what: &'static str) -> WorkspaceError {
    let code = match what {
        "agent" => "agent_not_found",
        "channel" => "channel_not_found",
        "project" => "project_not_found",
        _ => "session_not_found",
    };
    WorkspaceError::refused(code, format!("there is no such {what}"))
}
