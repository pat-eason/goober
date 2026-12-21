//! Why a sign-in ended without an account, or a renewal without tokens.
//!
//! An error has a stable code of Goober's. When OpenAI named a code of its own it
//! is kept beside it only if it is 1 to 64 of `a-z 0-9 _ . -`, and is "unknown"
//! otherwise: a description, a URI or anything longer could repeat the request
//! or be written to mislead, so none is ever kept.

use std::fmt;

use goober_secrets::SecretError;

/// The longest code of OpenAI's that is shown.
pub const MAX_PROVIDER_CODE: usize = 64;

/// Why a sign-in failed. Never holds a token, a code or anything that came in
/// with one, except a checked code of OpenAI's.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum AuthError {
    /// No port on 127.0.0.1 could be had.
    Listener,
    /// Five minutes passed without the callback.
    TimedOut,
    /// The user cancelled, or the engine stopped.
    Cancelled,
    /// The user said no in the browser.
    Denied,
    /// The callback carried another error.
    Provider(String),
    /// The callback with the right `state` lacked a part or had one twice.
    CallbackMalformed,
    /// A first sign-in came back without the client id that OpenAI issues.
    ClientIdMissing,
    /// The callback named another client than the one Goober had.
    ClientIdChanged,
    /// The token endpoint answered with an error.
    TokenRefused(String),
    /// The token endpoint answered with a redirect, which is not followed.
    TokenRedirect,
    /// The token endpoint or the signing keys could not be reached: there was no
    /// connection, so nothing was sent.
    Unreachable,
    /// A request was sent, or may have been, and no whole answer came back.
    /// Whether OpenAI acted on it cannot be known.
    Unanswered,
    /// What came back could not be read.
    Malformed,
    /// A scope that is needed was not granted.
    ScopeMissing,
    /// A scope that Goober did not ask for was granted.
    ScopeUnknown(String),
    /// The id token failed a check.
    IdToken(IdTokenError),
    /// The account is not the one that was signed in before.
    AccountChanged,
    /// The Keychain did not allow it.
    Keychain(&'static str),
    /// The HTTP client could not be set up.
    Client,
    /// OpenAI did not confirm that it ended a token.
    NotRevoked,
}

/// Which check of the id token failed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum IdTokenError {
    Malformed,
    Algorithm,
    Key,
    Signature,
    Issuer,
    Audience,
    Nonce,
    Expired,
    NotYet,
    Subject,
}

impl IdTokenError {
    pub fn code(self) -> &'static str {
        match self {
            Self::Malformed => "id_token_malformed",
            Self::Algorithm => "id_token_algorithm",
            Self::Key => "id_token_key",
            Self::Signature => "id_token_signature",
            Self::Issuer => "id_token_issuer",
            Self::Audience => "id_token_audience",
            Self::Nonce => "id_token_nonce",
            Self::Expired => "id_token_expired",
            Self::NotYet => "id_token_not_yet",
            Self::Subject => "id_token_subject",
        }
    }
}

impl AuthError {
    /// Stable machine-readable code.
    pub fn code(&self) -> &'static str {
        match self {
            Self::Listener => "chatgpt_listener",
            Self::TimedOut => "chatgpt_timed_out",
            Self::Cancelled => "chatgpt_cancelled",
            Self::Denied => "chatgpt_denied",
            Self::Provider(_) => "chatgpt_provider_error",
            Self::CallbackMalformed => "chatgpt_callback_malformed",
            Self::ClientIdMissing => "chatgpt_client_id_missing",
            Self::ClientIdChanged => "chatgpt_client_id_changed",
            Self::TokenRefused(_) => "chatgpt_token_refused",
            Self::TokenRedirect => "chatgpt_token_redirect",
            Self::Unreachable => "chatgpt_unreachable",
            Self::Unanswered => "chatgpt_unanswered",
            Self::Malformed => "chatgpt_malformed",
            Self::ScopeMissing => "chatgpt_scope_missing",
            Self::ScopeUnknown(_) => "chatgpt_scope_unknown",
            Self::IdToken(it) => it.code(),
            Self::AccountChanged => "chatgpt_account_changed",
            Self::Keychain(_) => "chatgpt_keychain",
            Self::Client => "chatgpt_http_client",
            Self::NotRevoked => "chatgpt_not_revoked",
        }
    }

    /// The code that OpenAI gave, checked, if there was one.
    pub fn provider_code(&self) -> Option<&str> {
        match self {
            Self::Provider(code) | Self::TokenRefused(code) | Self::ScopeUnknown(code) => {
                Some(code)
            }
            _ => None,
        }
    }
}

impl From<SecretError> for AuthError {
    fn from(err: SecretError) -> Self {
        Self::Keychain(err.code())
    }
}

impl fmt::Display for AuthError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.code())?;
        if let Some(code) = self.provider_code() {
            write!(f, ": {code}")?;
        }
        Ok(())
    }
}

impl std::error::Error for AuthError {}

/// A code from outside as it may be shown: itself if it is 1 to 64 of
/// `a-z 0-9 _ . -`, otherwise "unknown".
pub fn shown_code(code: &str) -> String {
    let fits = (1..=MAX_PROVIDER_CODE).contains(&code.len())
        && code
            .bytes()
            .all(|it| it.is_ascii_lowercase() || it.is_ascii_digit() || b"_.-".contains(&it));
    match fits {
        true => code.to_owned(),
        false => "unknown".to_owned(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn chatgpt_unknown_code_is_shown_only_when_plain() {
        assert_eq!(shown_code("invalid_grant"), "invalid_grant");
        assert_eq!(shown_code("a.b-c_9"), "a.b-c_9");
        assert_eq!(shown_code(&"a".repeat(64)), "a".repeat(64));
        for odd in [
            "",
            "Invalid_Grant",
            "with space",
            "<script>",
            "line\nbreak",
            "\u{202E}abc",
            "caf\u{e9}",
            "https://example.invalid",
            &"a".repeat(65),
        ] {
            assert_eq!(shown_code(odd), "unknown", "{odd:?}");
        }
    }

    #[test]
    fn errors_print_codes_only() {
        let err = AuthError::TokenRefused(shown_code("invalid_grant"));
        assert_eq!(err.to_string(), "chatgpt_token_refused: invalid_grant");
        assert_eq!(
            AuthError::IdToken(IdTokenError::Nonce).to_string(),
            "id_token_nonce"
        );
    }
}
