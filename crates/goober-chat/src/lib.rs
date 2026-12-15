//! Chat providers and context assembly.
//!
//! This crate must never depend on `goober-pty` or `goober-agents`: chat
//! output can never become a command (see docs/SECURITY.md, I3).

pub mod context;
pub mod mentions;
mod names;
pub mod provider;
pub mod speaker;
#[cfg(test)]
mod testing;

pub use names::{AgentId, Handle, HandleError};
