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
//! `words` which form a text has, `change` writes, and `rows` reads.

use goober_protocol::message::ErrorBody;
use goober_protocol::plan_documents::{
    CreatePlanDocument, GetPlanDocument, ListPlanDocuments, PlanDocument, PlanDocumentHistory,
    RenamePlanDocument, SavePlanDocument,
};
use goober_protocol::workspace::{ById, Versioned};
use goober_store::{ContentKind, Id, Reader, StoreError, WriteTx};

use crate::connection::AppOrigin;
use crate::database::Database;
use crate::registry::Registry;

use super::workspace::{WorkspaceError, versioned};
use change::{Change, change, create};
use who::Who;

mod change;
mod lines;
#[cfg(test)]
mod model_tests;
mod place;
mod rows;
#[cfg(test)]
mod testing;
mod who;
mod words;

pub use who::{Caller, HasRead, WroteIn};

/// Why a command was not carried out.
pub type DocumentError = WorkspaceError;

/// The text of a version.
const BODY: ContentKind = ContentKind("plan_document");
const TITLE: ContentKind = ContentKind("plan_document_title");

/// The commands and queries of this service. Copies are the same service.
///
/// Who is not the user can neither send a whole text nor change a title:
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
/// ```
/// use goober_engine::AppOrigin;
/// use goober_engine::plan_documents::PlanDocuments;
/// use goober_protocol::plan_documents::{RenamePlanDocument, SavePlanDocument};
///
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
        let done = self.database.run(move |store| store.write(job)).await?;
        Ok(done.value)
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
    ) -> Result<Versioned<PlanDocument>, DocumentError> {
        let who = Who::from(who);
        let title = words::title(&new.title)?;
        let text = words::with_line_feeds(new.text);
        let text = words::written_out(&text).into_owned();
        self.command(move |tx| create(tx, &who, &new.session_id, title, text))
            .await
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
        self.command(move |tx| change(tx, &who, &id, new).map(|()| id))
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
        self.command(move |tx| change(tx, &who, &id, new).map(|()| id))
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

    on.add("docs.create", |it, app, p: CreatePlanDocument| async move { it.create(&app, p).await });
    on.add("docs.save", |it, app, p: SavePlanDocument| async move { it.save(&app, p).await });
    on.add("docs.rename", |it, app, p: RenamePlanDocument| async move { it.rename(&app, p).await });
    on.add("docs.archive", |it, app, p: ById| async move { it.archive(&app, p.id).await });
    on.add("docs.unarchive", |it, app, p: ById| async move { it.unarchive(&app, p.id).await });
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
