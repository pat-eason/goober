//! Where a sign-in goes, and what it asks for.
//!
//! Every address is a constant of this file, as OpenAI's pages and its OpenID
//! configuration gave them in December 2026 (docs/CHATGPT.md has the pages). None is
//! taken from a discovery document, a variable or a setting, so nothing that the
//! user or a program on the Mac can change sends a code or a token elsewhere.
//! The addresses of a stub server exist only in builds for tests.

#[cfg(any(test, feature = "stub"))]
use std::net::SocketAddr;
use std::time::Duration;

use crate::http::TOTAL_TIMEOUT;

/// Who issues the id token.
const ISSUER: &str = "https://auth.openai.com";
const AUTHORIZE: &str = "https://auth.openai.com/api/accounts/authorize";
const TOKEN: &str = "https://auth.openai.com/api/accounts/oauth/token";
const REVOKE: &str = "https://auth.openai.com/api/accounts/oauth/revoke";
const KEYS: &str = "https://auth.openai.com/.well-known/jwks.json";

/// The one origin and path that the browser may be sent to. The app checks the
/// address against these before it opens it.
pub const AUTHORIZE_ORIGIN: &str = "https://auth.openai.com";
pub const AUTHORIZE_PATH: &str = "/api/accounts/authorize";

/// What the token is for.
pub const RESOURCE: &str = "https://api.openai.com/v1";

/// Asked for, in this order. A sign-in that grants something else is refused.
pub const SCOPES: [&str; 6] = [
    "openid",
    "profile",
    "email",
    "offline_access",
    "resource.invoke",
    "chatgpt.tokens.use.direct",
];

/// Granted, or the sign-in is of no use: the id token, the refresh token and the
/// use of the plan.
pub const REQUIRED_SCOPES: [&str; 3] = ["openid", "offline_access", "chatgpt.tokens.use.direct"];

/// The client id of a first sign-in. The callback brings the one OpenAI issues.
pub const REGISTER_CLIENT: &str = "dynamic_agent_client";

/// The name that ChatGPT shows for Goober. The user can change it there.
pub const AGENT_NAME: &str = "Goober";

/// The path of the callback. Only the port may differ between sign-ins.
pub const CALLBACK_PATH: &str = "/auth/callback";

/// In the issuer of a stub, so that a release build can be searched for it.
#[cfg(any(test, feature = "stub"))]
pub const STUB_MARK: &str = "goober-chatgpt-auth-stub";

/// The addresses of one sign-in. Private fields: outside of this file only the
/// constants above, or a stub in a build for tests, can be in here.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Endpoints {
    issuer: String,
    authorize: String,
    token: String,
    revoke: String,
    keys: String,
    https: bool,
    /// How long a request with its answer may take.
    patience: Duration,
}

impl Endpoints {
    /// OpenAI's.
    pub fn openai() -> Self {
        Self {
            issuer: ISSUER.to_owned(),
            authorize: AUTHORIZE.to_owned(),
            token: TOKEN.to_owned(),
            revoke: REVOKE.to_owned(),
            keys: KEYS.to_owned(),
            https: true,
            patience: TOTAL_TIMEOUT,
        }
    }

    /// A stub authorization server of a test on this Mac.
    ///
    /// # Panics
    ///
    /// When the address is not on this Mac.
    #[cfg(any(test, feature = "stub"))]
    pub fn stub(address: SocketAddr) -> Self {
        assert!(address.ip().is_loopback(), "a stub runs on this Mac");
        let base = format!("http://{address}/{STUB_MARK}");
        Self {
            issuer: base.clone(),
            authorize: format!("{base}/authorize"),
            token: format!("{base}/token"),
            revoke: format!("{base}/revoke"),
            keys: format!("{base}/keys"),
            https: false,
            patience: TOTAL_TIMEOUT,
        }
    }

    /// Give up on an answer sooner, for a test of an answer that never comes.
    #[cfg(any(test, feature = "stub"))]
    #[must_use]
    pub fn with_patience(self, patience: Duration) -> Self {
        Self { patience, ..self }
    }

    pub(crate) fn issuer(&self) -> &str {
        &self.issuer
    }

    pub(crate) fn authorize(&self) -> &str {
        &self.authorize
    }

    pub(crate) fn token(&self) -> &str {
        &self.token
    }

    pub(crate) fn revoke(&self) -> &str {
        &self.revoke
    }

    pub(crate) fn keys(&self) -> &str {
        &self.keys
    }

    pub(crate) fn patience(&self) -> Duration {
        self.patience
    }

    pub(crate) fn https_only(&self) -> bool {
        self.https
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_constants_are_openais_and_https() {
        let openai = Endpoints::openai();
        for address in [
            openai.authorize(),
            openai.token(),
            openai.revoke(),
            openai.keys(),
        ] {
            assert!(address.starts_with("https://auth.openai.com/"), "{address}");
        }
        assert_eq!(openai.issuer(), "https://auth.openai.com");
        assert!(openai.https_only());
        assert_eq!(
            format!("{AUTHORIZE_ORIGIN}{AUTHORIZE_PATH}"),
            openai.authorize()
        );
        for scope in REQUIRED_SCOPES {
            assert!(SCOPES.contains(&scope));
        }
    }

    #[test]
    #[should_panic(expected = "on this Mac")]
    fn a_stub_is_on_this_mac() {
        let _ = Endpoints::stub("192.0.2.1:80".parse().expect("an address"));
    }
}
