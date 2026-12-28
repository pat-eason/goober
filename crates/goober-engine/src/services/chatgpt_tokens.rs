//! Staying signed in with ChatGPT, and signing out for good.
//!
//! This service has the account: in memory, and in its one entry of the
//! Keychain. [`chatgpt_auth`](super::chatgpt_auth) brings an account at the end
//! of a sign-in. Whoever sends a request on the user's plan asks for
//! [`ChatGptTokens::access`], and says with [`ChatGptTokens::refused`] when OpenAI
//! answered 401 to it.
//!
//! **Sign-out and Cancel win.** What is true is in [`State`], behind one lock
//! that nobody holds while they wait for anything. Whatever changes who is
//! signed in begins a new *generation* there. A renewal remembers the generation
//! that it began in, and its answer changes the state only in the same locked
//! step that finds this generation still there. A sign-in has the same in its
//! *attempt*, which Cancel, a sign-out and the time limit take away. An answer
//! that comes too late is revoked, or dropped, and never stored.
//!
//! **The Keychain follows the state**, and not the other way round.
//! [`ChatGptTokens::write_down`] writes what the state says at that moment, and
//! again when the state has changed while it wrote. One thread at a time does
//! so. So a write that hangs, such as in a question of macOS, can not bring back
//! what a sign-out has ended meanwhile: the same thread deletes it after that.
//!
//! **A refresh token is sent once.** It is moved out of the state to be sent, so
//! there is one renewal at a time and nothing left for a second one. And it is
//! taken out of the Keychain before that: from then on the entry says that a
//! renewal was not finished. A Goober that stops in the middle, whether before or
//! after OpenAI has changed the token, asks for a sign-in at its next start.
//!
//! Nothing here begins by itself or tries again by itself. Tokens are renewed
//! when somebody asks for one that is about to end, or that OpenAI refused.
//! Logs have codes and durations, nothing else.

use std::mem;
use std::sync::{Arc, Mutex, MutexGuard, OnceLock, PoisonError};
use std::time::{Duration, Instant};

use goober_chatgpt_auth::{
    ACCOUNT, Account, AuthError, Ended, Endpoints, Entry, Known, NotRenewed, Over, Renewed, now,
};
use goober_protocol::chatgpt_tokens::{
    ChatGptPlanEnabled, ChatGptTrouble, ChatGptWords, Revocation, SetChatGptPlan, SignInAgain,
    SignInOver, SignedOut,
};
use goober_protocol::message::{Empty, ErrorBody};
use goober_secrets::{Secret, SecretError};
use goober_store::Actor;
use serde_json::json;
use tokio::sync::watch;
use tokio::time::timeout;

use crate::connection::AppOrigin;
use crate::database::Database;
use crate::registry::Registry;
use crate::services::{chat, settings};
use crate::settings_registry::CHATGPT_ENABLED;
use crate::{Secrets, services::Context};

/// An access token is renewed when it is good for less than this many seconds,
/// or for less than half of its time if that is shorter.
const EARLY: u64 = 5 * 60;

/// How long a sign-out waits for OpenAI and the Keychain before it answers with
/// what it knows by then.
const SIGN_OUT_WAIT: Duration = Duration::from_secs(10);

/// How long an engine that ends waits for what is on its way. What is lost by
/// then is not lost silently: the Keychain's entry says so already.
const GOODBYE: Duration = Duration::from_secs(5);

/// The account that is signed in with ChatGPT. Copies are the same.
#[derive(Clone)]
pub struct ChatGptTokens {
    inner: Arc<Inner>,
}

struct Inner {
    database: Database,
    secrets: Secrets,
    endpoints: Mutex<Endpoints>,
    sign_out_wait: Mutex<Duration>,
    state: Mutex<State>,
    /// Counts the changes of `state` and of every [`Slot`], for whoever waits.
    changes: watch::Sender<u64>,
    /// Held by the one thread that uses the account's entry in the Keychain.
    keychain: Arc<tokio::sync::Mutex<()>>,
    /// Counts the tasks that an engine should not end in the middle of.
    busy: watch::Sender<usize>,
}

#[derive(Default)]
struct State {
    account: Held,
    /// Grows whenever somebody signs in or out, or a sign-in ends.
    generation: u64,
    /// The number of the tokens in `account`, and the last one given out.
    set: u64,
    sets: u64,
    /// These tokens came after OpenAI had refused the ones before.
    after_refusal: bool,
    renewal: Option<Renewal>,

    /// The sign-in that may still store its account. None once it did, was
    /// cancelled or took too long.
    attempt: Option<Attempt>,
    attempts: u64,
    /// The last one that was cancelled or signed out of. Its port and what it
    /// wrote can still be there for a moment.
    ending: Option<Attempt>,

    /// Whoever was given a token before this grew last has to stop: the user has signed
    /// out, or somebody else is signed in now.
    sign_outs: u64,
    /// A sign-out that is still being told to OpenAI.
    leaving: Option<Slot<SignedOut>>,
    /// What came of the last one.
    left: Option<Revocation>,

    /// Grows with each change of what the Keychain should say.
    revision: u64,
    /// The one that the Keychain has.
    written: Option<u64>,
    /// The Keychain refused the last write.
    refused: bool,
    /// The set whose refresh token is in the Keychain.
    on_disk: Option<u64>,
}

/// Who is signed in.
#[derive(Default)]
enum Held {
    /// The Keychain was not asked yet.
    #[default]
    Unread,
    Nobody,
    SignedIn(Box<Account>),
    Ended(Ended),
}

/// A place for one result that several may wait for.
struct Slot<T>(Arc<OnceLock<T>>);

impl<T> Default for Slot<T> {
    fn default() -> Self {
        Self(Arc::default())
    }
}

impl<T> Clone for Slot<T> {
    fn clone(&self) -> Self {
        Self(Arc::clone(&self.0))
    }
}

/// What became of tokens that came, or may have come, when nobody wanted them
/// any more.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Fate {
    /// There are none.
    None,
    Revoked,
    /// OpenAI may still have them on its list.
    Unsure,
}

/// One trade of the refresh token.
#[derive(Clone)]
struct Renewal {
    generation: u64,
    result: Slot<Result<(), NoAccess>>,
    /// Set when it came too late.
    fate: Slot<Fate>,
}

/// What a renewal takes out of the state.
struct Taken {
    client_id: String,
    refresh_token: Secret,
    obtained_at: u64,
    set: u64,
    after_refusal: bool,
}

/// What a sign-out ends.
struct Gone {
    held: Held,
    renewal: Option<Renewal>,
    attempt: Option<Attempt>,
    leaving: Option<Slot<SignedOut>>,
}

/// One sign-in, from its start until its account is stored or it is over.
#[derive(Clone)]
pub(super) struct Attempt {
    pub(super) number: u64,
    /// Set once its port is closed and nothing of it can reach the Keychain.
    closed: Slot<()>,
    /// Set when it ended without an account.
    fate: Slot<Fate>,
}

/// A sign-in whose account was not stored.
pub(super) struct NotAdopted {
    pub(super) error: AuthError,
    /// Give its token to [`ChatGptTokens::let_go`].
    pub(super) account: Option<Box<Account>>,
}

/// What the app may know.
pub(super) struct View {
    pub(super) signed_in: bool,
    pub(super) label: Option<String>,
    pub(super) again: Option<SignInAgain>,
    pub(super) notice: Option<String>,
    pub(super) signed_out: Option<SignedOut>,
}

/// A token for requests on the user's plan.
pub struct Access {
    token: Secret,
    generation: u64,
    set: u64,
    sign_outs: u64,
    tokens: ChatGptTokens,
}

impl Access {
    /// For the header of one request. It says whose request that is.
    pub fn token(&self) -> &Secret {
        &self.token
    }

    /// The number of the sign-in that this is from, see [`ChatGptTokens::sign_in`].
    pub(super) fn sign_in(&self) -> u64 {
        self.generation
    }

    /// Returns when the user signs out, or when somebody else signs in. A request that
    /// is still running then has to stop.
    pub async fn signed_out(&self) {
        let gone = |state: &State| (state.sign_outs != self.sign_outs).then_some(());
        self.tokens.until(gone).await;
    }
}

impl std::fmt::Debug for Access {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "Access {{ set: {} }}", self.set)
    }
}

/// Why there is no token for a request.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NoAccess {
    /// The user has switched agents on a ChatGPT plan off.
    Off,
    SignedOut,
    SignInAgain(SignInOver),
    /// OpenAI could not be reached. The sign-in is as good as before.
    Unreachable,
    Keychain,
    /// Whether it is switched on could not be read.
    Trouble,
}

impl NoAccess {
    /// What an agent is held back with then.
    pub fn trouble(self) -> ChatGptTrouble {
        match self {
            Self::Off => ChatGptTrouble::ChatgptOff,
            Self::SignedOut => ChatGptTrouble::ChatgptSignedOut,
            Self::SignInAgain(_) => ChatGptTrouble::ChatgptSignInAgain,
            Self::Unreachable => ChatGptTrouble::ChatgptUnreachable,
            Self::Keychain => ChatGptTrouble::ChatgptKeychain,
            Self::Trouble => ChatGptTrouble::ChatgptSettingUnread,
        }
    }

    /// Stable machine-readable code.
    pub fn code(self) -> &'static str {
        self.trouble().as_str()
    }

    /// What the user reads.
    pub fn text(self) -> &'static str {
        match self {
            Self::Off => ChatGptWords::OFF,
            Self::SignedOut => ChatGptWords::SIGNED_OUT,
            Self::SignInAgain(over) => over.text(),
            Self::Unreachable => ChatGptWords::UNREACHABLE,
            Self::Keychain => ChatGptWords::KEYCHAIN,
            Self::Trouble => ChatGptWords::TROUBLE,
        }
    }
}

fn reason(over: Over) -> SignInOver {
    match over {
        Over::Lapsed => SignInOver::Lapsed,
        Over::Unfinished => SignInOver::Unfinished,
        Over::Reused => SignInOver::Reused,
        Over::Disconnected => SignInOver::Disconnected,
    }
}

impl State {
    /// Somebody else is signed in now, or nobody. Every answer that is still on
    /// its way is late from here on.
    fn turn(&mut self, account: Held) -> Held {
        self.generation += 1;
        self.revision += 1;
        self.renewal = None;
        self.after_refusal = false;
        mem::replace(&mut self.account, account)
    }

    fn is_open(&self, attempt: &Attempt) -> bool {
        let open = self.attempt.as_ref();
        open.is_some_and(|open| open.number == attempt.number)
    }

    fn is_written(&self) -> bool {
        self.written == Some(self.revision)
    }

    /// Whether nobody has signed in again since this token was given out. That a
    /// sign-in is over is for [`Self::access`] to say.
    fn is_still(&self, access: &Access) -> Result<(), NoAccess> {
        match self.account {
            Held::SignedIn(_) if self.generation != access.generation => Err(NoAccess::SignedOut),
            _ => Ok(()),
        }
    }

    /// Whose account this is. None when nobody is or was signed in.
    fn subject(&self) -> Option<&str> {
        match &self.account {
            Held::SignedIn(account) => Some(&account.subject),
            Held::Ended(ended) => Some(&ended.subject),
            Held::Unread | Held::Nobody => None,
        }
    }

    /// The token there is now, or why there is none. `sign_outs` is from when
    /// the caller asked: what came after a sign-out is not for them.
    fn access(
        &self,
        tokens: &ChatGptTokens,
        sign_outs: u64,
        renewed: Result<(), NoAccess>,
    ) -> Result<Access, NoAccess> {
        if self.sign_outs != sign_outs {
            return Err(NoAccess::SignedOut);
        }
        match &self.account {
            Held::SignedIn(account) => match renewed {
                // Renewals begin early, so one that did not work does no harm
                // for some minutes.
                Err(no) if now() >= account.expires_at => Err(no),
                _ => Ok(Access {
                    token: Secret::new(account.access_token.expose().to_owned()),
                    generation: self.generation,
                    set: self.set,
                    sign_outs,
                    tokens: tokens.clone(),
                }),
            },
            Held::Ended(ended) => Err(NoAccess::SignInAgain(reason(ended.over))),
            Held::Unread | Held::Nobody => Err(NoAccess::SignedOut),
        }
    }
}

fn is_due(account: &Account) -> bool {
    let life = account.expires_at.saturating_sub(account.obtained_at);
    now() >= account.expires_at.saturating_sub(EARLY.min(life / 2))
}

/// Keeps an engine that ends waiting for a while. It never needs the state's
/// lock, because a runtime that ends drops tasks wherever they are.
pub(super) struct Busy(Arc<Inner>);

impl Drop for Busy {
    fn drop(&mut self) {
        self.0.busy.send_modify(|count| *count -= 1);
    }
}

impl ChatGptTokens {
    pub(crate) fn new(database: Database, secrets: Secrets) -> Self {
        Self {
            inner: Arc::new(Inner {
                database,
                secrets,
                endpoints: Mutex::new(Endpoints::openai()),
                sign_out_wait: Mutex::new(SIGN_OUT_WAIT),
                state: Mutex::default(),
                changes: watch::Sender::new(0),
                keychain: Arc::default(),
                busy: watch::Sender::new(0),
            }),
        }
    }

    // The state ---------------------------------------------------------------

    fn state(&self) -> MutexGuard<'_, State> {
        lock(&self.inner.state)
    }

    /// Change the state in one step, and wake whoever waits for that.
    fn change<T>(&self, how: impl FnOnce(&mut State) -> T) -> T {
        let done = how(&mut self.state());
        self.wake();
        done
    }

    fn wake(&self) {
        self.inner
            .changes
            .send_modify(|it| *it = it.wrapping_add(1));
    }

    /// Wait until the state gives a value.
    async fn until<T>(&self, ready: impl Fn(&State) -> Option<T>) -> T {
        // Before the first look, so that no change falls between the two.
        let mut changes = self.inner.changes.subscribe();
        loop {
            if let Some(value) = ready(&self.state()) {
                return value;
            }
            // Never fails: the sender is in `self`.
            let _ = changes.changed().await;
        }
    }

    fn fill<T>(&self, slot: &Slot<T>, value: T) {
        // Whoever was first is right.
        let _ = slot.0.set(value);
        self.wake();
    }

    async fn filled<T: Clone>(&self, slot: &Slot<T>) -> T {
        self.until(|_| slot.0.get().cloned()).await
    }

    pub(super) fn busy(&self) -> Busy {
        self.inner.busy.send_modify(|count| *count += 1);
        Busy(Arc::clone(&self.inner))
    }

    pub(super) fn endpoints(&self) -> Endpoints {
        lock(&self.inner.endpoints).clone()
    }

    /// Let what is on its way come to its end, for an engine that ends.
    pub(crate) async fn shut_down(&self) {
        let mut busy = self.inner.busy.subscribe();
        let idle = busy.wait_for(|count| *count == 0);
        if timeout(GOODBYE, idle).await.is_err() {
            tracing::warn!("stopped before openai had answered about the chatgpt sign-in");
        }
    }

    // The Keychain --------------------------------------------------------------

    /// Do something with the account's entry, after everybody else who does. It
    /// runs to its end even if the caller stops waiting.
    async fn with_keychain<T: Send + 'static>(
        &self,
        job: impl FnOnce(&Self) -> T + Send + 'static,
    ) -> Option<T> {
        let mine = Arc::clone(&self.inner.keychain).lock_owned().await;
        let it = self.clone();
        let job = move || {
            let done = job(&it);
            drop(mine);
            done
        };
        // None when the job panicked.
        tokio::task::spawn_blocking(job).await.ok()
    }

    /// Make the Keychain say what the state says, however often that changes
    /// meanwhile. Only for [`Self::with_keychain`]. False when it refused.
    fn write_down(&self) -> bool {
        loop {
            let (revision, entry, set) = {
                let state = self.state();
                let (entry, set) = match &state.account {
                    Held::Unread => return true,
                    Held::Nobody => (None, None),
                    Held::SignedIn(account) => (
                        Some(account.entry()),
                        account.has_refresh_token().then_some(state.set),
                    ),
                    Held::Ended(ended) => (Some(ended.entry()), None),
                };
                (state.revision, entry, set)
            };
            let done = match &entry {
                Some(entry) => self.inner.secrets.set(ACCOUNT, entry),
                None => self.inner.secrets.delete(ACCOUNT).map(|_| ()),
            };
            if let Err(err) = &done {
                tracing::warn!(code = err.code(), "could not write the chatgpt sign-in");
            }
            let is_newest = self.change(|state| {
                if done.is_ok() {
                    state.on_disk = set;
                }
                if state.revision != revision {
                    return false;
                }
                state.refused = done.is_err();
                if done.is_ok() {
                    state.written = Some(revision);
                }
                true
            });
            if is_newest {
                return done.is_ok();
            }
        }
    }

    async fn settle(&self) -> bool {
        self.with_keychain(Self::write_down).await.unwrap_or(false)
    }

    /// What the Keychain refused before, once more, and without waiting for it.
    fn settle_again(&self) {
        if self.state().refused
            && let Ok(mine) = Arc::clone(&self.inner.keychain).try_lock_owned()
        {
            let it = self.clone();
            tokio::task::spawn_blocking(move || {
                it.write_down();
                drop(mine);
            });
        }
    }

    /// Read the entry, the first time that somebody wants to know.
    async fn load(&self) -> Result<(), SecretError> {
        let is_unread = |state: &State| matches!(state.account, Held::Unread);
        if !is_unread(&self.state()) {
            return Ok(());
        }
        let read = self.with_keychain(move |it| {
            if !is_unread(&it.state()) {
                return Ok(());
            }
            let entry = goober_chatgpt_auth::entry(&*it.inner.secrets)?;
            it.change(|state| {
                // A sign-out can have come first.
                if !is_unread(state) {
                    return;
                }
                state.account = match entry {
                    None => Held::Nobody,
                    Some(Entry::Ended(ended)) => Held::Ended(ended),
                    Some(Entry::SignedIn(account)) => {
                        state.sets += 1;
                        state.set = state.sets;
                        state.on_disk = Some(state.set);
                        Held::SignedIn(account)
                    }
                };
                state.written = Some(state.revision);
            });
            Ok(())
        });
        let read = read.await.unwrap_or(Err(SecretError::NotText));
        read.inspect_err(|err| {
            tracing::warn!(code = err.code(), "could not read the chatgpt sign-in");
        })
    }

    /// The number of the sign-in that agents can use, which is another one for whoever
    /// signs in next, or why there is none. Asks nobody outside of this Mac, so whether
    /// OpenAI would still take it is not known.
    pub(super) async fn sign_in(&self) -> Result<u64, NoAccess> {
        let sign_outs = self.state().sign_outs;
        self.check_on().await?;
        self.load().await.map_err(|_| NoAccess::Keychain)?;
        let access = self.state().access(self, sign_outs, Ok(()))?;
        Ok(access.generation)
    }

    pub(super) async fn view(&self) -> Result<View, SecretError> {
        self.load().await?;
        let state = self.state();
        let (label, over) = match &state.account {
            Held::SignedIn(account) => (account.label.clone(), None),
            Held::Ended(ended) => (ended.label.clone(), Some(reason(ended.over))),
            Held::Unread | Held::Nobody => (None, None),
        };
        let signed_in = matches!(state.account, Held::SignedIn(_));
        let signed_out = state.left.map(|it| SignedOut::new(it, state.is_written()));
        let notice = match &state.account {
            Held::SignedIn(_) if state.refused => Some(ChatGptWords::NOT_SAVED),
            Held::Nobody if state.refused && signed_out.is_none() && state.leaving.is_none() => {
                Some(ChatGptWords::NOT_CLEARED)
            }
            _ => None,
        };
        Ok(View {
            signed_in,
            label,
            again: over.map(SignInAgain::from),
            notice: notice.map(str::to_owned),
            signed_out,
        })
    }

    // Tokens for requests -------------------------------------------------------

    /// Whether the user lets agents use the plan at all. While they don't, no
    /// request is made, and none to renew the tokens either.
    pub(super) async fn check_on(&self) -> Result<(), NoAccess> {
        let read = chat::look_up(&self.inner.database, |r| {
            settings::current(r, CHATGPT_ENABLED)
        });
        match read.await {
            Ok(value) if value == true => Ok(()),
            Ok(_) => Err(NoAccess::Off),
            Err(err) => {
                tracing::warn!(code = err.code(), "could not read whether chatgpt is on");
                Err(NoAccess::Trouble)
            }
        }
    }

    /// Whether agents may use the plan. Only the user can say so. What runs goes
    /// on to its end, and whoever is signed in stays so.
    async fn set_enabled(&self, params: SetChatGptPlan) -> Result<ChatGptPlanEnabled, ErrorBody> {
        let SetChatGptPlan { enabled } = params;
        let set = self.inner.database.run(move |store| {
            store.write(move |tx| {
                settings::set_own(tx, Actor::User, CHATGPT_ENABLED, &json!(enabled))
            })
        });
        set.await.map_err(ErrorBody::from)?;
        Ok(ChatGptPlanEnabled { enabled })
    }

    /// A token for a request, renewed first if it is about to end.
    pub async fn access(&self) -> Result<Access, NoAccess> {
        let sign_outs = self.state().sign_outs;
        self.check_on().await?;
        self.load().await.map_err(|_| NoAccess::Keychain)?;
        self.settle_again();
        let renewal = {
            let mut state = self.state();
            match &state.account {
                Held::SignedIn(account) if state.renewal.is_some() || is_due(account) => {}
                _ => return state.access(self, sign_outs, Ok(())),
            }
            self.renewal(&mut state, false)
        };
        let renewed = self.filled(&renewal.result).await;
        self.state().access(self, sign_outs, renewed)
    }

    /// OpenAI answered 401 to a request with this token. Gives another one to
    /// try once more, or says why there is none.
    ///
    /// A token is renewed once for this. When OpenAI refuses the new one too while
    /// it should be good, the sign-in is over.
    ///
    /// It is always one of the same sign-in. After another one, also of the same
    /// person, there is none: what was asked for in one is not sent with the next.
    pub async fn refused(&self, access: &Access) -> Result<Access, NoAccess> {
        self.check_on().await?;
        let renewal = {
            let mut state = self.state();
            state.is_still(access)?;
            let is_mine = state.sign_outs == access.sign_outs && state.set == access.set;
            match &state.account {
                Held::SignedIn(account) if is_mine => {
                    // A token whose time is over is refused for that alone, for
                    // example when the Mac slept before it was used.
                    let is_fresh = !is_due(account);
                    if state.after_refusal && is_fresh && state.renewal.is_none() {
                        let ended = account.ended(Over::Disconnected);
                        state.turn(Held::Ended(ended));
                        None
                    } else {
                        Some(self.renewal(&mut state, true))
                    }
                }
                // Somebody else has had it renewed already, or it is over.
                _ => return state.access(self, access.sign_outs, Ok(())),
            }
        };
        self.wake();
        let Some(renewal) = renewal else {
            tracing::info!("chatgpt refused new tokens; signed out");
            self.settle().await;
            return Err(NoAccess::SignInAgain(SignInOver::Disconnected));
        };
        self.filled(&renewal.result).await?;
        let state = self.state();
        state.is_still(access)?;
        state.access(self, access.sign_outs, Ok(()))
    }

    /// The renewal that is going on, or a new one. Only for an account that is
    /// signed in.
    fn renewal(&self, state: &mut State, after_refusal: bool) -> Renewal {
        if let Some(renewal) = &state.renewal {
            return renewal.clone();
        }
        let set = state.set;
        let taken = match &mut state.account {
            Held::SignedIn(account) => account.take_refresh_token().map(|refresh_token| Taken {
                client_id: account.client_id.clone(),
                refresh_token,
                obtained_at: account.obtained_at,
                set,
                after_refusal,
            }),
            _ => None,
        };
        // It is out only during a renewal, which puts one back or ends it all.
        let taken = taken.expect("a refresh token, when there is no renewal");
        let renewal = Renewal {
            generation: state.generation,
            result: Slot::default(),
            fate: Slot::default(),
        };
        state.revision += 1;
        state.renewal = Some(renewal.clone());
        // In a task of its own: whoever asked may stop waiting.
        tokio::spawn(self.clone().renew(renewal.clone(), taken, self.busy()));
        renewal
    }

    async fn renew(self, renewal: Renewal, taken: Taken, _busy: Busy) {
        let began = Instant::now();
        // The state has no refresh token now, so this takes it out of the
        // Keychain too.
        self.settle().await;
        enum Go {
            Send(Taken),
            Stay,
            Late(Taken),
        }
        let go = self.change(|state| {
            if state.generation != renewal.generation {
                return Go::Late(taken);
            }
            if state.on_disk != Some(taken.set) {
                return Go::Send(taken);
            }
            // The Keychain kept it. It is not sent then: after a stop it would
            // be there to be sent again.
            state.renewal = None;
            state.written = Some(state.revision);
            state.refused = false;
            if let Held::SignedIn(account) = &mut state.account {
                account.refresh_token = taken.refresh_token;
            }
            Go::Stay
        });
        let taken = match go {
            Go::Send(taken) => taken,
            Go::Stay => return self.renewed(&renewal, began, Err(NoAccess::Keychain)),
            Go::Late(taken) => {
                self.renewed(&renewal, began, Err(NoAccess::SignedOut));
                let fate = self.let_go(&taken.client_id, taken.refresh_token).await;
                return self.fill(&renewal.fate, fate);
            }
        };
        let answer = goober_chatgpt_auth::refresh(
            &self.endpoints(),
            &taken.client_id,
            taken.refresh_token,
            taken.obtained_at,
        )
        .await;
        let code = answer.as_ref().map_or_else(NotRenewed::code, |_| "ok");
        // One step: whether the answer still counts, and what it changes.
        let done = self.change(|state| {
            if state.generation != renewal.generation {
                return Err(answer);
            }
            Ok(state.commit(answer, taken.after_refusal))
        });
        match done {
            Ok(result) => {
                tracing::info!(code, "chatgpt tokens");
                self.renewed(&renewal, began, result);
                self.settle().await;
            }
            Err(late) => {
                tracing::info!(code, "chatgpt tokens came too late");
                self.renewed(&renewal, began, Err(NoAccess::SignedOut));
                let left = match late {
                    Ok(renewed) => Some(renewed.refresh_token),
                    Err(NotRenewed::NotSent(token, _)) => Some(token),
                    Err(NotRenewed::Refused { .. } | NotRenewed::Unknown(_)) => None,
                };
                let fate = match left {
                    Some(token) => self.let_go(&taken.client_id, token).await,
                    None => Fate::Unsure,
                };
                self.fill(&renewal.fate, fate);
            }
        }
    }

    fn renewed(&self, renewal: &Renewal, began: Instant, result: Result<(), NoAccess>) {
        let duration_ms = u64::try_from(began.elapsed().as_millis()).unwrap_or(u64::MAX);
        let code = result.map_or_else(NoAccess::code, |()| "ok");
        tracing::info!(duration_ms, code, "chatgpt renewal ended");
        self.fill(&renewal.result, result);
    }

    // Signing in ----------------------------------------------------------------

    /// Begin a sign-in. With the account that was signed in before, if the
    /// sign-in is for that one.
    pub(super) async fn begin(&self) -> Result<(Attempt, Option<Known>), SecretError> {
        self.load().await?;
        Ok(self.change(|state| {
            state.attempts += 1;
            let attempt = Attempt {
                number: state.attempts,
                closed: Slot::default(),
                fate: Slot::default(),
            };
            state.attempt = Some(attempt.clone());
            let known = match &state.account {
                Held::SignedIn(account) => Some(account.known()),
                Held::Ended(ended) => ended.known(),
                Held::Unread | Held::Nobody => None,
            };
            (attempt, known)
        }))
    }

    pub(super) fn is_open(&self, attempt: &Attempt) -> bool {
        self.state().is_open(attempt)
    }

    /// Take away the right to store an account. False when it was gone or used.
    pub(super) fn give_up(&self, attempt: &Attempt) -> bool {
        self.change(|state| {
            let open = state.is_open(attempt);
            if open {
                state.attempt = None;
            }
            open
        })
    }

    /// End the sign-in that is open, whatever it is doing, and wait until
    /// nothing is left of it here, also after a second click. False when there
    /// is none.
    pub(super) async fn cancel(&self) -> bool {
        let attempt = self.change(|state| {
            state.ending = state.attempt.take().or(state.ending.take());
            state
                .ending
                .clone()
                .filter(|it| it.closed.0.get().is_none())
        });
        let Some(attempt) = attempt else {
            return false;
        };
        tracing::info!(attempt = attempt.number, "chatgpt sign-in cancelled");
        let wait = *lock(&self.inner.sign_out_wait);
        // The Keychain can take longer, when macOS asks the user something.
        let _ = timeout(wait, self.closed(&attempt)).await;
        true
    }

    /// Returns when the sign-in may not store an account any more.
    pub(super) async fn over(&self, attempt: &Attempt) {
        let over = |state: &State| (!state.is_open(attempt)).then_some(());
        self.until(over).await;
    }

    pub(super) async fn closed(&self, attempt: &Attempt) {
        self.filled(&attempt.closed).await;
    }

    pub(super) fn set_closed(&self, attempt: &Attempt) {
        self.fill(&attempt.closed, ());
    }

    pub(super) fn set_fate(&self, attempt: &Attempt, fate: Fate) {
        self.fill(&attempt.fate, fate);
    }

    /// Store the account of a sign-in that passed every check, in the Keychain
    /// and then here. Cancel and sign-out count until the last step of it, and
    /// what was written by then is undone before this returns.
    pub(super) async fn adopt(
        &self,
        attempt: &Attempt,
        account: Box<Account>,
    ) -> Result<(), NotAdopted> {
        let attempt = attempt.clone();
        let adopted = self.with_keychain(move |it| it.adopt_now(&attempt, account));
        // Only when the store panicked, and the account is gone then.
        let gone = NotAdopted {
            error: AuthError::Keychain("secret_store_failed"),
            account: None,
        };
        adopted.await.unwrap_or(Err(gone))
    }

    fn adopt_now(&self, attempt: &Attempt, account: Box<Account>) -> Result<(), NotAdopted> {
        let not = |error, account| {
            Err(NotAdopted {
                error,
                account: Some(account),
            })
        };
        let set = self.change(|state| {
            state.sets += 1;
            state.sets
        });
        if !self.is_open(attempt) {
            return not(AuthError::Cancelled, account);
        }
        if let Err(err) = self.inner.secrets.set(ACCOUNT, &account.entry()) {
            tracing::warn!(code = err.code(), "could not store the chatgpt sign-in");
            self.give_up(attempt);
            return not(AuthError::from(err), account);
        }
        let late = self.change(|state| {
            state.on_disk = Some(set);
            if !state.is_open(attempt) {
                return Some(account);
            }
            // What still runs was for whoever was signed in before. OpenAI can have
            // forgotten Goober, and then the next one can be anybody.
            if state.subject().is_some_and(|it| it != account.subject) {
                state.sign_outs += 1;
            }
            state.turn(Held::SignedIn(account));
            state.set = set;
            state.attempt = None;
            state.leaving = None;
            state.left = None;
            state.refused = false;
            state.written = Some(state.revision);
            None
        });
        let Some(account) = late else {
            return Ok(());
        };
        // Cancelled while it was written. Back to what the state says.
        self.change(|state| state.revision += 1);
        self.write_down();
        not(AuthError::Cancelled, account)
    }

    /// Tell OpenAI that nobody uses these tokens, if that can do no harm.
    pub(super) async fn let_go(&self, client_id: &str, refresh_token: Secret) -> Fate {
        let is_in_use = match &self.state().account {
            Held::SignedIn(account) => account.client_id == client_id,
            _ => false,
        };
        if is_in_use {
            // OpenAI doesn't say whether this would end the other sign-in of
            // the same client too. Without its owner this one is of no use.
            tracing::info!("chatgpt tokens dropped");
            return Fate::Unsure;
        }
        let began = Instant::now();
        let endpoints = self.endpoints();
        let revoked = goober_chatgpt_auth::revoke(&endpoints, client_id, refresh_token).await;
        let duration_ms = u64::try_from(began.elapsed().as_millis()).unwrap_or(u64::MAX);
        let code = revoked.as_ref().map_or_else(AuthError::code, |()| "ok");
        tracing::info!(duration_ms, code, "chatgpt tokens revoked");
        match revoked {
            Ok(()) => Fate::Revoked,
            Err(_) => Fate::Unsure,
        }
    }

    // Signing out ---------------------------------------------------------------

    /// End it all: the account, a renewal, a sign-in that is open, and every
    /// request that runs. Answers when OpenAI has confirmed it, or after some
    /// time with what is known by then.
    async fn sign_out(&self) -> SignedOut {
        let leaving = {
            let mut state = self.state();
            match (&state.leaving, &state.account, &state.attempt) {
                // A second click. The first one has ended everything.
                (Some(leaving), Held::Nobody, None) => leaving.clone(),
                _ => self.begin_sign_out(&mut state),
            }
        };
        self.wake();
        let wait = *lock(&self.inner.sign_out_wait);
        match timeout(wait, self.filled(&leaving)).await {
            Ok(signed_out) => signed_out,
            // It goes on, and `chatgpt.sign_in_state` has what comes of it.
            Err(_) => SignedOut::new(Revocation::Unconfirmed, self.state().is_written()),
        }
    }

    fn begin_sign_out(&self, state: &mut State) -> Slot<SignedOut> {
        // From here on it is true, whatever the Keychain and OpenAI say.
        state.sign_outs += 1;
        let attempt = state.attempt.take();
        state.ending = attempt.clone().or(state.ending.take());
        let gone = Gone {
            renewal: state.renewal.take(),
            attempt,
            leaving: state.leaving.take(),
            held: state.turn(Held::Nobody),
        };
        let leaving = Slot::default();
        state.left = None;
        state.leaving = Some(leaving.clone());
        tokio::spawn(self.clone().leave(leaving.clone(), gone, self.busy()));
        leaving
    }

    async fn leave(self, leaving: Slot<SignedOut>, gone: Gone, _busy: Busy) {
        let Gone {
            held,
            renewal,
            attempt,
            leaving: before,
        } = gone;
        let began = Instant::now();
        tracing::info!("signing out of chatgpt");
        // Here first and OpenAI second. The other way round, a stop in between
        // would leave somebody signed in who has signed out.
        let cleared = self.with_keychain(move |it| {
            // What nobody has read yet, or what could not be deleted before.
            let held = match held {
                Held::Unread | Held::Nobody => {
                    match goober_chatgpt_auth::entry(&*it.inner.secrets) {
                        Ok(None) => Held::Nobody,
                        Ok(Some(Entry::SignedIn(account))) => Held::SignedIn(account),
                        Ok(Some(Entry::Ended(ended))) => Held::Ended(ended),
                        Err(_) => Held::Unread,
                    }
                }
                held => held,
            };
            (held, it.write_down())
        });
        let (held, cleared) = cleared.await.unwrap_or((Held::Unread, false));
        let own = async {
            match held {
                Held::SignedIn(mut account) => match account.take_refresh_token() {
                    Some(token) => self.let_go(&account.client_id, token).await,
                    // It is on its way, and the renewal knows what comes of it.
                    None => Fate::None,
                },
                // Whether OpenAI still has something of it, nobody knows.
                Held::Ended(_) | Held::Unread => Fate::Unsure,
                Held::Nobody => Fate::None,
            }
        };
        let renewed = async {
            match &renewal {
                Some(renewal) => self.filled(&renewal.fate).await,
                None => Fate::None,
            }
        };
        let signed_in = async {
            match &attempt {
                Some(attempt) => self.filled(&attempt.fate).await,
                None => Fate::None,
            }
        };
        // A sign-out before this one that has no answer yet.
        let earlier = async {
            let Some(before) = &before else {
                return Fate::None;
            };
            match self.filled(before).await.revocation {
                Revocation::Confirmed => Fate::Revoked,
                Revocation::Unconfirmed => Fate::Unsure,
                Revocation::Nobody => Fate::None,
            }
        };
        let fates: [Fate; 4] = tokio::join!(own, renewed, signed_in, earlier).into();
        let revocation = if fates.contains(&Fate::Unsure) {
            Revocation::Unconfirmed
        } else if fates.contains(&Fate::Revoked) {
            Revocation::Confirmed
        } else {
            Revocation::Nobody
        };
        let duration_ms = u64::try_from(began.elapsed().as_millis()).unwrap_or(u64::MAX);
        tracing::info!(duration_ms, ?revocation, cleared, "signed out of chatgpt");
        self.change(|state| {
            // Not when somebody has signed in or out again since.
            let is_last = state.leaving.as_ref();
            if is_last.is_some_and(|it| Arc::ptr_eq(&it.0, &leaving.0)) {
                state.leaving = None;
                state.left = Some(revocation);
            }
        });
        self.fill(&leaving, SignedOut::new(revocation, cleared));
    }
}

impl State {
    /// What the answer to a renewal changes. The generation is still its own.
    fn commit(
        &mut self,
        answer: Result<Renewed, NotRenewed>,
        after_refusal: bool,
    ) -> Result<(), NoAccess> {
        let Held::SignedIn(account) = &mut self.account else {
            unreachable!("another account is another generation");
        };
        let ended = match answer {
            Ok(renewed) => {
                account.renew(renewed);
                self.sets += 1;
                self.set = self.sets;
                self.after_refusal = after_refusal;
                self.renewal = None;
                self.revision += 1;
                return Ok(());
            }
            Err(NotRenewed::NotSent(token, _)) => {
                account.refresh_token = token;
                self.renewal = None;
                self.revision += 1;
                return Err(NoAccess::Unreachable);
            }
            Err(NotRenewed::Refused {
                over, client_gone, ..
            }) => {
                let mut ended = account.ended(over);
                if client_gone {
                    ended.client_id = None;
                }
                ended
            }
            Err(NotRenewed::Unknown(_)) => account.ended(Over::Unfinished),
        };
        let over = reason(ended.over);
        self.turn(Held::Ended(ended));
        Err(NoAccess::SignInAgain(over))
    }
}

pub(super) fn register(registry: &mut Registry, context: &Context) {
    let it = context.chatgpt.clone();
    registry.method("chatgpt.sign_out", move |_: AppOrigin, _: Empty| {
        let it = it.clone();
        async move { Ok::<_, ErrorBody>(it.sign_out().await) }
    });
    let it = context.chatgpt.clone();
    registry.method(
        "chatgpt.set_enabled",
        move |_: AppOrigin, params: SetChatGptPlan| {
            let it = it.clone();
            async move { it.set_enabled(params).await }
        },
    );
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    // What is behind it is whole at every step.
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

/// For tests: a stub authorization server instead of OpenAI's, and less
/// patience. Only in builds with `test-providers`.
#[cfg(feature = "test-providers")]
impl ChatGptTokens {
    pub(super) fn use_stub(&self, endpoints: Endpoints, sign_out_wait: Option<Duration>) {
        *lock(&self.inner.endpoints) = endpoints;
        *lock(&self.inner.sign_out_wait) = sign_out_wait.unwrap_or(SIGN_OUT_WAIT);
    }
}
