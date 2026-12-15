//! Typed errors.
//!
//! An error can end up in a log, so none of them carries a value from the
//! database. SQLite's own messages are passed on only where they name columns
//! and not data.

use std::{error, fmt, io};

use rusqlite::ErrorCode;

/// Why a store operation failed.
#[derive(Debug)]
pub enum StoreError {
    /// The data directory may not be used (see `goober-paths`).
    DataDir(goober_paths::PathsError),
    /// The database was written by a newer Goober. It was not touched.
    NewerDatabase { found: i64, supported: i64 },
    /// The file is not a Goober database.
    NotGoober,
    /// The database is damaged.
    Corrupt,
    /// A migration did not apply. The database is as it was before.
    Migration { version: i64, why: String },
    /// A connection did not accept a setting that the store depends on.
    Setting(&'static str),
    /// The store has been closed.
    Closed,
    /// A write was started from inside another write.
    Nested,
    /// The command panicked. Nothing it did was kept.
    Panicked,
    /// No reader became free in time.
    ReadersBusy,
    /// The read took too long and was ended so that the log could be cleaned.
    ReadExpired,
    /// The event or the rows it describes break a rule of the store.
    Invalid(String),
    /// A constraint of the schema refused the change.
    Constraint(String),
    /// Any other database error.
    Sqlite { code: i32, what: String },
    /// A file could not be read or written.
    Io(io::Error),
}

impl StoreError {
    /// Stable machine-readable code.
    pub fn code(&self) -> &'static str {
        match self {
            Self::DataDir(err) => err.code(),
            Self::NewerDatabase { .. } => "newer_database",
            Self::NotGoober => "not_a_goober_database",
            Self::Corrupt => "database_corrupt",
            Self::Migration { .. } => "migration_failed",
            Self::Setting(_) => "setting_refused",
            Self::Closed => "store_closed",
            Self::Nested => "nested_write",
            Self::Panicked => "command_panicked",
            Self::ReadersBusy => "readers_busy",
            Self::ReadExpired => "read_expired",
            Self::Invalid(_) => "invalid_event",
            Self::Constraint(_) => "constraint",
            Self::Sqlite { .. } => "database",
            Self::Io(_) => "io",
        }
    }

    pub(crate) fn invalid(why: impl Into<String>) -> Self {
        Self::Invalid(why.into())
    }
}

impl fmt::Display for StoreError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}: ", self.code())?;
        match self {
            Self::DataDir(err) => err.fmt(f),
            Self::NewerDatabase { found, supported } => write!(
                f,
                "the database has version {found}, this build knows up to {supported}"
            ),
            Self::NotGoober => f.write_str("the file is not a Goober database"),
            Self::Corrupt => f.write_str("the database is damaged"),
            Self::Migration { version, why } => write!(f, "to version {version}: {why}"),
            Self::Setting(name) => write!(f, "{name} did not take effect"),
            Self::Closed => f.write_str("the store is closed"),
            Self::Nested => f.write_str("a write cannot start another write"),
            Self::Panicked => f.write_str("the command panicked and was undone"),
            Self::ReadersBusy => f.write_str("no reader became free in time"),
            Self::ReadExpired => f.write_str("the read took too long and was ended"),
            Self::Invalid(why) | Self::Constraint(why) => f.write_str(why),
            Self::Sqlite { code, what } => write!(f, "{what} ({code})"),
            Self::Io(err) => err.fmt(f),
        }
    }
}

impl error::Error for StoreError {
    fn source(&self) -> Option<&(dyn error::Error + 'static)> {
        match self {
            Self::DataDir(err) => Some(err),
            Self::Io(err) => Some(err),
            _ => None,
        }
    }
}

impl From<io::Error> for StoreError {
    fn from(err: io::Error) -> Self {
        Self::Io(err)
    }
}

impl From<goober_paths::PathsError> for StoreError {
    fn from(err: goober_paths::PathsError) -> Self {
        Self::DataDir(err)
    }
}

impl From<rusqlite::Error> for StoreError {
    fn from(err: rusqlite::Error) -> Self {
        match err {
            rusqlite::Error::SqliteFailure(cause, message) => match cause.code {
                // Names the constraint or the trigger, never the value.
                ErrorCode::ConstraintViolation => {
                    Self::Constraint(message.unwrap_or_else(|| cause.to_string()))
                }
                ErrorCode::DatabaseCorrupt | ErrorCode::NotADatabase => Self::Corrupt,
                // Only the store interrupts a statement, and only to end a read.
                ErrorCode::OperationInterrupted => Self::ReadExpired,
                // The message is dropped: for a search it would quote the query.
                _ => Self::Sqlite {
                    code: cause.extended_code.into(),
                    what: cause.to_string(),
                },
            },
            // Raised while compiling SQL, which is written in code. The
            // statement itself is left out.
            rusqlite::Error::SqlInputError { error, msg, .. } => Self::Sqlite {
                code: error.extended_code.into(),
                what: msg,
            },
            rusqlite::Error::QueryReturnedNoRows => Self::Sqlite {
                code: 0,
                what: "a row was expected".to_owned(),
            },
            rusqlite::Error::InvalidColumnType(index, name, kind) => Self::Sqlite {
                code: 0,
                what: format!("column {index} ({name}) holds {kind}"),
            },
            other => Self::Sqlite {
                code: 0,
                // The variant's name without its fields, which may hold data.
                what: format!("{other:?}")
                    .split(['(', ' ', '{'])
                    .next()
                    .unwrap_or_default()
                    .to_owned(),
            },
        }
    }
}

pub type Result<T, E = StoreError> = std::result::Result<T, E>;
