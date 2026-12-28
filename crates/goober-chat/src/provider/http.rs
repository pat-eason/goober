//! The one way out to a provider.
//!
//! Four addresses are constants of this file. The fifth, of a LiteLLM proxy,
//! is the user's own and comes as an [`Address`], which only its rules can make.
//! Nothing outside of this file can name another one: the field that holds the
//! address is private, and the constructors for a test server exist only when
//! this crate is compiled for tests.

use std::collections::VecDeque;
use std::collections::hash_map::RandomState;
use std::fmt;
use std::hash::{BuildHasher, Hasher};
use std::time::Duration;

use goober_secrets::Secret;
use reqwest::header::{AUTHORIZATION, CONTENT_TYPE, HeaderName, HeaderValue, RETRY_AFTER};
use reqwest::{Client, Request, Response, StatusCode, redirect};
use serde_json::Value;
use tokio::time::{Instant, timeout_at};

use super::address::{Address, NoLookup};
use super::chatgpt;
use super::sse::Parser;
use super::{Chunk, ProviderError, ProviderId};

const ANTHROPIC: &str = "https://api.anthropic.com/v1/messages";
const OPENAI: &str = "https://api.openai.com/v1/chat/completions";
const FIREWORKS: &str = "https://api.fireworks.ai/inference/v1/chat/completions";
const CHATGPT: &str = "https://api.openai.com/v1/responses";

/// What comes after the address of a proxy.
const PROXY_CHAT: &str = "/v1/chat/completions";
const PROXY_MODELS: &str = "/v1/models";
const PROXY_ABOUT_MODELS: &str = "/v1/model/info";

/// What the address for a ChatGPT plan ends with, and where its list of models is.
const PLAN_CHAT: &str = "/v1/responses";
const PLAN_MODELS: &str = "/v1/models";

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

/// OpenAI has asked for none on a ChatGPT plan, where more requests of the same kind
/// only use up more of it.
const NEVER_AGAIN: Retry = Retry { times: 0, ..RETRY };

const CONNECT_TIMEOUT: Duration = Duration::from_secs(15);
/// The longest silence. A model can think for minutes before its first word.
const READ_TIMEOUT: Duration = Duration::from_secs(300);

/// What one reply may take in all, whatever is in it. Somebody who keeps sending
/// something that is no reply is never silent, and would hold up an agent for
/// ever. No real reply comes near these.
#[derive(Debug, Clone, Copy)]
struct Most {
    /// From the first attempt to the last byte.
    time: Duration,
    bytes: usize,
}

const MOST: Most = Most {
    time: Duration::from_secs(30 * 60),
    bytes: 16 << 20,
};

/// The same for a list of models.
const MOST_OF_A_LIST: Most = Most {
    time: Duration::from_secs(30),
    bytes: 1 << 20,
};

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
    most: Most,
}

/// A reply that has begun, and what is left for the rest of it.
pub(super) struct Begun {
    response: Response,
    until: Instant,
    room: usize,
}

impl Http {
    /// To a company, at the address that it has for everybody.
    pub(super) fn new(id: ProviderId) -> Result<Self, SetupError> {
        let url = match id {
            ProviderId::Anthropic => ANTHROPIC,
            ProviderId::OpenAi => OPENAI,
            ProviderId::Fireworks => FIREWORKS,
            ProviderId::ChatGpt => CHATGPT,
            // Has none that is the same for everybody, or is not asked like this.
            ProviderId::LiteLlm | ProviderId::ClaudePlan => return Err(SetupError),
        };
        Ok(Self {
            id,
            url: url.to_owned(),
            client: client(Names::OfTheWorld, true, READ_TIMEOUT)?,
            retry: match id {
                ProviderId::ChatGpt => NEVER_AGAIN,
                _ => RETRY,
            },
            most: MOST,
        })
    }

    /// To the proxy at the user's own address.
    pub(super) fn to_the_users(address: &Address) -> Result<Self, SetupError> {
        let names = if address.is_on_this_mac() {
            Names::OfThisMac
        } else {
            Names::OfTheWorld
        };
        Ok(Self {
            id: ProviderId::LiteLlm,
            url: address.as_str().to_owned() + PROXY_CHAT,
            client: client(names, address.is_encrypted(), READ_TIMEOUT)?,
            retry: RETRY,
            most: MOST,
        })
    }

    /// Talks to a server of a test on this machine, and waits less.
    #[cfg(test)]
    pub(super) fn stub(id: ProviderId, address: std::net::SocketAddr) -> Self {
        assert!(address.ip().is_loopback());
        let read_timeout = Duration::from_secs(2);
        Self {
            id,
            url: format!("http://{address}/stub"),
            client: client(Names::OfThisMac, false, read_timeout).expect("a client"),
            retry: RETRY,
            most: MOST,
        }
        .in_a_hurry()
    }

    /// OpenAI's part of a ChatGPT plan, played by a server of a test on this machine.
    /// It has the paths of the real one, and is sent nothing twice either.
    #[cfg(any(test, feature = "fake-provider"))]
    pub(super) fn chatgpt_on_this_mac(address: std::net::SocketAddr) -> Self {
        assert!(address.ip().is_loopback());
        Self {
            id: ProviderId::ChatGpt,
            url: format!("http://{address}{PLAN_CHAT}"),
            client: client(Names::OfThisMac, false, READ_TIMEOUT).expect("a client"),
            retry: NEVER_AGAIN,
            most: MOST,
        }
    }

    /// Waits less before it tries again.
    #[cfg(test)]
    pub(super) fn in_a_hurry(mut self) -> Self {
        self.retry.first_wait = Duration::from_millis(10);
        self.retry.longest_wait = Duration::from_secs(2);
        self
    }

    /// Puts up with less.
    #[cfg(test)]
    pub(super) fn at_most(mut self, time: Duration, bytes: usize) -> Self {
        self.most = Most { time, bytes };
        self
    }

    pub(super) fn id(&self) -> ProviderId {
        self.id
    }

    /// Returns once a reply begins. See
    /// [`ChatProvider::stream`](super::ChatProvider::stream) for what is sent
    /// again and what is not.
    pub(super) async fn send(&self, body: Vec<u8>, key: &Secret) -> Result<Begun, ProviderError> {
        let request = self.request(body, key)?;
        let until = Instant::now() + self.most.time;
        let response = timeout_at(until, self.tries(request)).await;
        Ok(Begun {
            response: response.unwrap_or(Err(ProviderError::TimedOut))?,
            until,
            room: self.most.bytes,
        })
    }

    async fn tries(&self, request: Request) -> Result<Response, ProviderError> {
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
        let mut request = self
            .client
            .post(&self.url)
            .header(CONTENT_TYPE, "application/json")
            .body(body);
        if let Some((name, value)) = auth(self.id, key)? {
            request = request.header(name, value);
        }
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
        Err(refusal(self.id, response).await)
    }

    /// The list of models that a proxy has, or OpenAI for a plan, as it came.
    pub(super) async fn list(&self, key: &Secret) -> Result<Vec<u8>, ProviderError> {
        let path = match self.id {
            ProviderId::ChatGpt => PLAN_MODELS,
            _ => PROXY_MODELS,
        };
        self.look_up(path, key).await
    }

    /// What a proxy knows about its models, as it sent it. Not every key may
    /// ask.
    pub(super) async fn about(&self, key: &Secret) -> Result<Vec<u8>, ProviderError> {
        self.look_up(PROXY_ABOUT_MODELS, key).await
    }

    /// Asked for once and read up to a size that no real one has.
    async fn look_up(&self, path: &str, key: &Secret) -> Result<Vec<u8>, ProviderError> {
        let base = self.url.strip_suffix(match self.id {
            ProviderId::ChatGpt => PLAN_CHAT,
            _ => PROXY_CHAT,
        });
        let url = base.ok_or(ProviderError::BadResponse)?.to_owned() + path;
        let mut request = self.client.get(url);
        if let Some((name, value)) = auth(self.id, key)? {
            request = request.header(name, value);
        }
        let request = request.build().map_err(|_| ProviderError::BadResponse)?;
        let reading = async {
            let mut response = self.attempt(request).await?;
            let mut body = Vec::new();
            while let Some(piece) = response.chunk().await.map_err(|err| broken(&err))? {
                if body.len() + piece.len() > MOST_OF_A_LIST.bytes {
                    return Err(ProviderError::BadResponse);
                }
                body.extend_from_slice(&piece);
            }
            Ok(body)
        };
        let done = tokio::time::timeout(MOST_OF_A_LIST.time, reading).await;
        done.unwrap_or(Err(ProviderError::TimedOut))
    }
}

/// Who says where a name leads.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Names {
    /// The system, for an address that a certificate has to prove.
    OfTheWorld,
    /// Nobody: see [`NoLookup`].
    OfThisMac,
}

/// The only place in Goober that makes an HTTP client.
fn client(names: Names, https_only: bool, read_timeout: Duration) -> Result<Client, SetupError> {
    let mut builder = Client::builder();
    if names == Names::OfThisMac {
        builder = builder.dns_resolver(NoLookup);
    }
    builder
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
/// marked, so that the HTTP client does not print it. None for a proxy that the
/// user said needs no key.
fn auth(id: ProviderId, key: &Secret) -> Result<Option<(HeaderName, HeaderValue)>, ProviderError> {
    let bad = |_| ProviderError::BadKey;
    let (name, mut value) = match id {
        // No key belongs to it, and it is never asked like this.
        ProviderId::ClaudePlan => return Err(ProviderError::BadKey),
        ProviderId::LiteLlm if key.expose().is_empty() => return Ok(None),
        ProviderId::Anthropic => (
            HeaderName::from_static("x-api-key"),
            HeaderValue::from_str(key.expose()).map_err(bad)?,
        ),
        ProviderId::OpenAi | ProviderId::Fireworks | ProviderId::LiteLlm | ProviderId::ChatGpt => {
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
    Ok(Some((name, value)))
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

async fn refusal(id: ProviderId, mut response: Response) -> ProviderError {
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
    let body: Value = serde_json::from_slice(&body).unwrap_or_default();
    let cause = match id {
        ProviderId::ChatGpt => return chatgpt::refusal(status.as_u16(), retry_after, &body),
        ProviderId::LiteLlm => Cause::of_a_proxy(&body),
        _ => Cause::of(&body),
    };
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
    /// The model is unknown, or the key may not use it.
    Model,
}

impl Cause {
    /// LiteLLM has words of its own beside those that it passes on. They are in
    /// `docs.litellm.ai/docs/proxy/error_reference` and `docs/exception_mapping`.
    pub(super) fn of_a_proxy(body: &Value) -> Option<Self> {
        let error = body.get("error")?;
        let text = |name| error.get(name).and_then(Value::as_str).unwrap_or_default();
        let kind = text("type");
        if kind == "budget_exceeded" {
            return Some(Self::Billing);
        }
        if text("message").contains("ContextWindowExceededError") {
            return Some(Self::ContextFull);
        }
        if kind.ends_with("_model_access_denied") || text("param") == "model" {
            return Some(Self::Model);
        }
        Self::of(body)
    }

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
        (400 | 403 | 404, Some(Cause::Model)) | (404, _) => ProviderError::ModelNotFound,
        (401 | 403, _) => ProviderError::Auth,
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
        Some(Cause::Model) => ProviderError::ModelNotFound,
        None => ProviderError::Interrupted,
    }
}

/// The same from a proxy. It has begun with a good status by then, so it writes
/// the one it would have given into `error.code`, as a text.
pub(super) fn in_stream_of_a_proxy(body: &Value) -> ProviderError {
    let cause = Cause::of_a_proxy(body);
    let code = body.pointer("/error/code");
    let status = code
        .and_then(Value::as_str)
        .and_then(|code| code.parse().ok())
        .or_else(|| code.and_then(Value::as_u64)?.try_into().ok())
        .and_then(|code: u16| StatusCode::from_u16(code).ok())
        .filter(|status| status.is_client_error() || status.is_server_error());
    match status {
        Some(status) => by_status(status, None, cause),
        None => in_stream(body),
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
    fn end(&mut self, out: &mut VecDeque<Chunk>);

    /// Whether anything that came so far shows a model at work, or could. Such a
    /// request is paid for, also when it ends with an error and nobody has read a word.
    /// Thinking is never a chunk, so only the decoder sees it.
    fn may_have_begun(&self) -> bool;

    /// Whether all that came so far shows for certain that a plan has paid.
    fn on_plan(&self) -> bool {
        false
    }
}

/// A reply on its way in.
pub(super) struct HttpStream {
    /// None once the last chunk is known. Dropping it closes the connection.
    response: Option<Response>,
    until: Instant,
    /// How many more bytes are taken.
    room: usize,
    parser: Parser,
    decoder: Box<dyn Decoder>,
    ready: VecDeque<Chunk>,
}

impl HttpStream {
    pub(super) fn new(begun: Begun, decoder: Box<dyn Decoder>) -> Self {
        Self {
            response: Some(begun.response),
            until: begun.until,
            room: begun.room,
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
            match timeout_at(self.until, response.chunk()).await {
                // The time is looked at as well because it is never up for
                // somebody who always has something to send.
                Ok(Ok(Some(piece))) if Instant::now() < self.until => self.read(&piece),
                Ok(Ok(Some(_))) | Err(_) => {
                    self.ready.push_back(Chunk::Error(ProviderError::TimedOut));
                }
                Ok(Ok(None)) => self.decoder.end(&mut self.ready),
                Ok(Err(err)) => self.ready.push_back(Chunk::Error(match broken(&err) {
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

    pub(super) fn on_plan(&self) -> bool {
        self.decoder.on_plan()
    }

    pub(super) fn may_have_begun(&self) -> bool {
        self.decoder.may_have_begun()
    }

    fn read(&mut self, piece: &[u8]) {
        let room = self.room.checked_sub(piece.len());
        self.room = room.unwrap_or(0);
        let events = room.and_then(|_| self.parser.push(piece).ok());
        let Some(events) = events else {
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
