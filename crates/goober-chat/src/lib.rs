//! Chat providers and context assembly.
//!
//! Text goes in, and text comes out. Beside its text an agent can ask for one of
//! a [closed list of tools](tools::Tool), if the caller offers them. They look at
//! something or write a plan document in Goober, none of them starts a program,
//! changes a file or sends anything to anybody but the agent's own provider, and
//! none of them is done here: this crate says what was asked for, and the engine
//! decides.
//!
//! So chat output can never become a command (see docs/SECURITY.md, I3). That is
//! also why this crate must never depend on `goober-pty`, `goober-agents` or
//! `goober-files`, and has no way of its own to files and programs.
//! `scripts/check-chat-isolation.sh` looks at both.
//!
//! It keeps nothing and knows no database. The caller brings the conversation,
//! the limits, the prices the user entered and the key, and writes down what
//! comes back.
//!
//! One burst, from a human message to the last reply:
//!
//! ```
//! use goober_chat::burst::Burst;
//! use goober_chat::call::{Call, Refusal, Terms};
//! use goober_chat::context::{Entry, Speaker, Viewer, render};
//! use goober_chat::mentions::Member;
//! use goober_chat::prices::Prices;
//! use goober_chat::provider::{ChatProvider, Chunk};
//! use goober_chat::spend::{Ledger, Limits};
//! use goober_chat::{AgentId, Handle};
//! use goober_secrets::Secret;
//!
//! # struct Agent { viewer: Viewer, model: String }
//! async fn answer(
//!     message: &str,
//!     user: Handle,
//!     agent: &Agent,
//!     provider: &dyn ChatProvider,
//!     key: &Secret,
//!     limits: &Limits,
//!     day: &Ledger,
//! ) -> Result<(), Refusal> {
//!     let prices = Prices::built_in();
//!     let spent = Ledger::default();
//!     let members = vec![Member {
//!         id: agent.viewer.id.clone(),
//!         handle: agent.viewer.handle.clone(),
//!     }];
//!     let mut entries = vec![Entry::message(Speaker::User(user), message)];
//!     let mut burst = Burst::new(message, members, &agent.viewer.id);
//!     while let Some(next) = burst.next_turn() {
//!         let request = render(&agent.viewer, &entries).request(&agent.model);
//!         let terms = Terms {
//!             prices: &prices,
//!             limits,
//!             day,
//!             burst: Some(&spent),
//!             known: None,
//!             approval: None,
//!         };
//!         let mut reply = Call::admit(provider, request, terms)?.start(key);
//!         let mut text = String::new();
//!         while let Some(chunk) = reply.next().await {
//!             if let Chunk::Text(part) = chunk {
//!                 text.push_str(&part);
//!             }
//!         }
//!         let settlement = reply.finish();
//!         println!("{:?}", settlement.cost);
//!         let speaker = Speaker::Agent {
//!             id: next.clone(),
//!             handle: agent.viewer.handle.clone(),
//!         };
//!         entries.push(Entry::message(speaker, &text));
//!         for halted in burst.replied(&next, &text) {
//!             entries.push(Entry::message(Speaker::App, halted.notice));
//!         }
//!     }
//!     Ok(())
//! }
//! ```

pub mod abilities;
pub mod burst;
pub mod call;
pub mod context;
pub mod decision;
pub mod documents;
pub mod mentions;
pub mod meter;
pub mod money;
mod names;
pub mod prices;
pub mod provider;
pub mod rounds;
pub mod skills;
pub mod speaker;
pub mod spend;
pub mod tasks_prompt;
#[cfg(test)]
mod testing;
pub mod thread_merge;
pub mod threads;
pub mod tokens;
pub mod tools;

pub use names::{AgentId, Handle, HandleError};
