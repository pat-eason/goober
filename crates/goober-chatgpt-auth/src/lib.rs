//! Sign in with ChatGPT, for chat agents on a ChatGPT plan.
//!
//! The OAuth code flow with PKCE (S256), `state` and `nonce`, as OpenAI describes
//! it for open-source apps on the user's own computer (docs/CHATGPT.md). There is
//! no client secret. A first sign-in registers Goober with the client id
//! `dynamic_agent_client`, and the callback brings the client id that OpenAI
//! issues; later ones use that.
//!
//! This crate holds the only TCP listener of Goober, in `listener.rs`, for one
//! callback on 127.0.0.1. It knows nothing of the engine, the till or chat, and
//! never names an address of the API. Tokens, the code, the verifier, `state`
//! and `nonce` exist in memory as `Secret`s and go to the Keychain or nowhere.
//! Refreshing and signing out are not here yet.

mod addresses;
mod callback;
mod error;
mod flow;
mod http;
mod id_token;
mod listener;
mod pkce;
mod record;
#[cfg(any(test, feature = "stub"))]
pub mod testing;

#[cfg(any(test, feature = "stub"))]
pub use addresses::STUB_MARK;
pub use addresses::{
    AGENT_NAME, AUTHORIZE_ORIGIN, AUTHORIZE_PATH, CALLBACK_PATH, Endpoints, REGISTER_CLIENT,
    REQUIRED_SCOPES, RESOURCE, SCOPES,
};
pub use callback::{MAX_REQUEST, NOT_FOUND, PAGE};
pub use error::{AuthError, IdTokenError, MAX_PROVIDER_CODE, shown_code};
pub use flow::{Arrived, Window};
pub use id_token::{ALGORITHMS, LEEWAY};
pub use listener::{MAX_OPEN, READ_TIME};
pub use record::{ACCOUNT, Account, HOST_ID, Known, MAX_LABEL, host_id, known, label};
