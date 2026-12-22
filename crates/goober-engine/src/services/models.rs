//! The models that Goober knows by name.
//!
//! The list comes with the app. Nobody is asked for it, so it says how old it
//! is, and a model that is not in it works as well. The only thing in it that
//! somebody has entered is a price.

use goober_chat::prices::listed;
use goober_chat::provider::ProviderId;
use goober_protocol::chat::ModelRates;
use goober_protocol::message::ErrorBody;
use goober_protocol::models::{ListModels, ListedModel, ModelList};
use goober_store::StoreError;

use crate::connection::AppOrigin;
use crate::database::Database;
use crate::registry::Registry;

use super::chat::model_prices;
use super::workspace::{Rows, WorkspaceError};

async fn list(database: Database, params: ListModels) -> Result<ModelList, WorkspaceError> {
    let provider = ProviderId::from_name(&params.provider).ok_or_else(|| {
        let known = ProviderId::ALL.map(ProviderId::as_str).join(", ");
        WorkspaceError::refused("provider_unknown", format!("provider: one of {known}"))
    })?;
    let models =
        database.run(move |store| store.read(|r| Ok::<_, WorkspaceError>(all(r, provider)?)));
    Ok(ModelList {
        models: models.await?,
    })
}

fn all(db: &impl Rows, provider: ProviderId) -> Result<Vec<ListedModel>, StoreError> {
    let mut models = Vec::new();
    for model in listed(provider) {
        let known = model_prices(db, provider, &model.id)?.model(provider, &model.id);
        // Every one of them comes with a price. A test of the list sees to it.
        let Some(price) = known.price else { continue };
        models.push(ListedModel {
            id: model.id.clone(),
            name: model.name.clone(),
            usual: model.usual,
            as_of: model.as_of.clone(),
            rates: ModelRates {
                input: price.rates.input.micro_usd_per_million(),
                cache_read: price.rates.cache_read.micro_usd_per_million(),
                cache_write: price.rates.cache_write.micro_usd_per_million(),
                output: price.rates.output.micro_usd_per_million(),
            },
        });
    }
    Ok(models)
}

pub(super) fn register(registry: &mut Registry, database: &Database) {
    let database = database.clone();
    registry.method(
        "models.list",
        move |_origin: AppOrigin, params: ListModels| {
            let done = list(database.clone(), params);
            async move { done.await.map_err(ErrorBody::from) }
        },
    );
}
