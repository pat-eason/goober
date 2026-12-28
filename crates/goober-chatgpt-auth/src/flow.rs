//! One sign-in, from the open port to an account that passed every check.
//!
//! 1. [`Window::open`] listens on 127.0.0.1 first, then makes the values of the
//!    attempt and the address for the browser.
//! 2. [`Window::wait`] answers requests until one has the right `state`. The
//!    port is closed when it returns.
//! 3. [`Arrived::exchange`] reads the callback, trades the code for tokens at the
//!    token endpoint with the verifier, and checks the scope and the id token.
//!
//! Nothing is stored on the way. The caller stores the [`Account`] at the end,
//! so a client id that OpenAI issued is kept only with tokens that passed.

use goober_secrets::Secret;

use crate::addresses::{Endpoints, REGISTER_CLIENT, REQUIRED_SCOPES, RESOURCE, SCOPES};
use crate::callback::{ACCESS_DENIED, Callback};
use crate::error::{AuthError, shown_code};
use crate::http;
use crate::id_token::{self, Expected};
use crate::listener::Listener;
use crate::pkce::{self, Attempt, Client};
use crate::record::{self, Account, Known};
use crate::tokens::{self, Tokens};

/// The longest client id that is taken.
const MAX_CLIENT_ID: usize = 128;

/// An open sign-in.
pub struct Window {
    listener: Listener,
    attempt: Attempt,
    address: Secret,
    endpoints: Endpoints,
    known: Option<Known>,
}

impl std::fmt::Debug for Window {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "Window {{ port: {} }}", self.listener.port())
    }
}

impl Window {
    /// Listen, then make the address. `known` is the account signed in before,
    /// whose client this sign-in uses and whose subject it has to have.
    pub async fn open(
        endpoints: Endpoints,
        host_id: &Secret,
        known: Option<Known>,
    ) -> Result<Self, AuthError> {
        let listener = Listener::open().await.map_err(|_| AuthError::Listener)?;
        let attempt = Attempt::new();
        let client = match &known {
            Some(known) => Client::Issued(&known.client_id),
            None => Client::Register,
        };
        let address = pkce::authorize_address(
            &endpoints,
            &attempt,
            &client,
            host_id.expose(),
            listener.port(),
        );
        Ok(Self {
            listener,
            attempt,
            address,
            endpoints,
            known,
        })
    }

    /// The address for the browser. It holds `state` and `nonce`.
    pub fn address(&self) -> &Secret {
        &self.address
    }

    pub fn port(&self) -> u16 {
        self.listener.port()
    }

    /// Wait for the callback with the right `state`. The port is closed when
    /// this returns. Drop the future to cancel.
    pub async fn wait(self) -> Arrived {
        let port = self.listener.port();
        let callback = self.listener.wait(&self.attempt.state).await;
        Arrived {
            callback,
            attempt: self.attempt,
            endpoints: self.endpoints,
            known: self.known,
            port,
        }
    }
}

/// The callback came; the port is closed.
pub struct Arrived {
    callback: Callback,
    attempt: Attempt,
    endpoints: Endpoints,
    known: Option<Known>,
    port: u16,
}

impl Arrived {
    /// Check the callback, trade the code, check what comes back.
    pub async fn exchange(self) -> Result<Account, AuthError> {
        let Self {
            callback,
            attempt,
            endpoints,
            known,
            port,
        } = self;
        if callback.malformed {
            return Err(AuthError::CallbackMalformed);
        }
        if let Some(error) = &callback.error {
            return Err(match error.as_str() {
                ACCESS_DENIED => AuthError::Denied,
                other => AuthError::Provider(shown_code(other)),
            });
        }
        let client_id = client_id(&callback, known.as_ref())?;
        let code = callback.code.ok_or(AuthError::CallbackMalformed)?;
        if let Some(scope) = &callback.scope {
            check_scope(scope)?;
        }

        let client = http::client(endpoints.https_only())?;
        let form = http::form(&[
            ("grant_type", "authorization_code"),
            ("client_id", &client_id),
            ("code", code.expose()),
            ("code_verifier", attempt.verifier.expose()),
            ("redirect_uri", &pkce::redirect_uri(port)),
            ("resource", RESOURCE),
        ]);
        drop(code);
        let answer =
            http::post_form(&client, endpoints.token(), form, endpoints.patience()).await?;
        if !answer.status.is_success() {
            return Err(AuthError::TokenRefused(tokens::error_code(&answer.body)));
        }
        let tokens = Tokens::read(&answer.body)?;
        drop(answer);
        let id_token = tokens::usable(tokens.id_token)?;
        let scope = tokens.scope.ok_or(AuthError::ScopeMissing)?;
        check_scope(&scope)?;

        let keys = http::get(&client, endpoints.keys()).await?;
        if !keys.status.is_success() {
            return Err(AuthError::Unreachable);
        }
        let now = id_token::now();
        let identity = id_token::verify(
            &id_token,
            &keys.body,
            &Expected {
                issuer: endpoints.issuer(),
                audience: &client_id,
                nonce: &attempt.nonce,
                now,
            },
        )
        .map_err(AuthError::IdToken)?;
        if known.is_some_and(|known| known.subject != identity.subject) {
            return Err(AuthError::AccountChanged);
        }
        Ok(Account {
            client_id,
            label: record::label(identity.name.as_deref(), identity.email.as_deref()),
            subject: identity.subject,
            access_token: tokens.access_token,
            refresh_token: tokens.refresh_token,
            id_token,
            obtained_at: now,
            expires_at: now.saturating_add(tokens.expires_in),
            scope,
        })
    }
}

/// The client of this sign-in: the one that was issued before, or the one that
/// the callback of a first sign-in brings.
fn client_id(callback: &Callback, known: Option<&Known>) -> Result<String, AuthError> {
    let given = callback.client_id.as_deref();
    if let Some(known) = known {
        return match given {
            Some(given) if given != known.client_id => Err(AuthError::ClientIdChanged),
            _ => Ok(known.client_id.clone()),
        };
    }
    let given = given.ok_or(AuthError::ClientIdMissing)?;
    if given == REGISTER_CLIENT {
        return Err(AuthError::ClientIdMissing);
    }
    let fits = (1..=MAX_CLIENT_ID).contains(&given.len())
        && given
            .bytes()
            .all(|it| it.is_ascii_alphanumeric() || b"_.-".contains(&it));
    match fits {
        true => Ok(given.to_owned()),
        false => Err(AuthError::Malformed),
    }
}

/// Only scopes that were asked for, and every one that is needed.
pub(crate) fn check_scope(scope: &str) -> Result<(), AuthError> {
    let granted: Vec<&str> = scope.split(' ').filter(|it| !it.is_empty()).collect();
    if let Some(odd) = granted.iter().find(|it| !SCOPES.contains(it)) {
        return Err(AuthError::ScopeUnknown(shown_code(odd)));
    }
    match REQUIRED_SCOPES.iter().all(|it| granted.contains(it)) {
        true => Ok(()),
        false => Err(AuthError::ScopeMissing),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn scopes() {
        assert!(check_scope(&SCOPES.join(" ")).is_ok());
        assert!(check_scope("chatgpt.tokens.use.direct email offline_access openid").is_ok());
        assert_eq!(
            check_scope("openid offline_access"),
            Err(AuthError::ScopeMissing)
        );
        assert_eq!(check_scope(""), Err(AuthError::ScopeMissing));
        assert_eq!(
            check_scope(&format!("{} admin", SCOPES.join(" "))),
            Err(AuthError::ScopeUnknown("admin".to_owned()))
        );
        assert_eq!(
            check_scope(&format!("{} Wr\u{f6}ng", SCOPES.join(" "))),
            Err(AuthError::ScopeUnknown("unknown".to_owned()))
        );
    }

    #[test]
    fn client_ids() {
        let with = |id: Option<&str>| Callback {
            client_id: id.map(str::to_owned),
            ..Callback::default()
        };
        let known = Known {
            client_id: "oaiapp_a".to_owned(),
            subject: "s".to_owned(),
            label: None,
        };
        assert_eq!(
            client_id(&with(Some("oaiapp_b")), None),
            Ok("oaiapp_b".to_owned())
        );
        assert_eq!(
            client_id(&with(None), None),
            Err(AuthError::ClientIdMissing)
        );
        assert_eq!(
            client_id(&with(Some("dynamic_agent_client")), None),
            Err(AuthError::ClientIdMissing)
        );
        assert_eq!(
            client_id(&with(Some("a b")), None),
            Err(AuthError::Malformed)
        );
        assert_eq!(
            client_id(&with(None), Some(&known)),
            Ok("oaiapp_a".to_owned())
        );
        assert_eq!(
            client_id(&with(Some("oaiapp_a")), Some(&known)),
            Ok("oaiapp_a".to_owned())
        );
        assert_eq!(
            client_id(&with(Some("oaiapp_b")), Some(&known)),
            Err(AuthError::ClientIdChanged)
        );
    }
}
