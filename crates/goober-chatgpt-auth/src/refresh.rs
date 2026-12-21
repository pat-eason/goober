//! Renewing the tokens of an account that is signed in.
//!
//! A refresh token is good once: OpenAI answers with new tokens and a new
//! refresh token, and sees a second use of the old one as a theft. So
//! [`refresh`] takes the token as its own and never gives it back once it may
//! have left this Mac. What comes of it is one of these:
//!
//! - [`Renewed`]: the new tokens.
//! - [`NotRenewed::NotSent`]: there was no connection. The token comes back, as
//!   good as before.
//! - [`NotRenewed::Refused`]: OpenAI said no, so the token is of no more use.
//! - [`NotRenewed::Unknown`]: it was sent, and no answer came that says what
//!   became of it: a lost connection, a time-out, a server that failed, an
//!   answer that cannot be read. OpenAI's pages do not say whether the old token
//!   still works then, so it counts as used.

use goober_secrets::Secret;

use crate::addresses::{Endpoints, RESOURCE};
use crate::error::AuthError;
use crate::flow::check_scope;
use crate::record::Over;
use crate::tokens::{Tokens, error_code};
use crate::{http, id_token};

/// How long OpenAI keeps a refresh token that is not used.
pub const REFRESH_LIFE: u64 = 30 * 24 * 60 * 60;

/// The tokens that a renewal brought.
pub struct Renewed {
    pub access_token: Secret,
    pub refresh_token: Secret,
    /// Seconds since 1970.
    pub obtained_at: u64,
    pub expires_at: u64,
    /// When the answer names one. It is what it was otherwise.
    pub scope: Option<String>,
}

impl std::fmt::Debug for Renewed {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Renewed { .. }")
    }
}

/// Why there are no new tokens.
#[derive(Debug)]
pub enum NotRenewed {
    /// Nothing was sent. This is the refresh token, which can be used later.
    NotSent(Secret, AuthError),
    /// The sign-in is over.
    Refused {
        over: Over,
        /// OpenAI does not know the client either, so the next sign-in has to
        /// register Goober again.
        client_gone: bool,
        error: AuthError,
    },
    /// Nobody can say whether the token was used.
    Unknown(AuthError),
}

impl NotRenewed {
    /// For the log.
    pub fn code(&self) -> &'static str {
        match self {
            Self::NotSent(_, error) | Self::Refused { error, .. } | Self::Unknown(error) => {
                error.code()
            }
        }
    }
}

/// Trade a refresh token for new tokens. `obtained_at` is when it came, in
/// seconds since 1970, or 0.
pub async fn refresh(
    endpoints: &Endpoints,
    client_id: &str,
    refresh_token: Secret,
    obtained_at: u64,
) -> Result<Renewed, NotRenewed> {
    let client = match http::client(endpoints.https_only()) {
        Ok(client) => client,
        Err(error) => return Err(NotRenewed::NotSent(refresh_token, error)),
    };
    // No `scope`: leaving it out keeps what was granted.
    let form = http::form(&[
        ("grant_type", "refresh_token"),
        ("client_id", client_id),
        ("refresh_token", refresh_token.expose()),
        ("resource", RESOURCE),
    ]);
    let sent = http::post_form(&client, endpoints.token(), form, endpoints.patience()).await;
    let answer = match sent {
        Ok(answer) => answer,
        // The one case in which it is certain that the token did not leave.
        Err(AuthError::Unreachable) => {
            return Err(NotRenewed::NotSent(refresh_token, AuthError::Unreachable));
        }
        Err(error) => return Err(NotRenewed::Unknown(error)),
    };
    drop(refresh_token);
    let now = id_token::now();
    if !answer.status.is_success() {
        let code = error_code(&answer.body);
        let is_old = obtained_at != 0 && now.saturating_sub(obtained_at) >= REFRESH_LIFE;
        return Err(refusal(answer.status.as_u16(), code, is_old));
    }
    let tokens = Tokens::read(&answer.body).map_err(NotRenewed::Unknown)?;
    if let Some(scope) = &tokens.scope
        && let Err(error) = check_scope(scope)
    {
        // The new tokens are good for something else than the plan.
        return Err(NotRenewed::Refused {
            over: Over::Disconnected,
            client_gone: false,
            error,
        });
    }
    Ok(Renewed {
        access_token: tokens.access_token,
        refresh_token: tokens.refresh_token,
        obtained_at: now,
        expires_at: now.saturating_add(tokens.expires_in),
        scope: tokens.scope,
    })
}

/// What an answer that is not a success means. The codes are those of OpenAI's
/// pages (docs/CHATGPT.md).
fn refusal(status: u16, code: String, is_old: bool) -> NotRenewed {
    let over = match code.as_str() {
        "refresh_token_reused" => Over::Reused,
        "token_expired" | "refresh_token_expired" => Over::Lapsed,
        "invalid_grant" | "invalid_refresh_token" if is_old => Over::Lapsed,
        "invalid_grant" | "invalid_refresh_token" | "refresh_token_invalidated" => {
            Over::Disconnected
        }
        // Another refusal by the sign-in server. Without a code, 400 and 403
        // can come from something on the way to it, and a server that is busy
        // or failed says nothing about the token.
        "unknown" if status != 401 => return NotRenewed::Unknown(AuthError::TokenRefused(code)),
        _ if matches!(status, 400 | 401 | 403) => Over::Disconnected,
        _ => return NotRenewed::Unknown(AuthError::TokenRefused(code)),
    };
    NotRenewed::Refused {
        over,
        client_gone: code == "invalid_client",
        error: AuthError::TokenRefused(code),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The reason, and whether the client is gone. None for "not known".
    fn over(status: u16, code: &str, is_old: bool) -> Option<(Over, bool)> {
        match refusal(status, code.to_owned(), is_old) {
            NotRenewed::Refused {
                over, client_gone, ..
            } => Some((over, client_gone)),
            NotRenewed::Unknown(_) => None,
            NotRenewed::NotSent(..) => panic!("an answer came, so it was sent"),
        }
    }

    #[test]
    fn chatgpt_signed_out_paths_by_code() {
        for (code, expected) in [
            ("refresh_token_reused", Over::Reused),
            ("refresh_token_expired", Over::Lapsed),
            ("token_expired", Over::Lapsed),
            ("invalid_grant", Over::Disconnected),
            ("invalid_refresh_token", Over::Disconnected),
            ("refresh_token_invalidated", Over::Disconnected),
            ("something_new", Over::Disconnected),
        ] {
            assert_eq!(over(400, code, false), Some((expected, false)), "{code}");
            assert_eq!(over(401, code, false), Some((expected, false)), "{code}");
        }
        assert_eq!(
            over(401, "unknown", false),
            Some((Over::Disconnected, false))
        );
        assert_eq!(
            over(401, "invalid_client", false),
            Some((Over::Disconnected, true))
        );
        // After 30 days, an answer that gives no reason has this one.
        assert_eq!(
            over(400, "invalid_grant", true),
            Some((Over::Lapsed, false))
        );
        assert_eq!(
            over(400, "refresh_token_reused", true),
            Some((Over::Reused, false))
        );
    }

    #[test]
    fn a_server_that_failed_says_nothing_about_the_token() {
        assert_eq!(over(400, "unknown", false), None);
        assert_eq!(over(403, "unknown", false), None);
        for status in [404, 408, 409, 429, 500, 502, 503, 504] {
            assert_eq!(over(status, "unknown", false), None, "{status}");
            assert_eq!(over(status, "server_error", true), None, "{status}");
        }
        // Unless it does.
        assert_eq!(
            over(500, "refresh_token_reused", false),
            Some((Over::Reused, false))
        );
    }
}
