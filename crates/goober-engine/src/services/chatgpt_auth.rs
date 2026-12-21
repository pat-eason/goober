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
//! - `chatgpt.sign_in_cancel`: closes the open sign-in.
//! - `chatgpt.sign_in_state`: signed out, waiting or signed in, the account's
//!   name, and why the last sign-in failed, as codes.
//!
//! A sign-in ends with the right callback, Cancel, the end of the engine or
//! after five minutes. The account is stored in the Keychain only after every
//! check passed. Logs and errors have codes and durations, nothing else.
//! Refreshing and signing out come later.

use std::collections::VecDeque;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

use goober_chatgpt_auth::{ACCOUNT, AuthError, Endpoints, Entry, Known, Window};
use goober_protocol::chatgpt_auth::{
    ChatGptNotice, SignInAddress, SignInCancelled, SignInNotice, SignInPhase, SignInStart,
    SignInState,
};
use goober_protocol::message::{Empty, ErrorBody};
use goober_secrets::{Secret, SecretError};
use subtle::ConstantTimeEq;
use tokio::sync::oneshot;
use zeroize::Zeroizing;

use crate::Secrets;
use crate::connection::AppOrigin;
use crate::registry::Registry;
use crate::services::Context;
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
    endpoints: Mutex<Endpoints>,
    window: Mutex<Duration>,
    tickets: Mutex<VecDeque<(Secret, Instant)>>,
    state: Mutex<State>,
    /// One start at a time, so that two clicks open one window.
    starting: tokio::sync::Mutex<()>,
}

#[derive(Default)]
struct State {
    /// Grows with each sign-in that opens.
    attempts: u64,
    open: Option<Open>,
    /// The account in the Keychain. None until it was read.
    known: Option<Option<Known>>,
    /// Why the last sign-in failed: Goober's code and OpenAI's.
    failed: Option<(&'static str, Option<String>)>,
}

struct Open {
    attempt: u64,
    address: Secret,
    cancel: Option<oneshot::Sender<()>>,
}

pub(super) fn register(registry: &mut Registry, context: &Context) {
    let auth = ChatGptAuth {
        inner: Arc::new(Inner {
            secrets: context.secrets.clone(),
            endpoints: Mutex::new(Endpoints::openai()),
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
            async move { Ok::<_, ErrorBody>(it.cancel(&origin)) }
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
        if !self.take_ticket(&params.ticket) {
            return Err(WorkspaceError::refused(
                "chatgpt_notice_not_shown",
                "show the notice about ChatGPT plans first, then sign in",
            ));
        }
        let _one = self.inner.starting.lock().await;
        if let Some(open) = &lock(&self.inner.state).open {
            return Ok(address(&open.address));
        }
        let secrets = self.inner.secrets.clone();
        let (host, known) = blocking(move || {
            let host = goober_chatgpt_auth::host_id(&*secrets)?;
            Ok((host, known(&secrets)?))
        })
        .await?;
        let endpoints = lock(&self.inner.endpoints).clone();
        let window = Window::open(endpoints, &host, known.clone())
            .await
            .map_err(|err| refused(&err))?;
        let (cancel, cancelled) = oneshot::channel();
        let answer = address(window.address());
        let attempt = {
            let mut state = lock(&self.inner.state);
            state.attempts += 1;
            state.failed = None;
            state.known = Some(known);
            state.open = Some(Open {
                attempt: state.attempts,
                address: Secret::new(window.address().expose().to_owned()),
                cancel: Some(cancel),
            });
            state.attempts
        };
        let life = *lock(&self.inner.window);
        tracing::info!(attempt, "chatgpt sign-in opened");
        tokio::spawn(self.clone().run(window, cancelled, life, attempt));
        Ok(answer)
    }

    /// The rest of one sign-in, in a task of its own. If the engine ends, the
    /// task is dropped and with it the port.
    async fn run(
        self,
        window: Window,
        mut cancelled: oneshot::Receiver<()>,
        life: Duration,
        attempt: u64,
    ) {
        let began = Instant::now();
        let arrived = tokio::select! {
            arrived = window.wait() => arrived,
            _ = &mut cancelled => return self.end(attempt, began, Err(AuthError::Cancelled)),
            () = tokio::time::sleep(life) => return self.end(attempt, began, Err(AuthError::TimedOut)),
        };
        // The port is closed. Cancel still counts until the account is stored.
        let account = tokio::select! {
            account = arrived.exchange() => account,
            _ = &mut cancelled => Err(AuthError::Cancelled),
        };
        let stored = match account {
            Ok(account)
                if matches!(
                    cancelled.try_recv(),
                    Err(oneshot::error::TryRecvError::Empty)
                ) =>
            {
                let secrets = self.inner.secrets.clone();
                blocking(move || {
                    secrets.set(ACCOUNT, &account.entry())?;
                    Ok(account.known())
                })
                .await
                .map_err(|_| AuthError::Keychain("keychain"))
            }
            Ok(_) => Err(AuthError::Cancelled),
            Err(err) => Err(err),
        };
        self.end(attempt, began, stored);
    }

    fn end(&self, attempt: u64, began: Instant, result: Result<Known, AuthError>) {
        let duration_ms = u64::try_from(began.elapsed().as_millis()).unwrap_or(u64::MAX);
        let mut state = lock(&self.inner.state);
        if state
            .open
            .as_ref()
            .is_some_and(|open| open.attempt == attempt)
        {
            state.open = None;
        }
        match result {
            Ok(known) => {
                tracing::info!(attempt, duration_ms, code = "ok", "chatgpt sign-in ended");
                state.known = Some(Some(known));
                state.failed = None;
            }
            Err(err) => {
                tracing::info!(
                    attempt,
                    duration_ms,
                    code = err.code(),
                    "chatgpt sign-in ended"
                );
                state.failed = Some((err.code(), err.provider_code().map(str::to_owned)));
            }
        }
    }

    fn cancel(&self, _origin: &AppOrigin) -> SignInCancelled {
        let cancel = lock(&self.inner.state)
            .open
            .as_mut()
            .and_then(|open| open.cancel.take());
        SignInCancelled {
            cancelled: cancel.is_some_and(|cancel| cancel.send(()).is_ok()),
        }
    }

    async fn state(&self) -> Result<SignInState, WorkspaceError> {
        let read = lock(&self.inner.state).known.is_none();
        if read {
            let secrets = self.inner.secrets.clone();
            let known = blocking(move || known(&secrets)).await?;
            let mut state = lock(&self.inner.state);
            if state.known.is_none() {
                state.known = Some(known);
            }
        }
        let state = lock(&self.inner.state);
        let account = state.known.clone().flatten();
        let phase = match (&state.open, &account) {
            (Some(_), _) => SignInPhase::Waiting,
            (None, Some(_)) => SignInPhase::SignedIn,
            (None, None) => SignInPhase::SignedOut,
        };
        Ok(SignInState {
            phase,
            account: account.and_then(|it| it.label),
            error: state.failed.as_ref().map(|(code, _)| (*code).to_owned()),
            provider_code: state.failed.as_ref().and_then(|(_, it)| it.clone()),
        })
    }
}

/// Whose sign-in is in the Keychain.
fn known(secrets: &Secrets) -> Result<Option<Known>, SecretError> {
    Ok(match goober_chatgpt_auth::entry(&**secrets)? {
        Some(Entry::SignedIn(account)) => Some(account.known()),
        Some(Entry::Ended(_)) | None => None,
    })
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

/// The Keychain may ask the user something first, so this can take any time.
async fn blocking<T: Send + 'static>(
    job: impl FnOnce() -> Result<T, SecretError> + Send + 'static,
) -> Result<T, WorkspaceError> {
    let failed = |code: &'static str| {
        tracing::warn!(code, "could not use the place where keys are kept");
        WorkspaceError::refused(
            "chatgpt_keychain",
            "the place where keys are kept did not allow this",
        )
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

/// For tests: a stub authorization server instead of OpenAI's, and a shorter
/// window. Only in builds with `test-providers`.
#[cfg(feature = "test-providers")]
mod fake {
    use std::net::{Ipv4Addr, SocketAddr};

    use serde::Deserialize;

    use super::*;

    #[derive(Deserialize)]
    #[serde(deny_unknown_fields)]
    struct Stub {
        port: u16,
        window_ms: Option<u64>,
    }

    pub(super) fn register(registry: &mut Registry, auth: ChatGptAuth) {
        registry.method("fake_chatgpt.stub", move |_: AppOrigin, params: Stub| {
            let address = SocketAddr::from((Ipv4Addr::LOCALHOST, params.port));
            *lock(&auth.inner.endpoints) = Endpoints::stub(address);
            if let Some(ms) = params.window_ms {
                *lock(&auth.inner.window) = Duration::from_millis(ms);
            }
            async { Ok::<_, ErrorBody>(Empty {}) }
        });
    }
}
