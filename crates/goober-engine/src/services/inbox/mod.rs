//! The decision inbox: one list of everything that waits for the user.
//!
//! - **One truth.** The list is made from the state of the engine each time that
//!   somebody asks for it. [`found`] does that. The only thing that is stored is
//!   what the user has put off: ids, numbers and times.
//! - **An answer is a click on what was shown.** Whatever changes something here
//!   needs an [`AppOrigin`] and the version of the item that the user had in
//!   front of them. If that is not the version it has now, the answer is
//!   `item_stale` and nothing happens. The commands behind the answers look at it
//!   once more, in the transaction in which they begin.
//! - **Only what is kept in Goober is answered here.** That is whether agents may
//!   go on spending, whether a setup runs once more, and what was decided, when
//!   the user can read all of the question here. A coding run is answered in its
//!   terminal, and tasks where the user sees all of them. No method takes more
//!   than one item.
//! - **Who reads what.** [`shown::row`] has no text of anybody. The full items
//!   are for the app alone.
//! - **No text is kept.** What a run asks is in the memory of [`Agents`] and goes
//!   from there to the app. No event, no table and no line of the log has it.
//!
//! [`words`] has what Goober says about each kind and in which order they come,
//! and [`news`] what needs no answer.

use std::sync::Arc;
use std::time::Duration;

use goober_protocol::chat::ContinueBurst;
use goober_protocol::decisions::AnswerDecision;
use goober_protocol::inbox::{
    AnswerInboxItem, Inbox as Items, InboxAnswer, InboxCount, InboxLimits, InboxList,
    InboxNewsList, InboxWait, PutOffInboxItem, TakeBackInboxItem,
};
use goober_protocol::message::{Empty, ErrorBody};
use goober_protocol::project_workspace::RetrySetup;
use goober_protocol::workspace::{Setup, Versioned};
use goober_store::{Actor, Id, InboxVersion, PutOff, StoreError, WriteTx};
use serde_json::json;
use tokio::sync::Notify;

use crate::bound::{Kind, same};
use crate::connection::AppOrigin;
use crate::database::Database;
use crate::registry::Registry;
use crate::subscriptions::Subscriptions;

use super::Context;
use super::agents::Agents;
use super::chat::Chat;
use super::decisions::Decisions;
use super::project_workspace::ProjectWorkspaces;
use super::waiting::Clock;
use super::workspace::{Rows, WorkspaceError, versioned};
use found::{Found, Matter, Now};

mod found;
mod news;
mod shown;
mod words;

const DAY: i64 = 24 * 60 * 60 * 1_000;

/// How long to sleep at most while something is put off. The clock that sleeps
/// are measured with stands still while the computer sleeps, and the user's does
/// not. So this is how late an item can be back after that.
const LOOK_AGAIN: Duration = Duration::from_secs(15);

/// The commands and queries of this service. Copies are the same service.
#[derive(Clone)]
pub struct Inbox {
    inner: Arc<Inner>,
}

struct Inner {
    database: Database,
    /// Only for `inbox.changed`, which says nothing but that.
    subscriptions: Subscriptions,
    agents: Agents,
    chat: Chat,
    decisions: Decisions,
    workspaces: ProjectWorkspaces,
    /// Something was put off or taken back.
    put_off: Notify,
    clock: Clock,
}

fn refused(code: &'static str, message: &str) -> WorkspaceError {
    WorkspaceError::refused(code, message)
}

/// The item is not there any more, or not as it was shown.
fn stale() -> WorkspaceError {
    is_stale(Kind::Item)
}

fn is_stale(kind: Kind) -> WorkspaceError {
    let gone = same(kind, &true, &false);
    gone.expect_err("they are not the same")
}

/// The item that the user means, if it is as they were shown it.
fn as_shown<'a>(
    kind: Kind,
    found: &'a [Found],
    id: &str,
    version: &str,
) -> Result<&'a Found, WorkspaceError> {
    let item = found.iter().find(|it| it.id() == id);
    let now = item.map(|it| it.version.as_str());
    same(kind, &Some(version), &now)?;
    item.ok_or_else(|| is_stale(kind))
}

impl Inbox {
    pub(super) fn new(
        database: Database,
        subscriptions: Subscriptions,
        agents: Agents,
        chat: Chat,
        decisions: Decisions,
        workspaces: ProjectWorkspaces,
        clock: Clock,
    ) -> Self {
        Self {
            inner: Arc::new(Inner {
                database,
                subscriptions,
                agents,
                chat,
                decisions,
                workspaces,
                put_off: Notify::new(),
                clock,
            }),
        }
    }

    fn time(&self) -> i64 {
        self.inner.clock.now()
    }

    /// Let it be another time for what is put off, or the real one again. Nobody
    /// is told of it, as when a computer wakes up.
    #[cfg(feature = "test-providers")]
    pub fn set_time(&self, time: Option<i64>) {
        self.inner.clock.set(time);
    }

    async fn now(&self) -> Result<Now, StoreError> {
        let day = self.inner.chat.spent_today().await?;
        let at = self.time();
        Ok(Now { at, day })
    }

    // Reading -----------------------------------------------------------------

    /// Make something out of all that waits now.
    async fn read<T: Send + 'static>(
        &self,
        make: impl FnOnce(&goober_store::Reader<'_>, &[Found], Now) -> Result<T, WorkspaceError>
        + Send
        + 'static,
    ) -> Result<Versioned<T>, WorkspaceError> {
        let now = self.now().await?;
        let agents = self.inner.agents.clone();
        let job = move |store: &goober_store::Store| {
            store.read(|r| {
                let found = found::all(r, &agents, now)?;
                let made = make(r, &found, now)?;
                versioned(r, made)
            })
        };
        self.inner.database.run(job).await
    }

    pub async fn count(&self) -> Result<Versioned<InboxCount>, WorkspaceError> {
        self.read(|_, found, _| Ok(shown::count(found))).await
    }

    /// For whoever acts for the user. It has no text of anybody in it.
    pub async fn list(&self) -> Result<Versioned<InboxList>, WorkspaceError> {
        let list = |_: &goober_store::Reader<'_>, found: &[Found], _| {
            let (open, later) = parts(found);
            let rows = open.into_iter().chain(later);
            Ok(InboxList {
                count: shown::count(found),
                rows: rows.map(shown::row).collect(),
            })
        };
        self.read(list).await
    }

    /// For the app's own screen: with the questions, commands and names.
    pub async fn items(&self) -> Result<Versioned<Items>, WorkspaceError> {
        self.read(|r, found, now| items(r, found, now)).await
    }

    pub async fn news(&self) -> Result<Versioned<InboxNewsList>, WorkspaceError> {
        let now = self.time();
        let job =
            move |store: &goober_store::Store| store.read(|r| versioned(r, news::news(r, now)?));
        self.inner.database.run(job).await
    }

    // Answering ---------------------------------------------------------------

    /// Do what the user has clicked on, if everything is as they were shown it.
    /// Returns the list as it is after that.
    pub async fn answer(
        &self,
        origin: &AppOrigin,
        params: AnswerInboxItem,
    ) -> Result<Versioned<Items>, WorkspaceError> {
        let AnswerInboxItem {
            id,
            version,
            answer,
            go_on_with,
        } = params;
        // Of all answers only this one can be replied to.
        if go_on_with.is_some() && !matches!(answer, InboxAnswer::Choose(_)) {
            return Err(refused(
                "nobody_to_answer",
                "nobody can go on with this answer",
            ));
        }
        // A decision has one error for this, wherever it is answered.
        let kind = match answer {
            InboxAnswer::Choose(_) => Kind::Decision,
            _ => Kind::Item,
        };
        let act = move |r: &goober_store::Reader<'_>, found: &[Found], now| {
            let found = as_shown(kind, found, &id, &version)?;
            let offered = shown::item(r, found, now)?.answers;
            if !offered.iter().any(|it| it.answer == answer) {
                return Err(refused(
                    "not_answered_here",
                    "this cannot be answered in the inbox; open it, and decide where you see \
                     all of it",
                ));
            }
            Act::new(found, answer, go_on_with)
        };
        let act = self.read(act).await?.value;
        self.act(origin, act)
            .await
            .map_err(|err| match err.code() {
                // Somebody was faster: another window, or the thing itself.
                "question_answered"
                | "burst_not_found"
                | "setup_running"
                | "setup_not_failed"
                | "setup_not_defined"
                | "workspace_not_found"
                | "decision_not_found"
                | "project_closed" => is_stale(kind),
                _ => err,
            })?;
        self.items().await
    }

    async fn act(&self, origin: &AppOrigin, act: Act) -> Result<(), WorkspaceError> {
        let chat = &self.inner.chat;
        match act {
            Act::GoOn(question) => chat.go_on(Actor::User, question).await.map(drop),
            Act::Stop(question) => chat.stop_asked(Actor::User, question).await.map(drop),
            Act::SetUp {
                workspace,
                version,
                command,
            } => {
                let retry = RetrySetup {
                    id: workspace.to_string(),
                    setup: Setup::Run,
                    setup_command_id: command,
                };
                // The files as well as the command, which it looks at itself.
                let is_shown = move |tx: &WriteTx<'_>| {
                    let now = found::one_setup(tx, &workspace)?.map(|it| it.version);
                    same(Kind::Item, &Some(version), &now)
                };
                let workspaces = &self.inner.workspaces;
                let retry = workspaces.retry_shown(Actor::User, retry, Box::new(is_shown));
                retry.await
            }
            // It looks once more at everything that was shown.
            Act::Choose(answer) => {
                let decisions = &self.inner.decisions;
                decisions.answer(origin, answer).await.map(drop)
            }
        }
    }

    // Later -------------------------------------------------------------------

    /// Put an item off. What the user has not seen of it brings it back at once.
    pub async fn later(
        &self,
        _origin: &AppOrigin,
        params: PutOffInboxItem,
    ) -> Result<Versioned<Items>, WorkspaceError> {
        let PutOffInboxItem { id, version, until } = params;
        let put_off = move |tx: &mut WriteTx<'_>, found: &[Found], now: Now| {
            let item = as_shown(Kind::Item, found, &id, &version)?;
            let Some(wait) = words::of(item.kind).wait else {
                return Err(refused(
                    "cannot_wait",
                    "this ends by itself after a few minutes, so it cannot be put off",
                ));
            };
            match until {
                None if wait == InboxWait::Time => {
                    return Err(refused(
                        "later_needs_a_time",
                        "nothing changes this but you; say when it should be back",
                    ));
                }
                Some(until) if until <= now.at => {
                    return Err(refused("later_is_over", "this time is over already"));
                }
                Some(until) if until - now.at > InboxLimits::LATER_DAYS * DAY => {
                    return Err(refused(
                        "later_is_too_far",
                        "something can be put off for a week at most",
                    ));
                }
                _ => {}
            }
            tx.put_off(&item.key(), &item.version, now.at, until)?;
            Ok(())
        };
        self.change(put_off).await
    }

    /// Have an item back in the list. Nothing happens when it is there.
    pub async fn unlater(
        &self,
        _origin: &AppOrigin,
        params: TakeBackInboxItem,
    ) -> Result<Versioned<Items>, WorkspaceError> {
        let TakeBackInboxItem { id, version } = params;
        let take_back = move |tx: &mut WriteTx<'_>, found: &[Found], _: Now| {
            let item = as_shown(Kind::Item, found, &id, &version)?;
            tx.stop_putting_off(&item.key())?;
            Ok(())
        };
        self.change(take_back).await
    }

    async fn change(
        &self,
        change: impl FnOnce(&mut WriteTx<'_>, &[Found], Now) -> Result<(), WorkspaceError>
        + Send
        + 'static,
    ) -> Result<Versioned<Items>, WorkspaceError> {
        let now = self.now().await?;
        let agents = self.inner.agents.clone();
        let job = move |store: &goober_store::Store| {
            store.write(move |tx| {
                change(tx, &found::all(tx, &agents, now)?, now)?;
                let found = found::all(tx, &agents, now)?;
                tx.keep_put_off(|it| is_kept(it, &found, now.at))?;
                let items = items(tx, &found, now)?;
                versioned(tx, items)
            })
        };
        let done = self.inner.database.run(job).await?.value;
        self.inner.put_off.notify_one();
        self.tell();
        Ok(done)
    }

    /// Other windows cannot know it otherwise: no event tells of what was put
    /// off.
    fn tell(&self) {
        // It is far smaller than a frame may be.
        let _ = self
            .inner
            .subscriptions
            .live("inbox.changed", json!(Empty {}));
    }

    /// For the engine to call once. Says so when the time of something has come
    /// that was put off. As long as nothing is put off, this does nothing.
    pub(crate) fn start(&self) {
        tokio::spawn(self.clone().watch());
    }

    async fn watch(self) {
        let mut last = self.time();
        loop {
            let next = self.inner.database.run(move |store| {
                store.read(|r| {
                    let next = "SELECT min(until_ts) FROM inbox_later WHERE until_ts > ?1";
                    r.one(next, [last], |row| row.get::<_, Option<i64>>(0))
                })
            });
            let next = match next.await {
                Ok(next) => next.flatten(),
                Err(StoreError::Closed) => return,
                Err(err) => {
                    // The list is right all the same whenever somebody asks.
                    tracing::error!(%err, "could not look up what was put off");
                    None
                }
            };
            let now = self.time();
            if next.is_some_and(|next| next <= now) {
                last = now;
                self.tell();
                continue;
            }
            // Also when the clock was set back.
            last = now;
            let changed = self.inner.put_off.notified();
            match next {
                None => changed.await,
                Some(next) => {
                    let left = u64::try_from(next.saturating_sub(now)).unwrap_or(0);
                    let left = Duration::from_millis(left).min(LOOK_AGAIN);
                    tokio::select! {
                        () = changed => {}
                        () = tokio::time::sleep(left) => {}
                    }
                }
            }
        }
    }
}

/// Whether what was put off can still hide something. An item that is gone can
/// be there again as it was, for example when its project is opened again. Then
/// it is still put off. But that is not remembered for ever.
fn is_kept(put_off: &PutOff, found: &[Found], now: i64) -> bool {
    let is_it = |it: &&Found| {
        let key = it.key();
        key.kind == put_off.kind && key.about() == put_off.about
    };
    match found.iter().find(is_it) {
        Some(item) => item.later.is_some(),
        None => {
            let for_a_week = put_off.since..put_off.since + InboxLimits::LATER_DAYS * DAY;
            for_a_week.contains(&now) && put_off.until.is_none_or(|until| now < until)
        }
    }
}

/// What waits, and what is put off, each in its order.
fn parts(found: &[Found]) -> (Vec<&Found>, Vec<&Found>) {
    let first = found.iter().filter(|it| it.later.is_none());
    let later = found.iter().filter(|it| it.later.is_some());
    let mut open: Vec<_> = first.take(InboxLimits::ITEMS).collect();
    let later = later.take(InboxLimits::ITEMS - open.len()).collect();
    open.shrink_to_fit();
    (open, later)
}

fn items(db: &impl Rows, found: &[Found], now: Now) -> Result<Items, WorkspaceError> {
    let (open, later) = parts(found);
    let whole = |part: Vec<&Found>| {
        let items = part.into_iter().map(|it| shown::item(db, it, now));
        items.collect::<Result<Vec<_>, _>>()
    };
    Ok(Items {
        count: shown::count(found),
        items: whole(open)?,
        later: whole(later)?,
    })
}

/// What an answer does. It names the very thing that the user was shown.
enum Act {
    GoOn(ContinueBurst),
    Stop(ContinueBurst),
    SetUp {
        workspace: Id,
        version: InboxVersion,
        command: Option<String>,
    },
    Choose(AnswerDecision),
}

impl Act {
    fn new(
        found: &Found,
        answer: InboxAnswer,
        go_on_with: Option<String>,
    ) -> Result<Self, WorkspaceError> {
        let question = |found: &Found| match &found.matter {
            Matter::Burst(burst) => Ok(ContinueBurst {
                id: burst.id.clone(),
                question: burst.question.as_ref().ok_or_else(stale)?.id,
            }),
            _ => Err(stale()),
        };
        Ok(match (answer, &found.matter) {
            (InboxAnswer::GoOn, _) => Self::GoOn(question(found)?),
            (InboxAnswer::Stop, _) => Self::Stop(question(found)?),
            (
                InboxAnswer::RunSetupAgain,
                Matter::Setup {
                    workspace,
                    repository,
                },
            ) => Self::SetUp {
                workspace: workspace.clone(),
                version: found.version.clone(),
                command: repository.setup_id.clone(),
            },
            (InboxAnswer::Choose(position), Matter::Decision { id, revision, .. }) => {
                Self::Choose(AnswerDecision {
                    decision_id: id.to_string(),
                    revision: *revision,
                    position: Some(position),
                    // An answer of their own is written where there is room for
                    // it, and sent with `decisions.answer`.
                    own_text: None,
                    go_on_with,
                })
            }
            (InboxAnswer::RunSetupAgain | InboxAnswer::Choose(_), _) => return Err(stale()),
        })
    }
}

#[rustfmt::skip] // One method, one line.
pub(super) fn register(registry: &mut Registry, context: &Context) {
    let mut on = Methods { registry, service: context.inbox.clone() };
    on.add("inbox.list", |it, _, _: Empty| async move { it.list().await });
    on.add("inbox.items", |it, _, _: Empty| async move { it.items().await });
    on.add("inbox.count", |it, _, _: Empty| async move { it.count().await });
    on.add("inbox.news", |it, _, _: Empty| async move { it.news().await });
    on.add("inbox.answer", |it, origin, p: AnswerInboxItem| async move { it.answer(&origin, p).await });
    on.add("inbox.later", |it, origin, p: PutOffInboxItem| async move { it.later(&origin, p).await });
    on.add("inbox.unlater", |it, origin, p: TakeBackInboxItem| async move { it.unlater(&origin, p).await });
}

struct Methods<'a> {
    registry: &'a mut Registry,
    service: Inbox,
}

impl Methods<'_> {
    fn add<P, R, F, Fut>(&mut self, name: &'static str, job: F)
    where
        P: serde::de::DeserializeOwned + Send + 'static,
        R: serde::Serialize,
        F: Fn(Inbox, AppOrigin, P) -> Fut + Send + Sync + 'static,
        Fut: Future<Output = Result<R, WorkspaceError>> + Send + 'static,
    {
        let service = self.service.clone();
        self.registry
            .method(name, move |origin: AppOrigin, params: P| {
                let done = job(service.clone(), origin, params);
                async move { done.await.map_err(ErrorBody::from) }
            });
    }
}

/// What the compiler must refuse. An answer is a click by the user, and only a
/// request of the app has an origin. This compiles:
///
/// ```
/// use goober_engine::AppOrigin;
/// use goober_engine::inbox::Inbox;
/// use goober_protocol::inbox::{AnswerInboxItem, PutOffInboxItem, TakeBackInboxItem};
///
/// async fn click(
///     inbox: &Inbox,
///     origin: &AppOrigin,
///     (answer, later, back): (AnswerInboxItem, PutOffInboxItem, TakeBackInboxItem),
/// ) {
///     let _ = inbox.answer(origin, answer).await;
///     let _ = inbox.later(origin, later).await;
///     let _ = inbox.unlater(origin, back).await;
/// }
/// ```
///
/// and these, for somebody without one, do not:
///
/// ```compile_fail
/// use goober_engine::inbox::Inbox;
/// use goober_protocol::inbox::AnswerInboxItem;
///
/// async fn click(inbox: &Inbox, answer: AnswerInboxItem) {
///     let _ = inbox.answer(answer).await;
/// }
/// ```
///
/// ```compile_fail
/// use goober_engine::inbox::Inbox;
/// use goober_protocol::inbox::PutOffInboxItem;
///
/// async fn click(inbox: &Inbox, later: PutOffInboxItem) {
///     let _ = inbox.later(later).await;
/// }
/// ```
///
/// ```compile_fail
/// use goober_engine::inbox::Inbox;
/// use goober_protocol::inbox::TakeBackInboxItem;
///
/// async fn click(inbox: &Inbox, back: TakeBackInboxItem) {
///     let _ = inbox.unlater(back).await;
/// }
/// ```
#[cfg(doctest)]
pub mod inbox_origin {}
