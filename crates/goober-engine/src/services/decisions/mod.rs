//! The questions that come up while people and agents plan, and what the user
//! chose.
//!
//! `docs/DECISIONS.md` says what a decision is. What matters here:
//!
//! - **Only the user decides.** An answer comes from the [`AppOrigin`] of the
//!   app's own connection, which nothing else in the engine can make, and goes by
//!   the revision that was on the screen. [`Decisions::answer`] is the only place
//!   that sets one. The inbox calls it too.
//! - **Everything else is text.** An agent asks at the end of a message. The
//!   question is stored beside the conversation with its answers, and nothing
//!   happens because of it.
//! - **Nobody else speaks for the user.** What tells the agents is a message of
//!   Goober's own, in which every quote has the name of whoever wrote it. See
//!   [`told`](super::chat::told).
//! - **What was not chosen goes nowhere.** [`Decisions::for_handoff`] is all that
//!   a coding tool ever gets of a decision.
//! - **What waits** is what `waiting` finds, where it was asked. This service has
//!   no list of its own for that.
//! - What a decision says is content. Events, logs and errors have ids and
//!   numbers.
//!
//! - **A version is never changed.** Whatever the user writes makes a new one, in
//!   which every text that was there before still has whoever wrote it.
//!
//! The parts: `raise` takes questions in, `rows` reads them back, `version` has
//! what one says, `answer` has the commands with which the user decides, `change`
//! those for later, and `own` what they write themselves. `tell` says what the
//! agents have to know after each of these, and `handoff` what a build is told.
//! `reply_price` says what it costs when an agent goes on with an answer. `setting`
//! turns the asking on and off, `follow` says what happens to decisions
//! when the conversation they came from is let go or deleted, `outside` is for
//! those who act for the user or are connected to Goober, and `words` is what
//! Goober says about a message that asked something.

use goober_protocol::decisions::{
    AnswerDecision, ListDecisionBlocks, ListDecisions, ListPastDecisions, MoveDecision, PriceReply,
    SetDecisionsSuggest,
};
use goober_protocol::decisions_change::{AddDecision, ChangeDecision, EditDecision, ShownDecision};
use goober_protocol::message::ErrorBody;
use goober_protocol::workspace::ById;
use goober_store::{ContentKind, Reader, WriteTx};

use crate::connection::AppOrigin;
use crate::database::Database;
use crate::registry::Registry;

use super::chat::Chat;
use super::workspace::WorkspaceError;

mod answer;
mod change;
mod follow;
mod handoff;
mod outside;
mod own;
mod raise;
mod reply_price;
mod rows;
mod setting;
mod tell;
mod version;
mod words;

pub(super) use answer::{goes_on_in, is_whole};
pub(super) use follow::{
    Concerned, Origin, briefs, concerned, copies, forget, plan_is_gone, thread_back, thread_let_go,
    told_of,
};
pub use handoff::{as_part, for_envelope, given, not_started, record, sent, since_preview};
pub(super) use outside::check_shared;
pub use outside::{
    AssistantDecision, AssistantDecisions, Caller, NewDecision, OutsideDecision, OutsideDecisions,
    Raised,
};
#[cfg(feature = "test-providers")]
pub(super) use raise::set_fault;
pub(super) use raise::{collect, spoken};
pub(super) use rows::{find, shown, version_of, writer};
pub(super) use setting::is_on;
pub(super) use tell::deliver;

/// Why a command was not carried out.
pub type DecisionError = WorkspaceError;

/// A question, an answer, or the reason for one.
const DECISION: ContentKind = ContentKind("decision");

/// The commands and queries of this service. Copies are the same service.
///
/// Who acts for the user can read and cannot decide:
///
/// ```compile_fail
/// use goober_engine::decisions::Decisions;
/// use goober_protocol::decisions::AnswerDecision;
/// use goober_store::Actor;
///
/// async fn decide(decisions: &Decisions, params: AnswerDecision) {
///     let _ = decisions.answer(&Actor::Assistant, params).await;
/// }
/// ```
///
/// Not even the one that asked, however it is connected:
///
/// ```compile_fail
/// use goober_engine::decisions::{Caller, Decisions};
/// use goober_protocol::decisions::AnswerDecision;
///
/// async fn decide(decisions: &Decisions, who: &Caller, params: AnswerDecision) {
///     let _ = decisions.answer(who, params).await;
/// }
/// ```
///
/// ```
/// use goober_engine::AppOrigin;
/// use goober_engine::decisions::{Caller, Decisions, NewDecision};
/// use goober_protocol::decisions::{AnswerDecision, ListDecisions};
///
/// async fn decide(decisions: &Decisions, origin: &AppOrigin, params: AnswerDecision) {
///     let _ = decisions.answer(origin, params).await;
/// }
/// async fn ask(decisions: &Decisions, who: Caller, new: NewDecision, which: ListDecisions) {
///     let _ = decisions.raise(who, new).await;
///     let _ = decisions.list(which).await;
/// }
/// ```
///
/// Nor can it put a decision into the plan of another session, or give one back
/// to the builds that was set aside:
///
/// ```compile_fail
/// use goober_engine::decisions::Decisions;
/// use goober_protocol::decisions::MoveDecision;
/// use goober_store::Actor;
///
/// async fn move_it(decisions: &Decisions, params: MoveDecision) {
///     let _ = decisions.move_to(&Actor::Assistant, params).await;
/// }
/// ```
///
/// ```compile_fail
/// use goober_engine::decisions::Decisions;
/// use goober_store::Actor;
///
/// async fn restore(decisions: &Decisions, id: String) {
///     let _ = decisions.restore(&Actor::Assistant, id).await;
/// }
/// ```
///
/// ```
/// use goober_engine::AppOrigin;
/// use goober_engine::decisions::Decisions;
/// use goober_protocol::decisions::MoveDecision;
///
/// async fn change(decisions: &Decisions, origin: &AppOrigin, params: MoveDecision, id: String) {
///     let _ = decisions.move_to(origin, params).await;
///     let _ = decisions.restore(origin, id).await;
/// }
/// ```
///
/// Nor can it change what the user has decided, take that back, or make a question
/// go away:
///
/// ```compile_fail
/// use goober_engine::decisions::{Caller, Decisions};
/// use goober_protocol::decisions_change::ChangeDecision;
///
/// async fn change(decisions: &Decisions, who: &Caller, params: ChangeDecision) {
///     let _ = decisions.change(who, params).await;
/// }
/// ```
///
/// ```compile_fail
/// use goober_engine::decisions::{Caller, Decisions};
/// use goober_protocol::decisions_change::ShownDecision;
///
/// async fn reopen(decisions: &Decisions, who: &Caller, shown: ShownDecision) {
///     let _ = decisions.reopen(who, shown).await;
/// }
/// ```
///
/// ```compile_fail
/// use goober_engine::decisions::Decisions;
/// use goober_protocol::decisions_change::ShownDecision;
/// use goober_store::Actor;
///
/// async fn drop_it(decisions: &Decisions, shown: ShownDecision) {
///     let _ = decisions.drop(&Actor::Assistant, shown).await;
/// }
/// ```
///
/// Nor can it give a question other words, or ask one in the name of the user:
///
/// ```compile_fail
/// use goober_engine::decisions::{Caller, Decisions};
/// use goober_protocol::decisions_change::EditDecision;
///
/// async fn edit(decisions: &Decisions, who: &Caller, params: EditDecision) {
///     let _ = decisions.edit(who, params).await;
/// }
/// ```
///
/// ```compile_fail
/// use goober_engine::decisions::{Caller, Decisions};
/// use goober_protocol::decisions_change::AddDecision;
///
/// async fn add(decisions: &Decisions, who: &Caller, params: AddDecision) {
///     let _ = decisions.add(who, params).await;
/// }
/// ```
///
/// ```
/// use goober_engine::AppOrigin;
/// use goober_engine::decisions::Decisions;
/// use goober_protocol::decisions_change::{
///     AddDecision, ChangeDecision, EditDecision, ShownDecision,
/// };
///
/// async fn change(decisions: &Decisions, origin: &AppOrigin, params: ChangeDecision) {
///     let _ = decisions.change(origin, params).await;
/// }
/// async fn reopen(decisions: &Decisions, origin: &AppOrigin, shown: ShownDecision) {
///     let _ = decisions.reopen(origin, shown).await;
/// }
/// async fn drop_it(decisions: &Decisions, origin: &AppOrigin, shown: ShownDecision) {
///     let _ = decisions.drop(origin, shown).await;
/// }
/// async fn edit(decisions: &Decisions, origin: &AppOrigin, params: EditDecision) {
///     let _ = decisions.edit(origin, params).await;
/// }
/// async fn add(decisions: &Decisions, origin: &AppOrigin, params: AddDecision) {
///     let _ = decisions.add(origin, params).await;
/// }
/// ```
#[derive(Clone)]
pub struct Decisions {
    database: Database,
    chat: Chat,
}

impl Decisions {
    pub(crate) fn new(database: Database, chat: Chat) -> Self {
        Self { database, chat }
    }

    async fn read<T: Send + 'static>(
        &self,
        job: impl FnOnce(&Reader<'_>) -> Result<T, DecisionError> + Send + 'static,
    ) -> Result<T, DecisionError> {
        self.database.run(move |store| store.read(job)).await
    }

    async fn write<T: Send + 'static>(
        &self,
        job: impl FnOnce(&mut WriteTx<'_>) -> Result<T, DecisionError> + Send + 'static,
    ) -> Result<T, DecisionError> {
        let done = self.database.run(move |store| store.write(job)).await?;
        Ok(done.value)
    }
}

/// Everything the app can ask this service for.
#[rustfmt::skip]
pub(super) fn register(registry: &mut Registry, decisions: &Decisions) {
    let mut on = Methods { registry, decisions: decisions.clone() };

    on.add("decisions.list", |it, _, p: ListDecisions| async move { it.list(p).await });
    on.add("decisions.past", |it, _, p: ListPastDecisions| async move { it.past(p).await });
    on.add("decisions.get", |it, _, p: ById| async move { it.decision(p.id).await });
    on.add("decisions.blocks", |it, _, p: ListDecisionBlocks| async move { it.blocks(p).await });
    on.add("decisions.for_handoff", |it, _, p: ById| async move { it.for_handoff(p.id).await });
    on.add("decisions.reply_price", |it, _, p: PriceReply| async move { it.reply_price(p).await });
    on.add("decisions.of_run", |it, _, p: ById| async move { it.of_run(p.id).await });

    on.add("decisions.answer", |it, app, p: AnswerDecision| async move { it.answer(&app, p).await });
    on.add("decisions.move", |it, app, p: MoveDecision| async move { it.move_to(&app, p).await });
    on.add("decisions.restore", |it, app, p: ById| async move { it.restore(&app, p.id).await });
    on.add("decisions.add", |it, app, p: AddDecision| async move { it.add(&app, p).await });
    on.add("decisions.edit", |it, app, p: EditDecision| async move { it.edit(&app, p).await });
    on.add("decisions.change", |it, app, p: ChangeDecision| async move { it.change(&app, p).await });
    on.add("decisions.reopen", |it, app, p: ShownDecision| async move { it.reopen(&app, p).await });
    on.add("decisions.drop", |it, app, p: ShownDecision| async move { it.drop(&app, p).await });

    on.add("project.set_decisions_suggest", |it, app, p: SetDecisionsSuggest| async move { it.set_suggest(&app, p).await });
    on.add("project.decisions_suggest_price", |it, _, p: ById| async move { it.suggest_price(p.id).await });
}

struct Methods<'a> {
    registry: &'a mut Registry,
    decisions: Decisions,
}

impl Methods<'_> {
    fn add<P, R, F, Fut>(&mut self, name: &'static str, job: F)
    where
        P: serde::de::DeserializeOwned + Send + 'static,
        R: serde::Serialize,
        F: Fn(Decisions, AppOrigin, P) -> Fut + Send + Sync + 'static,
        Fut: Future<Output = Result<R, DecisionError>> + Send + 'static,
    {
        let decisions = self.decisions.clone();
        self.registry
            .method(name, move |origin: AppOrigin, params: P| {
                let done = job(decisions.clone(), origin, params);
                async move { done.await.map_err(ErrorBody::from) }
            });
    }
}

fn no_decision() -> DecisionError {
    DecisionError::refused("decision_not_found", "there is no such decision")
}
