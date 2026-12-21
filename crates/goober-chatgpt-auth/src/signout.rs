//! Telling OpenAI that a sign-in is over (RFC 7009).
//!
//! Only an answer of 200 counts as said. OpenAI gives it for a token that it had
//! already ended as well, so it means "this token is of no use any more". For
//! the same reason a token that was sent to be renewed is not sent here: the
//! answer would say nothing about the new one that OpenAI may have made of it.

use std::time::Duration;

use goober_secrets::Secret;

use crate::addresses::Endpoints;
use crate::error::AuthError;
use crate::http;

/// How long to wait before each further try. OpenAI's pages ask for tries with
/// growing pauses while the network or the server fails.
const PAUSES: [Duration; 2] = [Duration::from_millis(500), Duration::from_secs(2)];

/// Ask OpenAI to end a refresh token. `Ok` when it said that it did.
pub async fn revoke(
    endpoints: &Endpoints,
    client_id: &str,
    refresh_token: Secret,
) -> Result<(), AuthError> {
    let client = http::client(endpoints.https_only())?;
    let mut pauses = PAUSES.into_iter();
    loop {
        let form = http::form(&[
            ("token", refresh_token.expose()),
            ("token_type_hint", "refresh_token"),
            ("client_id", client_id),
        ]);
        let sent = http::post_form(&client, endpoints.revoke(), form, endpoints.patience()).await;
        let error = match sent {
            Ok(answer) if answer.status.as_u16() == 200 => return Ok(()),
            Ok(answer) if !answer.status.is_server_error() => {
                return Err(AuthError::NotRevoked);
            }
            Ok(_) => AuthError::NotRevoked,
            Err(error @ (AuthError::Unreachable | AuthError::Unanswered)) => error,
            Err(error) => return Err(error),
        };
        let Some(pause) = pauses.next() else {
            return Err(error);
        };
        tokio::time::sleep(pause).await;
    }
}
