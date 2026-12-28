//! Documents that the user and the agents write while they plan.
//!
//! `docs/PLAN-DOCUMENTS.md` says what they are for. What matters here:
//!
//! - **Nobody writes over the user.** Everything that changes a document goes
//!   through `change::change`, which knows who asks. Only the [`AppOrigin`] of
//!   the app's own connection is the user, and nothing else in the engine can
//!   make one.
//! - **Who wrote a line is stored when it is written**, and never found out later
//!   by comparing versions. See `lines`.
//! - **A version is never changed.** Whatever is different makes a new one, and
//!   so does taking something back.
//! - **There is one form of the text.** What somebody reads is what is stored. See
//!   `words`.
//! - What a document says, and what it is called, is content. Events, logs and
//!   errors have ids and numbers.
//!
//! The parts: `who` says who can ask for something, `lines` who wrote which line,
//! `words` which form a text has, and `keys` what is left out of it. `edits` finds
//! passages in a text and changes them. `change` writes, `proposals` lets
//! something wait, `seen` and `place` keep what is true of the document and not of
//! its text, `rows` reads, `compare` shows what is new, `brief` gives a document to
//! a build, `purge` deletes, and `follow` is for when somebody deletes what was said.

use goober_protocol::message::ErrorBody;
use goober_protocol::plan_documents::{
    CreatePlanDocument, EditPlanDocument, GetPlanDocument, ListPlanDocuments, MovePlanDocument,
    PlanDocument, PlanDocumentHistory, PlanDocumentProposalId, RenamePlanDocument,
    RestorePlanDocument, SavePlanDocument, SeenPlanDocument,
};
use goober_protocol::workspace::{ById, Versioned};
use goober_store::{ContentKind, Id, Reader, Store, StoreError, WriteTx};

use crate::connection::AppOrigin;
use crate::database::Database;
use crate::registry::Registry;

use super::workspace::{WorkspaceError, versioned};
use change::{Change, Done, change, create};
use edits::Edits;
use who::Who;

mod brief;
mod change;
mod compare;
mod edits;
pub(super) mod follow;
mod keys;
mod lines;
#[cfg(test)]
mod model_tests;
mod place;
mod proposals;
pub(super) mod purge;
mod rows;
#[cfg(test)]
mod search_tests;
mod seen;
#[cfg(test)]
pub(super) mod testing;
mod who;
mod words;

pub(super) use brief::{ForBuild, for_build, given};
pub(super) use rows::in_the_plan;
pub use who::{Caller, HasRead, WroteIn};
pub(super) use words::for_others;

/// Why a command was not carried out.
pub type DocumentError = WorkspaceError;

/// The text of a version.
const BODY: ContentKind = ContentKind("plan_document");
const TITLE: ContentKind = ContentKind("plan_document_title");
/// Of a proposal.
const EDITS: ContentKind = ContentKind("plan_document_edits");

/// What became of something that somebody else than the user wrote. Whoever wrote
/// it has to be told all of this.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Written {
    /// As it is now. Another change has to name this version.
    pub document: Versioned<PlanDocument>,
    pub outcome: Outcome,
    /// Something looked like a key, and is not in what was stored.
    pub keys_left_out: bool,
}

/// Whether the text is another one now.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Outcome {
    Applied,
    /// It says all of this already.
    Unchanged,
    /// Nothing is different until the user takes it.
    Waits {
        proposal_id: String,
        /// An earlier change of the same writer was waiting, and is over now.
        instead_of_another: bool,
    },
}

/// Lets a test hold whatever is about to be written into a document, so that
/// something else can happen in the meantime.
#[cfg(feature = "test-providers")]
pub(super) mod hold {
    use std::sync::{Condvar, Mutex, MutexGuard, PoisonError};

    struct State {
        is_on: bool,
        waiting: usize,
    }

    static STATE: Mutex<State> = Mutex::new(State {
        is_on: false,
        waiting: 0,
    });
    static OVER: Condvar = Condvar::new();

    fn state() -> MutexGuard<'static, State> {
        STATE.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// On a thread that may block, and before there is a transaction.
    pub(super) fn wait() {
        let mut now = state();
        now.waiting += 1;
        while now.is_on {
            now = OVER.wait(now).unwrap_or_else(PoisonError::into_inner);
        }
        now.waiting -= 1;
    }

    /// Hold them from now on, or let all of them go. Says how many are held.
    pub(in crate::services) fn set(is_on: bool) -> usize {
        let mut now = state();
        now.is_on = is_on;
        OVER.notify_all();
        now.waiting
    }
}

/// The commands and queries of this service. Copies are the same service.
///
/// Who is not the user can neither send a whole text nor go back to an older one,
/// nor change a title, nor take what waits for the user:
///
/// ```compile_fail
/// use goober_engine::plan_documents::{Caller, PlanDocuments};
/// use goober_protocol::plan_documents::SavePlanDocument;
///
/// async fn save(documents: &PlanDocuments, who: Caller, params: SavePlanDocument) {
///     let _ = documents.save(&who, params).await;
/// }
/// ```
///
/// ```compile_fail
/// use goober_engine::plan_documents::{Caller, PlanDocuments};
/// use goober_protocol::plan_documents::RenamePlanDocument;
///
/// async fn rename(documents: &PlanDocuments, who: Caller, params: RenamePlanDocument) {
///     let _ = documents.rename(&who, params).await;
/// }
/// ```
///
/// ```compile_fail
/// use goober_engine::plan_documents::{Caller, PlanDocuments};
/// use goober_protocol::plan_documents::PlanDocumentProposalId;
///
/// async fn take(documents: &PlanDocuments, who: Caller, params: PlanDocumentProposalId) {
///     let _ = documents.take(&who, params).await;
/// }
/// ```
///
/// ```compile_fail
/// use goober_engine::plan_documents::{Caller, PlanDocuments};
/// use goober_protocol::plan_documents::RestorePlanDocument;
///
/// async fn restore(documents: &PlanDocuments, who: Caller, params: RestorePlanDocument) {
///     let _ = documents.restore(&who, params).await;
/// }
/// ```
///
/// ```
/// use goober_engine::AppOrigin;
/// use goober_engine::plan_documents::PlanDocuments;
/// use goober_protocol::plan_documents::{
///     PlanDocumentProposalId, RenamePlanDocument, RestorePlanDocument, SavePlanDocument,
/// };
///
/// async fn restore(documents: &PlanDocuments, origin: &AppOrigin, params: RestorePlanDocument) {
///     let _ = documents.restore(origin, params).await;
/// }
/// async fn take(documents: &PlanDocuments, origin: &AppOrigin, params: PlanDocumentProposalId) {
///     let _ = documents.take(origin, params).await;
/// }
/// async fn save(documents: &PlanDocuments, origin: &AppOrigin, params: SavePlanDocument) {
///     let _ = documents.save(origin, params).await;
/// }
/// async fn rename(documents: &PlanDocuments, origin: &AppOrigin, params: RenamePlanDocument) {
///     let _ = documents.rename(origin, params).await;
/// }
/// ```
#[derive(Clone)]
pub struct PlanDocuments {
    database: Database,
}

impl PlanDocuments {
    pub(crate) fn new(database: Database) -> Self {
        Self { database }
    }

    async fn read<T: Send + 'static>(
        &self,
        job: impl FnOnce(&Reader<'_>) -> Result<T, DocumentError> + Send + 'static,
    ) -> Result<T, DocumentError> {
        self.database.run(move |store| store.read(job)).await
    }

    async fn write<T: Send + 'static>(
        &self,
        job: impl FnOnce(&mut WriteTx<'_>) -> Result<T, DocumentError> + Send + 'static,
    ) -> Result<T, DocumentError> {
        let job = move |store: &Store| {
            #[cfg(feature = "test-providers")]
            hold::wait();
            store.write(job)
        };
        Ok(self.database.run(job).await?.value)
    }

    /// The document as it is after `job`.
    async fn command(
        &self,
        job: impl FnOnce(&mut WriteTx<'_>) -> Result<Id, DocumentError> + Send + 'static,
    ) -> Result<Versioned<PlanDocument>, DocumentError> {
        self.write(move |tx| {
            let id = job(tx)?;
            versioned(tx, rows::find(tx, &id)?)
        })
        .await
    }

    /// Begin a document. An empty text is one too.
    pub async fn create(
        &self,
        origin: &AppOrigin,
        params: CreatePlanDocument,
    ) -> Result<Versioned<PlanDocument>, DocumentError> {
        let who = Who::user(origin);
        let title = words::title(&params.title)?;
        let text = words::with_line_feeds(params.text);
        self.command(move |tx| create(tx, &who, &params.session_id, title, text))
            .await
    }

    /// The same for somebody else than the user. An agent can only begin one in the
    /// plan of its own session.
    pub async fn create_for(
        &self,
        who: Caller,
        new: CreatePlanDocument,
    ) -> Result<Written, DocumentError> {
        let who = Who::from(who);
        let (title, in_title) = words::title_of_others(&new.title)?;
        let (text, in_text) = words::clean(new.text)?;
        let job = move |tx: &mut WriteTx<'_>| create(tx, &who, &new.session_id, title, text);
        Ok(Written {
            document: self.command(job).await?,
            outcome: Outcome::Applied,
            keys_left_out: in_title || in_text,
        })
    }

    /// Change some passages. All lines that they are in are the user's then.
    pub async fn edit(
        &self,
        origin: &AppOrigin,
        params: EditPlanDocument,
    ) -> Result<Versioned<PlanDocument>, DocumentError> {
        let who = Who::user(origin);
        let id = rows::parse(&params.id)?;
        let new = Change::Edits {
            base: params.base_version,
            edits: Edits::by_the_user(params.edits)?,
        };
        self.command(move |tx| change(tx, &who, &id, new).map(|_| id))
            .await
    }

    /// The same for somebody else than the user. As soon as one of the edits
    /// touches what the user wrote or took, all of them wait for the user, and so
    /// does everything that a connected tool wants to change.
    pub async fn edit_for(
        &self,
        who: Caller,
        params: EditPlanDocument,
    ) -> Result<Written, DocumentError> {
        let who = Who::from(who);
        let id = rows::parse(&params.id)?;
        let edits = Edits::by_others(params.edits)?;
        let keys_left_out = edits.keys_left_out;
        let new = Change::Edits {
            base: params.base_version,
            edits,
        };
        let job = move |tx: &mut WriteTx<'_>| {
            let done = change(tx, &who, &id, new)?;
            Ok((versioned(tx, rows::find(tx, &id)?)?, done))
        };
        let (document, done) = self.write(job).await?;
        Ok(Written {
            document,
            outcome: match done {
                Done::Changed => Outcome::Applied,
                Done::Same => Outcome::Unchanged,
                Done::Waits { proposal, instead } => Outcome::Waits {
                    proposal_id: proposal.to_string(),
                    instead_of_another: instead,
                },
                Done::Stale => return Err(fault("an edit is no proposal")),
            },
            keys_left_out,
        })
    }

    /// The whole text, from the user's editor. What they left alone stays with
    /// whoever wrote it.
    pub async fn save(
        &self,
        origin: &AppOrigin,
        params: SavePlanDocument,
    ) -> Result<Versioned<PlanDocument>, DocumentError> {
        let who = Who::user(origin);
        let id = rows::parse(&params.id)?;
        let new = Change::Text {
            base: params.base_version,
            text: words::with_line_feeds(params.text),
        };
        self.command(move |tx| change(tx, &who, &id, new).map(|_| id))
            .await
    }

    /// The text and the title of an older version again, as a new one. Each line
    /// has the writer that it had there.
    pub async fn restore(
        &self,
        origin: &AppOrigin,
        params: RestorePlanDocument,
    ) -> Result<Versioned<PlanDocument>, DocumentError> {
        let who = Who::user(origin);
        let id = rows::parse(&params.id)?;
        let new = Change::Restore {
            base: params.base_version,
            version: params.version,
        };
        self.command(move |tx| change(tx, &who, &id, new).map(|_| id))
            .await
    }

    /// Another title for the same text.
    pub async fn rename(
        &self,
        origin: &AppOrigin,
        params: RenamePlanDocument,
    ) -> Result<Versioned<PlanDocument>, DocumentError> {
        let who = Who::user(origin);
        let id = rows::parse(&params.id)?;
        let new = Change::Title(words::title(&params.title)?);
        self.command(move |tx| change(tx, &who, &id, new).map(|_| id))
            .await
    }
}

/// Everything the app can ask this service for.
#[rustfmt::skip]
pub(super) fn register(registry: &mut Registry, documents: &PlanDocuments) {
    let mut on = Methods { registry, documents: documents.clone() };

    on.add("docs.list", |it, _, p: ListPlanDocuments| async move { it.list(p).await });
    on.add("docs.get", |it, _, p: GetPlanDocument| async move { it.get(p).await });
    on.add("docs.history", |it, _, p: PlanDocumentHistory| async move { it.history(p).await });
    on.add("docs.changes", |it, _, p: ById| async move { it.changes(p).await });

    on.add("docs.create", |it, app, p: CreatePlanDocument| async move { it.create(&app, p).await });
    on.add("docs.edit", |it, app, p: EditPlanDocument| async move { it.edit(&app, p).await });
    on.add("docs.save", |it, app, p: SavePlanDocument| async move { it.save(&app, p).await });
    on.add("docs.restore", |it, app, p: RestorePlanDocument| async move { it.restore(&app, p).await });
    on.add("docs.rename", |it, app, p: RenamePlanDocument| async move { it.rename(&app, p).await });
    on.add("docs.take", |it, app, p: PlanDocumentProposalId| async move { it.take(&app, p).await });
    on.add("docs.leave", |it, app, p: PlanDocumentProposalId| async move { it.leave(&app, p).await });
    on.add("docs.seen", |it, app, p: SeenPlanDocument| async move { it.seen(&app, p).await });
    on.add("docs.archive", |it, app, p: ById| async move { it.archive(&app, p.id).await });
    on.add("docs.unarchive", |it, app, p: ById| async move { it.unarchive(&app, p.id).await });
    on.add("docs.move", |it, app, p: MovePlanDocument| async move { it.move_to(&app, p).await });
    on.add("docs.purge", |it, app, p: ById| async move { it.purge(&app, p.id).await });
}

struct Methods<'a> {
    registry: &'a mut Registry,
    documents: PlanDocuments,
}

impl Methods<'_> {
    fn add<P, R, F, Fut>(&mut self, name: &'static str, job: F)
    where
        P: serde::de::DeserializeOwned + Send + 'static,
        R: serde::Serialize,
        F: Fn(PlanDocuments, AppOrigin, P) -> Fut + Send + Sync + 'static,
        Fut: Future<Output = Result<R, DocumentError>> + Send + 'static,
    {
        let documents = self.documents.clone();
        self.registry
            .method(name, move |origin: AppOrigin, params: P| {
                let done = job(documents.clone(), origin, params);
                async move { done.await.map_err(ErrorBody::from) }
            });
    }
}

/// Something that can't be if this service is right. Nothing is written then.
fn fault(why: &str) -> DocumentError {
    StoreError::Invalid(why.to_owned()).into()
}

const NOT_FOUND: &str = "document_not_found";

fn no_document() -> DocumentError {
    DocumentError::refused(NOT_FOUND, "there is no such document")
}
