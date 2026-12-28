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
//!
//! [`refresh`] renews the tokens and [`revoke`] ends them. Both do one thing
//! once and keep nothing. Who is signed in, which renewal still counts and what
//! is written to the Keychain is for the engine to say.

mod addresses;
mod callback;
mod error;
mod flow;
mod http;
mod id_token;
mod listener;
mod pkce;
mod record;
mod refresh;
mod signout;
#[cfg(any(test, feature = "stub"))]
pub mod stub;
mod tokens;

#[cfg(any(test, feature = "stub"))]
pub use addresses::STUB_MARK;
pub use addresses::{
    AGENT_NAME, AUTHORIZE_ORIGIN, AUTHORIZE_PATH, CALLBACK_PATH, Endpoints, REGISTER_CLIENT,
    REQUIRED_SCOPES, RESOURCE, SCOPES,
};
pub use callback::{MAX_REQUEST, NOT_FOUND, PAGE, PAGE_DENIED, PAGE_FAILED};
pub use error::{AuthError, IdTokenError, MAX_PROVIDER_CODE, shown_code};
pub use flow::{Arrived, Window};
pub use id_token::{ALGORITHMS, LEEWAY, now};
pub use listener::{MAX_OPEN, READ_TIME};
pub use record::{
    ACCOUNT, Account, Ended, Entry, HOST_ID, Known, MAX_LABEL, Over, entry, host_id, label,
};
pub use refresh::{NotRenewed, REFRESH_LIFE, Renewed, refresh};
pub use signout::revoke;
