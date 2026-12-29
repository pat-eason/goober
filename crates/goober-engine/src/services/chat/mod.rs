//! Talking to agents.
//!
//! Each command is a method of [`Chat`] that takes who asks for it. The methods
//! of the protocol are in [`register`] and nowhere else, and there the one who
//! asks is the user. Whoever acts for somebody else calls the same command with
//! another [`Actor`].
//!
//! - `send` stores a message, which then waits for its turn.
//! - `runner` gives each conversation a task of its own, which takes one message
//!   after the other and lets the agents reply.
//! - `reply` is the turn of one agent, with as many requests as it takes.
//! - `turn` is the message that it writes, from the first request to the stored
//!   text.
//! - `reading` lets agents look at the files of their project.
//! - `skills` reads the skill that the user sends with a message.
//! - `till` is the only way to a provider, and keeps the books.
//! - `drafts` asks an agent for a text that is not part of the conversation.
//! - `documents` is what an agent can do with plan documents while it replies.
//! - `claude_plan` is the program of the user's that answers for their Claude plan.
//! - `messages` reads all of it back, and `purge` deletes it.
//! - `context_meter` says how much each agent has to read by now, and
//!   `reply_price` what its next reply can cost.
//! - `merges` reads what came out of threads. Ending a thread is the business of
//!   [`thread_merge`](super::thread_merge).
//! - `told` is how the agents learn what the user decided. Deciding is the
//!   business of [`decisions`](super::decisions).
//!
//! A conversation is the main line of a session or a thread in it, and all of
//! this is the same for both. `history` knows what a thread begins with, and
//! nothing else has to. A session can have several conversations going on at
//! once: each has its own queue and its own burst, and the limit of the day is
//! for all of them together.
//!
//! No text of a conversation is kept in memory, except the replies that are
//! being written and what their agents have read for them. Everything else is
//! read when it is needed. So a purge, which is refused while anybody who can
//! see the text is writing, has nothing to chase.

use std::collections::HashMap;
use std::path::Path;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::Duration;

use goober_chat::provider::ProviderRequest;
use goober_chat::tokens::{KnownPrefix, KnownPrefixes};
use goober_protocol::chat::{
    ContinueBurst, ListMessages, ModelName, PurgeText, SendMessage, SetLimits, SetPlanLimits,
    SetPrice,
};
use goober_protocol::claude_plan::{AskUsedUp, SetClaudePlan};
use goober_protocol::context_meter::ReadContext;
use goober_protocol::message::{Empty, ErrorBody};
use goober_protocol::skills::{ListSkills, MeasureSkill};
use goober_protocol::workspace::ById;
use goober_store::{Actor, Committed, Id, Reader, StoreError, WriteTx};

use crate::Secrets;
use crate::connection::AppOrigin;
use crate::database::Database;
use crate::registry::Registry;
use crate::subscriptions::Subscriptions;

use super::chatgpt_tokens::ChatGptTokens;
use super::plan_documents::PlanDocuments;
use super::workspace::WorkspaceError;

mod claude_plan;
mod clock;
mod context_meter;
mod documents;
mod drafts;
#[cfg(feature = "test-providers")]
mod fake;
mod history;
pub(super) mod merges;
mod messages;
mod names;
mod providers;
mod purge;
pub(super) mod reading;
mod recover;
mod reply;
mod reply_price;
mod runner;
mod send;
mod settings;
mod skills;
#[cfg(test)]
mod threads_tests;
mod till;
pub(super) mod told;
mod turn;

pub(super) use clock::now_ms;
pub use drafts::{Draft, DraftCosts, DraftPurpose, Drafted, Shown, Why};
pub(super) use drafts::{credits_pay, writer};
pub use history::{Counts, Place};
pub(super) use history::{can_reply, changed_since, last_deletion};
pub(super) use messages::{one_burst as stored_burst, stored as stored_message};
pub(super) use purge::purge_told;
pub(super) use send::can_go_on;
pub use send::{NewMessage, store_message};
pub(crate) use settings::{BURST_ASK, DAILY_STOP, PLAN_BURST, PLAN_DAILY};
pub(super) use settings::{day_limit, day_limit_since, plan_day_limit, prices as model_prices};
pub(super) use till::{Stop, Today, reached};

use claude_plan::PlanProgram;
use history::Recorded;
use providers::{ChatGptRoute, ClaudeRoute, Providers};
use reading::Reading;
use runner::Traffic;
use till::Till;
use turn::Open;

/// Why a command was not carried out.
pub type ChatError = WorkspaceError;

/// The commands and queries of this service. Copies are the same service.
#[derive(Clone)]
pub struct Chat {
    inner: Arc<Inner>,
}

struct Inner {
    database: Database,
    subscriptions: Subscriptions,
    till: Till,
    /// What is going on, so that it can be stopped and answered.
    traffic: Mutex<Traffic>,
    /// The replies that are being written, by message.
    open: Mutex<HashMap<Id, Open>>,
    /// What providers said about the length of the prompts of each agent in a
    /// session, for its threads as well as its main line. No text, only
    /// fingerprints of it. Gone after a restart. Until the next reply of an
    /// agent the size of its prompt goes by the books then, and the money that
    /// is set aside for it goes by an estimate of all of it.
    known: Mutex<HashMap<(Id, Id), KnownPrefixes>>,
    reading: Reading,
    skills: skills::Reading,
    /// For agents that write in them while they reply.
    documents: PlanDocuments,
    claude_plan: PlanProgram,
}

impl Chat {
    pub(crate) fn new(
        database: Database,
        subscriptions: Subscriptions,
        secrets: Secrets,
        chatgpt: ChatGptTokens,
        data_dir: &Path,
    ) -> Self {
        let claude_plan = PlanProgram::new(database.clone(), data_dir);
        let providers = Providers::new(
            ClaudeRoute::new(claude_plan.clone()),
            ChatGptRoute::new(chatgpt),
        );
        let clock = Arc::new(clock::SystemClock);
        let till = Till::new(database.clone(), secrets, providers, clock);
        Self {
            inner: Arc::new(Inner {
                documents: PlanDocuments::new(database.clone()),
                claude_plan,
                database,
                subscriptions,
                till,
                traffic: Mutex::default(),
                open: Mutex::default(),
                known: Mutex::default(),
                reading: Reading::default(),
                skills: skills::Reading::default(),
            }),
        }
    }

    /// How long the beginning of a request is, if a provider ever said so to
    /// this agent in this session. Without an answer that is certain it is the
    /// one in the books, which serves for the size and not for money.
    fn known(
        &self,
        session: &Id,
        agent: &Id,
        request: &ProviderRequest,
        recorded: Option<&Recorded>,
    ) -> Option<KnownPrefix> {
        let key = (session.clone(), agent.clone());
        // Copied, because the request can be long and others want the lock.
        let known = lock(&self.inner.known).get(&key).cloned();
        let certain = known.and_then(|known| known.longest(request).cloned());
        certain.or_else(|| {
            let it = recorded?;
            KnownPrefix::recorded(request, it.blocks, it.tokens, it.told_anew)
        })
    }

    async fn read<T: Send + 'static>(
        &self,
        job: impl FnOnce(&Reader<'_>) -> Result<T, ChatError> + Send + 'static,
    ) -> Result<T, ChatError> {
        self.inner.database.run(move |store| store.read(job)).await
    }

    async fn write<T: Send + 'static>(
        &self,
        job: impl FnOnce(&mut WriteTx<'_>) -> Result<T, ChatError> + Send + 'static,
    ) -> Result<Committed<T>, ChatError> {
        self.inner.database.run(move |store| store.write(job)).await
    }
}

/// Read something that a reply cannot go on without. A purge in any session
/// stops all reads for a moment and may end this one, which is no reason to
/// break off a conversation. A client that gets such an error asks again, and
/// here there is none.
pub(super) async fn look_up<T: Send + 'static>(
    database: &Database,
    job: impl Fn(&Reader<'_>) -> Result<T, StoreError> + Clone + Send + 'static,
) -> Result<T, StoreError> {
    let mut tries = 0;
    loop {
        let job = job.clone();
        match database.run(move |store| store.read(job)).await {
            Err(StoreError::ReadersBusy | StoreError::ReadExpired) if tries < 20 => {
                tries += 1;
                tokio::time::sleep(Duration::from_millis(50)).await;
            }
            done => return done,
        }
    }
}

/// Take a lock even if a thread panicked while holding it. What is behind these
/// is valid at every step.
fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Everything the app can ask this service for. The app acts for the user.
#[rustfmt::skip]
pub(super) fn register(registry: &mut Registry, chat: &Chat) {
    const USER: Actor = Actor::User;
    #[cfg(feature = "test-providers")]
    fake::register(registry, chat);
    reading::register(registry, chat);
    let mut on = Methods { registry, chat: chat.clone() };

    on.add("session.send_message", |it, p: SendMessage| async move {
        it.send_from_user(USER, p).await
    });
    on.add("session.send_waiting", |it, p: ById| async move { it.send_waiting(p.id).await });
    on.add("session.purge", |it, p: PurgeText| async move { it.purge_session(USER, p.id, p.copies).await });

    on.add("message.list", |it, p: ListMessages| async move { it.messages(p).await });
    on.add("message.get", |it, p: ById| async move { it.message(p.id).await });
    on.add("message.purge", |it, p: PurgeText| async move { it.purge_message(USER, p.id, p.copies).await });
    on.add("message.skill", |it, p: ById| async move { it.message_skill(p.id).await });
    on.add("skill.list", |it, p: ListSkills| async move { it.skills(p).await });
    on.add("skill.measure", |it, p: MeasureSkill| async move { it.measure_skill(p).await });

    on.add("context.meter", |it, p: ReadContext| async move { it.context_meter(p).await });

    on.add("burst.get", |it, p: ById| async move { it.burst(p.id).await });
    on.add("burst.stop", |it, p: ById| async move { it.stop(USER, p.id).await });
    on.add("burst.continue", |it, p: ContinueBurst| async move { it.go_on(USER, p).await });
    on.add("burst.answer_now", |it, p: ContinueBurst| async move { it.answer_now(USER, p).await });

    on.add("agent.file_access", |it, p: ById| async move { it.file_access(p.id).await });
    on.add("agent.try_files_again", |it, p: ById| async move { it.try_files_again(USER, p.id).await });
    on.add("message.files_read", |it, p: ById| async move { it.files_read(p.id).await });
    on.add("project.agent_reading", |it, p: ById| async move { it.agent_reading(p.id).await });

    on.add("limits.get", |it, _: Empty| async move { it.limits().await });
    on.add("limits.set", |it, p: SetLimits| async move { it.set_limits(USER, p).await });
    on.add("limits.get_plan", |it, _: Empty| async move { it.plan_limits().await });
    on.add("limits.set_plan", |it, p: SetPlanLimits| async move { it.set_plan_limits(USER, p).await });
    on.add("claude_plan.state", |it, _: Empty| async move { it.claude_plan().await });
    on.add("claude_plan.used_up", |it, p: AskUsedUp| async move { it.claude_plan_used_up(&p) });
    on.add("claude_plan.set_enabled", |it, p: SetClaudePlan| async move { it.set_claude_plan(USER, p).await });
    on.add("price.get", |it, p: ModelName| async move { it.price(p).await });
    on.add("price.set", |it, p: SetPrice| async move { it.set_price(USER, p).await });
    on.add("usage.today", |it, _: Empty| async move { it.usage_today().await });
    on.add("usage.session", |it, p: ById| async move { it.usage_session(p.id).await });
    on.add("provider.test", |it, p: ModelName| async move { it.test_provider(p).await });
}

struct Methods<'a> {
    registry: &'a mut Registry,
    chat: Chat,
}

impl Methods<'_> {
    fn add<P, R, F, Fut>(&mut self, name: &'static str, job: F)
    where
        P: serde::de::DeserializeOwned + Send + 'static,
        R: serde::Serialize,
        F: Fn(Chat, P) -> Fut + Send + Sync + 'static,
        Fut: Future<Output = Result<R, ChatError>> + Send + 'static,
    {
        let chat = self.chat.clone();
        self.registry
            .method(name, move |_origin: AppOrigin, params: P| {
                let done = job(chat.clone(), params);
                async move { done.await.map_err(ErrorBody::from) }
            });
    }
}
