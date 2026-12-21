//! Requests to OpenAI's sign-in server: the code exchange and its signing keys,
//! renewing the tokens and revoking them.
//!
//! One function builds the client, as `goober-chat` builds its own: no
//! redirects (a redirect from the token endpoint would hand the code and the
//! verifier to another address), no proxy from the environment, no referrer,
//! no retries, and https only outside of tests. Answers are read to 64 KiB.
//!
//! A form can hold something that is good once, so a request that failed is one
//! of two things: [`AuthError::Unreachable`], when there was no connection and
//! nothing left this Mac, and [`AuthError::Unanswered`], when something may have.

use std::time::Duration;

use reqwest::{Client, StatusCode, redirect};
use zeroize::Zeroizing;

use crate::error::AuthError;

const CONNECT_TIMEOUT: Duration = Duration::from_secs(15);
const READ_TIMEOUT: Duration = Duration::from_secs(30);
/// For a whole request with its answer.
pub(crate) const TOTAL_TIMEOUT: Duration = Duration::from_secs(60);

/// The most of an answer that is read.
pub const MAX_ANSWER: usize = 64 * 1024;

/// The client for every request of a sign-in.
pub(crate) fn client(https_only: bool) -> Result<Client, AuthError> {
    Client::builder()
        .https_only(https_only)
        .http1_only()
        .redirect(redirect::Policy::none())
        .no_proxy()
        .retry(reqwest::retry::never())
        .referer(false)
        .user_agent("goober")
        .connect_timeout(CONNECT_TIMEOUT)
        .read_timeout(READ_TIMEOUT)
        .timeout(TOTAL_TIMEOUT)
        .build()
        .map_err(|_| AuthError::Client)
}

/// An answer: its status and at most [`MAX_ANSWER`] bytes. The bytes are
/// overwritten when it is dropped, because they can hold tokens.
pub(crate) struct Answer {
    pub(crate) status: StatusCode,
    pub(crate) body: Zeroizing<Vec<u8>>,
}

/// A form as the body of a request. Overwritten when it is dropped, and with
/// room from the start, so that it does not move and leave a copy behind.
pub(crate) fn form(fields: &[(&str, &str)]) -> Zeroizing<String> {
    // A letter becomes three at most.
    let room = fields
        .iter()
        .map(|(name, value)| 3 * (name.len() + value.len()) + 2)
        .sum();
    let mut form = url::form_urlencoded::Serializer::new(String::with_capacity(room));
    form.extend_pairs(fields);
    Zeroizing::new(form.finish())
}

/// POST a form, and wait for the whole answer for as long as `patience`. The
/// form is overwritten when it is dropped.
pub(crate) async fn post_form(
    client: &Client,
    address: &str,
    form: Zeroizing<String>,
    patience: Duration,
) -> Result<Answer, AuthError> {
    let request = client
        .post(address)
        .timeout(patience)
        .header("content-type", "application/x-www-form-urlencoded")
        .header("accept", "application/json")
        .body(form.as_bytes().to_vec());
    drop(form);
    let sent = request.send().await.map_err(|err| {
        // The client is made for one request, so there is no older connection.
        // Whatever else went wrong, the form may have been read by then.
        match err.is_connect() || err.is_builder() {
            true => AuthError::Unreachable,
            false => AuthError::Unanswered,
        }
    });
    read(sent?).await
}

pub(crate) async fn get(client: &Client, address: &str) -> Result<Answer, AuthError> {
    let request = client.get(address).header("accept", "application/json");
    let answer = request.send().await.map_err(|_| AuthError::Unreachable)?;
    read(answer).await
}

async fn read(mut response: reqwest::Response) -> Result<Answer, AuthError> {
    let status = response.status();
    if status.is_redirection() {
        return Err(AuthError::TokenRedirect);
    }
    let mut body = Zeroizing::new(Vec::with_capacity(MAX_ANSWER));
    while let Some(chunk) = response.chunk().await.map_err(|_| AuthError::Unanswered)? {
        if body.len() + chunk.len() > MAX_ANSWER {
            return Err(AuthError::Malformed);
        }
        body.extend_from_slice(&chunk);
    }
    Ok(Answer { status, body })
}
