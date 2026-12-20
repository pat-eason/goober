//! Secret types and Keychain access.
//!
//! An API key lives in the macOS Keychain, and in memory only as a [`Secret`],
//! which does not print itself, cannot be copied by accident and overwrites
//! its memory when it is dropped.
//!
//! # What cannot be overwritten
//!
//! Copies that other code makes are out of reach:
//!
//! - Passing a key to or from the Keychain goes through a system buffer
//!   (`CFData`) that the system frees without clearing it.
//! - Whoever creates a [`Secret`] had the key before, for example in the
//!   request that brought it. Give the original `String` away instead of
//!   cloning it, and no second copy is made here.
//! - A key in use is copied into the request that carries it.
//! - Memory that the system writes to its swap file, which macOS encrypts.

mod keychain;
mod secret;
mod store;

#[cfg(target_os = "macos")]
pub use keychain::KeychainStore;
pub use keychain::{RELEASE_SERVICE, service_name};
pub use secret::Secret;
pub use store::{MemoryStore, SecretError, SecretStore, name_for_address};
