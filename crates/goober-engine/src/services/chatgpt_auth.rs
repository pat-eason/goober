//! Signing in with ChatGPT: the engine's side.
//!
//! The engine holds the sign-in because it alone holds the Keychain: the code,
//! the verifier and the tokens never cross the socket. What crosses it:
//!
//! - `chatgpt.sign_in_notice`: the notice about training and credits, and a
//!   ticket. Without a ticket no sign-in begins, and a ticket is good once, for
//!   30 minutes. So the app has to have asked for the notice first.
//! - `chatgpt.sign_in_start`: takes a ticket, opens the port on 127.0.0.1 and
//!   answers with the address for the browser, which holds `state` and `nonce`.
//!   The app's main process calls it after the user's click and keeps the
//!   address from the page. A second start while one is open gets the same
//!   address.
//! - `chatgpt.sign_in_cancel`: ends the open sign-in, whatever it is doing.
//!   Answers when its port is closed and nothing of it is in the Keychain.
//! - `chatgpt.sign_in_state`: signed out, waiting or signed in, the account's
//!   name, why the last sign-in failed, as codes, and what there is to say about
//!   an account that has to sign in again, or has signed out.
//!
//! A sign-in ends with the right callback, Cancel, a sign-out, the end of the
//! engine or after five minutes. The account is stored only after every check
//! passed, by [`chatgpt_tokens`](super::chatgpt_tokens), which has it from then
//! on. Logs and errors have codes and durations, nothing else.

use std::collections::VecDeque;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

use goober_chatgpt_auth::{Account, AuthError, Window};
use goober_protocol::chatgpt_auth::{
    ChatGptNotice, SignInAddress, SignInCancelled, SignInNotice, SignInPhase, SignInStart,
    SignInState,
};
use goober_protocol::message::{Empty, ErrorBody};
use goober_secrets::{Secret, SecretError};
use subtle::ConstantTimeEq;
use zeroize::Zeroizing;

use crate::Secrets;
use crate::connection::AppOrigin;
use crate::registry::Registry;
use crate::services::Context;
use crate::services::chatgpt_tokens::{Attempt, ChatGptTokens, Fate, NotAdopted};
use crate::services::workspace::WorkspaceError;

/// How long the port is open.
pub const WINDOW: Duration = Duration::from_secs(5 * 60);

/// How long a ticket for the notice is good.
const TICKET_LIFE: Duration = Duration::from_secs(30 * 60);

/// Tickets that are kept. With one more, the oldest is forgotten.
const TICKETS: usize = 16;

#[derive(Clone)]
struct ChatGptAuth {
    inner: Arc<Inner>,
}

struct Inner {
    secrets: Secrets,
    tokens: ChatGptTokens,
    window: Mutex<Duration>,
    tickets: Mutex<VecDeque<(Secret, Instant)>>,
    state: Mutex<State>,
    /// One start at a time, so that two clicks open one window.
    starting: tokio::sync::Mutex<()>,
}

#[derive(Default)]
struct State {
    open: Option<Open>,
    /// Why the last sign-in failed: Goober's code and OpenAI's.
    failed: Option<(&'static str, Option<String>)>,
}

struct Open {
    attempt: Attempt,
    address: Secret,
}

pub(super) fn register(registry: &mut Registry, context: &Context) {
    let auth = ChatGptAuth {
        inner: Arc::new(Inner {
            secrets: context.secrets.clone(),
            tokens: context.chatgpt.clone(),
            window: Mutex::new(WINDOW),
            tickets: Mutex::default(),
            state: Mutex::default(),
            starting: tokio::sync::Mutex::new(()),
        }),
    };
    let it = auth.clone();
    registry.method(
        "chatgpt.sign_in_notice",
        move |origin: AppOrigin, _: Empty| {
            let it = it.clone();
            async move { Ok::<_, ErrorBody>(it.notice(&origin)) }
        },
    );
    let it = auth.clone();
    registry.method(
        "chatgpt.sign_in_start",
        move |origin: AppOrigin, params: SignInStart| {
            let it = it.clone();
            async move { it.start(&origin, params).await.map_err(ErrorBody::from) }
        },
    );
    let it = auth.clone();
    registry.method(
        "chatgpt.sign_in_cancel",
        move |origin: AppOrigin, _: Empty| {
            let it = it.clone();
            async move { Ok::<_, ErrorBody>(it.cancel(&origin).await) }
        },
    );
    let it = auth.clone();
    registry.method("chatgpt.sign_in_state", move |_: AppOrigin, _: Empty| {
        let it = it.clone();
        async move { it.state().await.map_err(ErrorBody::from) }
    });
    #[cfg(feature = "test-providers")]
    fake::register(registry, auth);
}

impl ChatGptAuth {
    fn notice(&self, _origin: &AppOrigin) -> SignInNotice {
        let ticket = ticket();
        let text = ticket.expose().to_owned();
        let mut tickets = lock(&self.inner.tickets);
        tickets.retain(|(_, made)| made.elapsed() < TICKET_LIFE);
        while tickets.len() >= TICKETS {
            tickets.pop_front();
        }
        tickets.push_back((ticket, Instant::now()));
        SignInNotice {
            ticket: text,
            training: ChatGptNotice::TRAINING.to_owned(),
            credits: ChatGptNotice::CREDITS.to_owned(),
            usage_page: ChatGptNotice::USAGE_PAGE.to_owned(),
        }
    }

    /// Take a ticket for the notice, once.
    fn take_ticket(&self, given: &str) -> bool {
        let mut tickets = lock(&self.inner.tickets);
        tickets.retain(|(_, made)| made.elapsed() < TICKET_LIFE);
        let at = tickets
            .iter()
            .position(|(it, _)| bool::from(it.expose().as_bytes().ct_eq(given.as_bytes())));
        at.and_then(|at| tickets.remove(at)).is_some()
    }

    async fn start(
        &self,
        _origin: &AppOrigin,
        params: SignInStart,
    ) -> Result<SignInAddress, WorkspaceError> {
        let on = self.inner.tokens.check_on().await;
        on.map_err(|no| WorkspaceError::refused(no.code(), no.text()))?;
        if !self.take_ticket(&params.ticket) {
            return Err(WorkspaceError::refused(
                "chatgpt_notice_not_shown",
                "show the notice about ChatGPT plans first, then sign in",
            ));
        }
        let _one = self.inner.starting.lock().await;
        let tokens = &self.inner.tokens;
        let open = lock(&self.inner.state)
            .open
            .as_ref()
            .map(|open| (open.attempt.clone(), address(&open.address)));
        if let Some((attempt, address)) = open {
            if tokens.is_open(&attempt) {
                return Ok(address);
            }
            // It has just ended, and its port is about to close.
            tokens.closed(&attempt).await;
        }
        let secrets = self.inner.secrets.clone();
        let host = blocking(move || goober_chatgpt_auth::host_id(&*secrets)).await?;
        // From here on a sign-out or Cancel ends this sign-in, also before it
        // has a port.
        let (attempt, known) = tokens.begin().await.map_err(|_| keychain())?;
        let window = match Window::open(tokens.endpoints(), &host, known).await {
            Ok(window) => window,
            Err(err) => {
                tokens.give_up(&attempt);
                tokens.set_closed(&attempt);
                tokens.set_fate(&attempt, Fate::None);
                return Err(refused(&err));
            }
        };
        if !tokens.is_open(&attempt) {
            // Ended before anybody could see it. The port closes here.
            drop(window);
            tokens.set_closed(&attempt);
            tokens.set_fate(&attempt, Fate::None);
            return Err(refused(&AuthError::Cancelled));
        }
        let answer = address(window.address());
        {
            let mut state = lock(&self.inner.state);
            state.failed = None;
            state.open = Some(Open {
                attempt: attempt.clone(),
                address: Secret::new(window.address().expose().to_owned()),
            });
        }
        let life = *lock(&self.inner.window);
        tracing::info!(attempt = attempt.number, "chatgpt sign-in opened");
        tokio::spawn(self.clone().run(window, life, attempt));
        Ok(answer)
    }

    /// The rest of one sign-in, in a task of its own. If the engine ends, the
    /// task is dropped and with it the port.
    async fn run(self, window: Window, life: Duration, attempt: Attempt) {
        let tokens = &self.inner.tokens;
        let began = Instant::now();
        let ended = tokio::select! {
            // In this order, so that a code which comes at the moment of a
            // Cancel is not used.
            biased;
            () = tokens.over(&attempt) => Err(AuthError::Cancelled),
            arrived = window.wait() => Ok(arrived),
            () = tokio::time::sleep(life) => Err(AuthError::TimedOut),
        };
        // The port is closed.
        let arrived = match ended {
            Ok(arrived) => arrived,
            Err(err) => {
                tokens.give_up(&attempt);
                self.end(&attempt, began, Err(err));
                return tokens.set_fate(&attempt, Fate::None);
            }
        };
        let _busy = tokens.busy();
        let mut exchange = Box::pin(arrived.exchange());
        let account = tokio::select! {
            // In this order: what has come is not lost, and whether it still
            // counts is seen when it is stored.
            biased;
            account = &mut exchange => account,
            () = tokens.over(&attempt) => {
                self.end(&attempt, began, Err(AuthError::Cancelled));
                // The code may be at OpenAI already. What it brings is waited
                // for, so that it can be revoked.
                let fate = self.fate(exchange.await.map(Box::new)).await;
                return tokens.set_fate(&attempt, fate);
            }
        };
        let not = match account {
            Ok(account) => match tokens.adopt(&attempt, Box::new(account)).await {
                Ok(()) => return self.end(&attempt, began, Ok(())),
                Err(not) => not,
            },
            Err(error) => {
                tokens.give_up(&attempt);
                NotAdopted {
                    error,
                    account: None,
                }
            }
        };
        self.end(&attempt, began, Err(not.error.clone()));
        let fate = self.fate(not.account.ok_or(not.error)).await;
        tokens.set_fate(&attempt, fate);
    }

    /// Get rid of the account of a sign-in that is over, if it brought one.
    async fn fate(&self, account: Result<Box<Account>, AuthError>) -> Fate {
        match account {
            Ok(mut account) => match account.take_refresh_token() {
                Some(token) => self.inner.tokens.let_go(&account.client_id, token).await,
                None => Fate::Unsure,
            },
            // OpenAI has given no tokens: it was not asked, or it said no.
            Err(
                AuthError::Denied
                | AuthError::Provider(_)
                | AuthError::CallbackMalformed
                | AuthError::ClientIdMissing
                | AuthError::ClientIdChanged
                | AuthError::TokenRefused(_)
                | AuthError::Client,
            ) => Fate::None,
            Err(_) => Fate::Unsure,
        }
    }

    /// The port is closed and the account is stored, or nothing is.
    fn end(&self, attempt: &Attempt, began: Instant, result: Result<(), AuthError>) {
        let duration_ms = u64::try_from(began.elapsed().as_millis()).unwrap_or(u64::MAX);
        let code = result.as_ref().map_or_else(AuthError::code, |()| "ok");
        let number = attempt.number;
        tracing::info!(attempt = number, duration_ms, code, "chatgpt sign-in ended");
        {
            let mut state = lock(&self.inner.state);
            let open = state.open.as_ref();
            if open.is_some_and(|open| open.attempt.number == number) {
                state.open = None;
            }
            let failed = |err: AuthError| (err.code(), err.provider_code().map(str::to_owned));
            state.failed = result.err().map(failed);
        }
        self.inner.tokens.set_closed(attempt);
    }

    async fn cancel(&self, _origin: &AppOrigin) -> SignInCancelled {
        SignInCancelled {
            cancelled: self.inner.tokens.cancel().await,
        }
    }

    async fn state(&self) -> Result<SignInState, WorkspaceError> {
        let account = self.inner.tokens.view().await.map_err(|_| keychain())?;
        let state = lock(&self.inner.state);
        let phase = match (&state.open, account.signed_in) {
            (Some(_), _) => SignInPhase::Waiting,
            (None, true) => SignInPhase::SignedIn,
            (None, false) => SignInPhase::SignedOut,
        };
        Ok(SignInState {
            phase,
            account: account.label,
            again: account.again,
            notice: account.notice,
            signed_out: account.signed_out,
            error: state.failed.as_ref().map(|(code, _)| (*code).to_owned()),
            provider_code: state.failed.as_ref().and_then(|(_, it)| it.clone()),
        })
    }
}

/// The answer of a start. A copy that overwrites itself.
fn address(address: &Secret) -> SignInAddress {
    SignInAddress {
        address: Zeroizing::new(address.expose().to_owned()),
    }
}

/// 32 random bytes as hex.
fn ticket() -> Secret {
    let mut bytes = Zeroizing::new([0_u8; 32]);
    getrandom::fill(bytes.as_mut()).expect("the operating system provides randomness");
    Secret::new(bytes.iter().map(|b| format!("{b:02x}")).collect())
}

fn refused(err: &AuthError) -> WorkspaceError {
    let message = match err {
        AuthError::Listener => "no port on this Mac could be opened for the sign-in",
        _ => "the sign-in with ChatGPT did not work",
    };
    WorkspaceError::refused(err.code(), message)
}

fn keychain() -> WorkspaceError {
    WorkspaceError::refused(
        "chatgpt_keychain",
        "the place where keys are kept did not allow this",
    )
}

/// The Keychain may ask the user something first, so this can take any time.
async fn blocking<T: Send + 'static>(
    job: impl FnOnce() -> Result<T, SecretError> + Send + 'static,
) -> Result<T, WorkspaceError> {
    let failed = |code: &'static str| {
        tracing::warn!(code, "could not use the place where keys are kept");
        keychain()
    };
    match tokio::task::spawn_blocking(job).await {
        Ok(done) => done.map_err(|err| failed(err.code())),
        Err(_) => Err(failed("secret_store_failed")),
    }
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    // What is behind it is whole at every step.
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

/// For tests: a stub authorization server instead of OpenAI's, a shorter window
/// and less patience. Only in builds with `test-providers`.
#[cfg(feature = "test-providers")]
mod fake {
    use std::net::{Ipv4Addr, SocketAddr};

    use goober_chatgpt_auth::Endpoints;
    use serde::Deserialize;

    use super::*;

    #[derive(Deserialize)]
    #[serde(deny_unknown_fields)]
    struct Stub {
        port: u16,
        window_ms: Option<u64>,
        /// For the answer to a renewal or a revocation.
        patience_ms: Option<u64>,
        /// Before a sign-out or Cancel answers with what it knows.
        wait_ms: Option<u64>,
    }

    pub(super) fn register(registry: &mut Registry, auth: ChatGptAuth) {
        registry.method("fake_chatgpt.stub", move |_: AppOrigin, params: Stub| {
            let address = SocketAddr::from((Ipv4Addr::LOCALHOST, params.port));
            let mut stub = Endpoints::stub(address);
            if let Some(ms) = params.patience_ms {
                stub = stub.with_patience(Duration::from_millis(ms));
            }
            let wait = params.wait_ms.map(Duration::from_millis);
            auth.inner.tokens.use_stub(stub, wait);
            if let Some(ms) = params.window_ms {
                *lock(&auth.inner.window) = Duration::from_millis(ms);
            }
            async { Ok::<_, ErrorBody>(Empty {}) }
        });
    }
}
