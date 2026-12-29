//! Wire types shared by the engine and its clients. `docs/PROTOCOL.md` is the
//! prose version.
//!
//! The TypeScript types in `packages/protocol` are written by this crate's
//! tests: derive `ts_rs::TS` under `cfg(test)`, as the types here do, then run
//! `pnpm gen:protocol`.

pub mod agents;
pub mod attention;
pub mod changes;
pub mod chat;
pub mod chatgpt_auth;
pub mod chatgpt_tokens;
pub mod claude_plan;
pub mod context_meter;
pub mod decisions;
pub mod decisions_change;
pub mod editors;
pub mod events;
pub mod files;
pub mod frame;
pub mod handoff;
pub mod handshake;
pub mod inbox;
pub mod litellm;
pub mod message;
pub mod models;
pub mod plan_documents;
pub mod pr_status;
pub mod project_workspace;
pub mod project_workspace_removal;
pub mod reading;
pub mod review;
pub mod search;
pub mod settings;
pub mod skills;
pub mod tasks;
pub mod tasks_confirm;
pub mod terminal;
pub mod thread_merge;
pub mod threads;
pub mod unsent;
pub mod work_layout;
pub mod work_overview;
pub mod workspace;

#[cfg(test)]
mod typescript;
