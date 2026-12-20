//! Where secrets are kept.

use std::collections::BTreeMap;
use std::sync::{Mutex, MutexGuard, PoisonError};
use std::{error, fmt, io};

use sha2::{Digest, Sha256};

use crate::Secret;

/// Why a secret could not be stored or read. Never says what it was.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SecretError {
    /// The Keychain is locked, or the user said no.
    Denied(i32),
    /// Any other answer of the Keychain, with its status code.
    Keychain(i32),
    /// The entry is not text, so Goober did not write it.
    NotText,
    /// A name was empty.
    EmptyName,
    /// A development build asked for the service of the real app.
    ServiceIsLive,
    /// The data directory does not exist or cannot be looked at, so the
    /// service that belongs to it is not known.
    DataDir(io::ErrorKind),
    /// Where the real app keeps its data could not be found out, so no
    /// directory can be told apart from it.
    LiveDirUnknown,
}

impl SecretError {
    /// Stable machine-readable code.
    pub fn code(&self) -> &'static str {
        match self {
            Self::Denied(_) => "keychain_denied",
            Self::Keychain(_) => "keychain",
            Self::NotText => "secret_not_text",
            Self::EmptyName => "secret_name_empty",
            Self::ServiceIsLive => "secret_service_is_live",
            Self::DataDir(_) => "secret_data_dir",
            Self::LiveDirUnknown => "secret_live_dir_unknown",
        }
    }
}

impl fmt::Display for SecretError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}", self.code())?;
        match self {
            Self::Denied(status) | Self::Keychain(status) => write!(f, ": status {status}"),
            Self::DataDir(kind) => write!(f, ": {kind}"),
            Self::NotText | Self::EmptyName | Self::ServiceIsLive | Self::LiveDirUnknown => Ok(()),
        }
    }
}

impl error::Error for SecretError {}

/// Keeps secrets by name, for example one API key per provider.
///
/// Calls can block for as long as macOS shows a question to the user, so async
/// code should make them from a blocking task.
pub trait SecretStore: Send + Sync {
    /// Store a secret, replacing the one with this name.
    fn set(&self, name: &str, secret: &Secret) -> Result<(), SecretError>;

    /// None when there is no secret with this name.
    fn get(&self, name: &str) -> Result<Option<Secret>, SecretError>;

    /// Whether there is one, without reading it.
    fn exists(&self, name: &str) -> Result<bool, SecretError>;

    /// Remove a secret. False when there was none.
    fn delete(&self, name: &str) -> Result<bool, SecretError>;
}

/// The name of a secret that is good for one address and for no other, such as
/// the key of a proxy that the user runs. Whoever has another address gets
/// another name, and so never finds this secret.
pub fn name_for_address(owner: &str, address: &str) -> String {
    let digest = Sha256::digest(address.as_bytes());
    let digest: String = digest.iter().map(|byte| format!("{byte:02x}")).collect();
    format!("{owner}.{digest}")
}

/// Keeps secrets until it is dropped. For tests.
#[derive(Default)]
pub struct MemoryStore {
    secrets: Mutex<BTreeMap<String, Secret>>,
}

impl MemoryStore {
    pub fn new() -> Self {
        Self::default()
    }

    fn lock(&self) -> MutexGuard<'_, BTreeMap<String, Secret>> {
        self.secrets.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

impl SecretStore for MemoryStore {
    fn set(&self, name: &str, secret: &Secret) -> Result<(), SecretError> {
        check_name(name)?;
        self.lock().insert(name.to_owned(), secret.duplicate());
        Ok(())
    }

    fn get(&self, name: &str) -> Result<Option<Secret>, SecretError> {
        check_name(name)?;
        Ok(self.lock().get(name).map(Secret::duplicate))
    }

    fn exists(&self, name: &str) -> Result<bool, SecretError> {
        check_name(name)?;
        Ok(self.lock().contains_key(name))
    }

    fn delete(&self, name: &str) -> Result<bool, SecretError> {
        check_name(name)?;
        Ok(self.lock().remove(name).is_some())
    }
}

/// The Keychain takes an empty name to mean any entry.
pub(crate) fn check_name(name: &str) -> Result<(), SecretError> {
    if name.is_empty() {
        return Err(SecretError::EmptyName);
    }
    Ok(())
}

/// What every store has to do. Also run against the Keychain, by hand.
#[cfg(test)]
pub(crate) fn round_trip(store: &dyn SecretStore, name: &str) {
    let read = || {
        let secret = store.get(name).expect("reads");
        secret.map(|secret| secret.expose().to_owned())
    };
    assert!(!store.exists(name).expect("answers"), "left by another run");
    assert_eq!(read(), None);
    assert!(!store.delete(name).expect("answers"));

    let set = |text: &str| store.set(name, &Secret::new(text.to_owned()));
    set("first, not a real key").expect("sets");
    assert!(store.exists(name).expect("answers"));
    assert_eq!(read().as_deref(), Some("first, not a real key"));
    set("second, \u{fc}").expect("overwrites");
    assert_eq!(read().as_deref(), Some("second, \u{fc}"));

    assert!(store.delete(name).expect("deletes"));
    assert!(!store.exists(name).expect("answers"));
    assert_eq!(read(), None);

    for refused in [
        store.set("", &Secret::new("x".to_owned())).map(|()| false),
        store.get("").map(|_| false),
        store.exists(""),
        store.delete(""),
    ] {
        assert_eq!(refused, Err(SecretError::EmptyName));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn memory_round_trip() {
        round_trip(&MemoryStore::new(), "example");
    }

    #[test]
    fn each_address_has_a_name_of_its_own() {
        let name = |address| name_for_address("proxy", address);
        let first = name("http://localhost:4000");
        assert!(first.starts_with("proxy.") && first.len() == "proxy.".len() + 64);
        assert_eq!(first, name("http://localhost:4000"));
        for other in [
            "http://localhost:4001",
            "https://localhost:4000",
            "http://127.0.0.1:4000",
            "http://localhost:4000/team",
        ] {
            assert_ne!(first, name(other), "{other}");
        }
    }

    #[test]
    fn errors_have_codes_and_no_secrets() {
        assert_eq!(
            SecretError::Denied(-128).to_string(),
            "keychain_denied: status -128"
        );
        assert_eq!(SecretError::NotText.to_string(), "secret_not_text");
    }
}
