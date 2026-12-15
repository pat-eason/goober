//! The one way out to a provider.
//!
//! There are three addresses, and they are constants of this file. Nothing
//! outside of it can name another one: the field that holds the address is
//! private, and the constructor for a test server exists only when this crate
//! itself is compiled for its own tests.

use std::collections::VecDeque;
use std::collections::hash_map::RandomState;
use std::fmt;
use std::hash::{BuildHasher, Hasher};
use std::time::Duration;

use goober_secrets::Secret;
use reqwest::header::{AUTHORIZATION, CONTENT_TYPE, HeaderName, HeaderValue, RETRY_AFTER};
use reqwest::{Client, Request, Response, StatusCode, redirect};
use serde_json::Value;

use super::sse::Parser;
use super::{Chunk, ProviderError, ProviderId};

const ANTHROPIC: &str = "https://api.anthropic.com/v1/messages";
const OPENAI: &str = "https://api.openai.com/v1/chat/completions";
const FIREWORKS: &str = "https://api.fireworks.ai/inference/v1/chat/completions";

const ANTHROPIC_VERSION: &str = "2026-10-21";

/// How much of an error answer is read to find out what it means.
const MAX_ERROR_BODY: usize = 64 * 1024;
const ERROR_BODY_TIMEOUT: Duration = Duration::from_secs(5);

/// When to try again, and how often.
#[derive(Debug, Clone, Copy)]
struct Retry {
    times: u32,
    /// The first wait, doubled each time, when the provider names none.
    first_wait: Duration,
    /// A longer wait is left to the caller, who can show it.
    longest_wait: Duration,
}

const RETRY: Retry = Retry {
    times: 2,
    first_wait: Duration::from_secs(1),
    longest_wait: Duration::from_secs(30),
};

const CONNECT_TIMEOUT: Duration = Duration::from_secs(15);
/// The longest silence. A model can think for minutes before its first word.
const READ_TIMEOUT: Duration = Duration::from_secs(300);

/// The HTTP client could not be set up, for example because the system's
/// certificates cannot be read.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SetupError;

impl SetupError {
    /// Stable machine-readable code.
    pub fn code(&self) -> &'static str {
        "http_client"
    }
}

impl fmt::Display for SetupError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.code())
    }
}

impl std::error::Error for SetupError {}

/// Sends requests to one provider.
pub(super) struct Http {
    id: ProviderId,
    url: String,
    client: Client,
    retry: Retry,
}

impl Http {
    pub(super) fn new(id: ProviderId) -> Result<Self, SetupError> {
        let url = match id {
            ProviderId::Anthropic => ANTHROPIC,
            ProviderId::OpenAi => OPENAI,
            ProviderId::Fireworks => FIREWORKS,
        };
        Ok(Self {
            id,
            url: url.to_owned(),
            client: client(true, READ_TIMEOUT)?,
            retry: RETRY,
        })
    }

    /// Talks to a server of a test on this machine, and waits less.
    #[cfg(test)]
    pub(super) fn stub(id: ProviderId, address: std::net::SocketAddr) -> Self {
        assert!(address.ip().is_loopback());
        Self {
            id,
            url: format!("http://{address}/stub"),
            client: client(false, Duration::from_secs(2)).expect("a client"),
            retry: Retry {
                times: RETRY.times,
                first_wait: Duration::from_millis(10),
                longest_wait: Duration::from_secs(2),
            },
        }
    }

    pub(super) fn id(&self) -> ProviderId {
        self.id
    }

    /// Returns once a reply begins. See
    /// [`ChatProvider::stream`](super::ChatProvider::stream) for what is sent
    /// again and what is not.
    pub(super) async fn send(
        &self,
        body: Vec<u8>,
        key: &Secret,
    ) -> Result<Response, ProviderError> {
        let request = self.request(body, key)?;
        let mut tried = 0;
        loop {
            let copy = request.try_clone().ok_or(ProviderError::BadResponse)?;
            let error = match self.attempt(copy).await {
                Ok(response) => return Ok(response),
                Err(error) => error,
            };
            let wait = match error {
                ProviderError::RateLimited { retry_after }
                | ProviderError::Overloaded { retry_after } => retry_after,
                ProviderError::Unreachable => None,
                _ => return Err(error),
            }
            .unwrap_or_else(|| jitter(self.retry.first_wait * 2_u32.pow(tried)));
            if tried == self.retry.times || wait > self.retry.longest_wait {
                return Err(error);
            }
            tried += 1;
            tracing::info!(
                provider = self.id.as_str(),
                error = error.code(),
                retry = tried,
                wait_ms = wait.as_millis(),
                "trying again"
            );
            tokio::time::sleep(wait).await;
        }
    }

    fn request(&self, body: Vec<u8>, key: &Secret) -> Result<Request, ProviderError> {
        let (name, value) = auth(self.id, key)?;
        let mut request = self
            .client
            .post(&self.url)
            .header(CONTENT_TYPE, "application/json")
            .header(name, value)
            .body(body);
        if self.id == ProviderId::Anthropic {
            request = request.header("anthropic-version", ANTHROPIC_VERSION);
        }
        request.build().map_err(|_| ProviderError::BadResponse)
    }

    async fn attempt(&self, request: Request) -> Result<Response, ProviderError> {
        let response = self
            .client
            .execute(request)
            .await
            .map_err(|err| broken(&err))?;
        if response.status().is_success() {
            return Ok(response);
        }
        Err(refusal(response).await)
    }
}

fn client(https_only: bool, read_timeout: Duration) -> Result<Client, SetupError> {
    Client::builder()
        .https_only(https_only)
        // Replies do not share a connection, so ending one early closes it.
        .http1_only()
        // Following one would hand the key and the conversation to another
        // address.
        .redirect(redirect::Policy::none())
        // Proxies can be set from the environment, which is not a place that
        // decides where a key goes.
        .no_proxy()
        .retry(reqwest::retry::never())
        .referer(false)
        .user_agent("goober")
        .connect_timeout(CONNECT_TIMEOUT)
        .read_timeout(read_timeout)
        // Long enough for the replies of one burst. An old connection may have
        // been closed by the other side, which then looks like a broken reply.
        .pool_idle_timeout(Duration::from_secs(15))
        .build()
        .map_err(|_| SetupError)
}

/// The only place where the key is taken out of its wrapping. The header is
/// marked, so that the HTTP client does not print it.
fn auth(id: ProviderId, key: &Secret) -> Result<(HeaderName, HeaderValue), ProviderError> {
    let bad = |_| ProviderError::BadKey;
    let (name, mut value) = match id {
        ProviderId::Anthropic => (
            HeaderName::from_static("x-api-key"),
            HeaderValue::from_str(key.expose()).map_err(bad)?,
        ),
        ProviderId::OpenAi | ProviderId::Fireworks => {
            const SCHEME: &str = "Bearer ";
            let mut text = String::with_capacity(SCHEME.len() + key.expose().len());
            text.push_str(SCHEME);
            text.push_str(key.expose());
            let text = Secret::new(text);
            (
                AUTHORIZATION,
                HeaderValue::from_str(text.expose()).map_err(bad)?,
            )
        }
    };
    value.set_sensitive(true);
    Ok((name, value))
}

/// The client's own error is dropped here. It names the address and the cause,
/// and the cause can hold anything.
fn broken(err: &reqwest::Error) -> ProviderError {
    if err.is_connect() {
        ProviderError::Unreachable
    } else if err.is_timeout() {
        ProviderError::TimedOut
    } else {
        ProviderError::Interrupted
    }
}

/// Up to a quarter longer, so that several agents do not all come back at once.
fn jitter(wait: Duration) -> Duration {
    let random = RandomState::new().build_hasher().finish();
    wait + wait / 4 * u32::try_from(random % 100).unwrap_or(0) / 100
}

async fn refusal(mut response: Response) -> ProviderError {
    let status = response.status();
    let retry_after = response
        .headers()
        .get(RETRY_AFTER)
        .and_then(|value| value.to_str().ok())
        .and_then(|text| text.trim().parse().ok())
        .map(Duration::from_secs);
    let mut body = Vec::new();
    let reading = async {
        while let Ok(Some(piece)) = response.chunk().await {
            let room = MAX_ERROR_BODY - body.len();
            body.extend_from_slice(&piece[..piece.len().min(room)]);
            if body.len() == MAX_ERROR_BODY {
                break;
            }
        }
    };
    // The status says most of it. What came in time is good enough.
    let _ = tokio::time::timeout(ERROR_BODY_TIMEOUT, reading).await;
    let cause = serde_json::from_slice(&body)
        .ok()
        .and_then(|body: Value| Cause::of(&body));
    by_status(status, retry_after, cause)
}

/// What an error's own words say beyond its status. Found by comparing with
/// known words, so that none of the provider's text is kept.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Cause {
    Billing,
    ContextFull,
    Overloaded,
    RateLimited,
    Auth,
}

impl Cause {
    /// Reads `{"error": {"type", "code", "message", "details"}}`, which all
    /// three providers use.
    pub(super) fn of(body: &Value) -> Option<Self> {
        let error = body.get("error")?;
        let codes = [
            error.pointer("/details/error_code"),
            error.get("code"),
            error.get("type"),
        ];
        let known = codes
            .into_iter()
            .flatten()
            .filter_map(Value::as_str)
            .find_map(|code| match code {
                "billing_error"
                | "insufficient_quota"
                | "credit_balance_exhausted"
                | "enforced_spend_limit_reached"
                | "organization_spend_limit_exceeded"
                | "project_spend_limit_exceeded"
                | "api_key_spend_limit_exceeded"
                | "organization_usage_limit_exceeded" => Some(Self::Billing),
                "context_length_exceeded" | "request_too_large" => Some(Self::ContextFull),
                "overloaded_error" | "server_is_overloaded" | "service_unavailable_error" => {
                    Some(Self::Overloaded)
                }
                "rate_limit_error" | "rate_limit_exceeded" | "slow_down" => Some(Self::RateLimited),
                "authentication_error" | "permission_error" | "invalid_api_key" => Some(Self::Auth),
                _ => None,
            });
        // Not every provider has a code for this. If the words change, the
        // error is only less precise.
        known.or_else(|| {
            error
                .get("message")
                .and_then(Value::as_str)
                .is_some_and(|text| text.to_ascii_lowercase().contains("prompt is too long"))
                .then_some(Self::ContextFull)
        })
    }
}

fn by_status(
    status: StatusCode,
    retry_after: Option<Duration>,
    cause: Option<Cause>,
) -> ProviderError {
    match (status.as_u16(), cause) {
        (300..=399, _) => ProviderError::Redirected {
            status: status.as_u16(),
        },
        // Also with 400 and 429, where waiting does not help.
        (400..=499, Some(Cause::Billing)) | (402 | 412, _) => ProviderError::Billing,
        (401 | 403, _) => ProviderError::Auth,
        (404, _) => ProviderError::ModelNotFound,
        (408, _) => ProviderError::TimedOut,
        (413, _) | (400..=499, Some(Cause::ContextFull)) => ProviderError::ContextFull,
        (429, _) => ProviderError::RateLimited { retry_after },
        (503 | 529, _) => ProviderError::Overloaded { retry_after },
        (500..=599, _) => ProviderError::Server {
            status: status.as_u16(),
        },
        (status, _) => ProviderError::Rejected { status },
    }
}

/// An error inside of a reply that had begun with a good status.
pub(super) fn in_stream(body: &Value) -> ProviderError {
    match Cause::of(body) {
        Some(Cause::Billing) => ProviderError::Billing,
        Some(Cause::ContextFull) => ProviderError::ContextFull,
        Some(Cause::Overloaded) => ProviderError::Overloaded { retry_after: None },
        Some(Cause::RateLimited) => ProviderError::RateLimited { retry_after: None },
        Some(Cause::Auth) => ProviderError::Auth,
        None => ProviderError::Interrupted,
    }
}

/// Makes chunks of the events of one provider.
pub(super) trait Decoder: Send {
    fn event(&mut self, event: &Value, out: &mut VecDeque<Chunk>);

    /// An event that is not JSON. False when it has no meaning either.
    fn word(&mut self, _event: &str, _out: &mut VecDeque<Chunk>) -> bool {
        false
    }

    /// The connection ended without a last event.
    fn end(&mut self) -> Chunk;
}

/// A reply on its way in.
pub(super) struct HttpStream {
    /// None once the last chunk is known. Dropping it closes the connection.
    response: Option<Response>,
    parser: Parser,
    decoder: Box<dyn Decoder>,
    ready: VecDeque<Chunk>,
}

impl HttpStream {
    pub(super) fn new(response: Response, decoder: Box<dyn Decoder>) -> Self {
        Self {
            response: Some(response),
            parser: Parser::default(),
            decoder,
            ready: VecDeque::new(),
        }
    }

    /// Everything read so far is kept in `self`, so dropping this future loses
    /// nothing.
    pub(super) async fn next(&mut self) -> Option<Chunk> {
        loop {
            if let Some(chunk) = self.ready.pop_front() {
                return Some(chunk);
            }
            let response = self.response.as_mut()?;
            match response.chunk().await {
                Ok(Some(piece)) => self.read(&piece),
                Ok(None) => {
                    let end = self.decoder.end();
                    self.ready.push_back(end);
                }
                Err(err) => self.ready.push_back(Chunk::Error(match broken(&err) {
                    // Too late for that: the request was sent.
                    ProviderError::Unreachable => ProviderError::Interrupted,
                    error => error,
                })),
            }
            let last = |chunk: &Chunk| matches!(chunk, Chunk::Done(_) | Chunk::Error(_));
            if let Some(index) = self.ready.iter().position(last) {
                self.ready.truncate(index + 1);
                self.response = None;
            }
        }
    }

    fn read(&mut self, piece: &[u8]) {
        let Ok(events) = self.parser.push(piece) else {
            self.ready
                .push_back(Chunk::Error(ProviderError::BadResponse));
            return;
        };
        for event in events {
            match serde_json::from_str(&event) {
                Ok(event) => self.decoder.event(&event, &mut self.ready),
                Err(_) if self.decoder.word(&event, &mut self.ready) => {}
                Err(_) => self
                    .ready
                    .push_back(Chunk::Error(ProviderError::BadResponse)),
            }
        }
    }
}

#[cfg(test)]
#[path = "http_tests.rs"]
pub(super) mod tests;
