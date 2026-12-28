//! Somebody who is not the user, and writes in a plan document. The tests of the plan
//! documents have all of these writers. Here one is enough: the assistant.

use goober_engine::plan_documents::{Caller, HasRead, Outcome};
use goober_engine::{AppOrigin, Context, Registry};
use goober_protocol::message::ErrorBody;
use goober_protocol::plan_documents::{EditPlanDocument, PlanDocumentEdit};
use serde::Deserialize;
use serde_json::json;

#[derive(Deserialize)]
struct Edit {
    id: String,
    base_version: u32,
    edits: Vec<PlanDocumentEdit>,
    /// Whether they have read files of the project before.
    #[serde(default)]
    files: bool,
}

pub fn add_methods(context: &Context, registry: &mut Registry) {
    let documents = context.plan_documents.clone();
    registry.method("test.others_edit", move |_: AppOrigin, it: Edit| {
        let documents = documents.clone();
        async move {
            let caller = Caller::Assistant {
                wrote_in: None,
                has_read: HasRead {
                    files: it.files,
                    ..HasRead::default()
                },
            };
            let edit = EditPlanDocument {
                id: it.id,
                base_version: it.base_version,
                edits: it.edits,
            };
            let written = documents.edit_for(caller, edit).await;
            let written = written.map_err(ErrorBody::from)?;
            let waits = match written.outcome {
                Outcome::Waits { proposal_id, .. } => Some(proposal_id),
                Outcome::Applied | Outcome::Unchanged => None,
            };
            Ok::<_, ErrorBody>(json!({"document": written.document.value, "waits": waits}))
        }
    });
}
