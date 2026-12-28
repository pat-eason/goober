//! The models that Goober knows by name.
//!
//! The list comes with the app. Nobody is asked for it, so it says how old it
//! is, and a model that is not in it works as well. The only thing in it that
//! somebody has entered is a price.
//!
//! The one exception is a ChatGPT plan. Which models it has OpenAI says to whoever
//! is signed in, and nobody else can know. It is asked when the user wants to see the
//! list, and not before.

use goober_chat::prices::listed;
use goober_chat::provider::ProviderId;
use goober_protocol::chat::ModelRates;
use goober_protocol::message::ErrorBody;
use goober_protocol::models::{ListModels, ListedModel, ModelList};
use goober_store::{Actor, StoreError};

use crate::connection::AppOrigin;
use crate::database::Database;
use crate::registry::Registry;

use super::Context;
use super::chat::{Chat, model_prices};
use super::workspace::{Rows, WorkspaceError};

/// The list for the assistant, or for a tool outside of Goober. OpenAI is asked with the
/// user's sign-in and only for something that the user does in the app, so nobody who
/// acts for them can say that it should be. An outside tool hears nothing of a ChatGPT
/// plan at all: the answer says whether somebody is signed in.
pub async fn list_for_tool(
    context: &Context,
    who: Actor,
    params: ListModels,
) -> Result<ModelList, ErrorBody> {
    let is_private = params.provider == ProviderId::ChatGpt.as_str() && who != Actor::Assistant;
    if is_private || params.ask == Some(true) {
        let why = "only the app can ask for this list";
        return Err(ErrorBody::new("models_not_for_tools", why));
    }
    let (database, chat) = (context.database.clone(), context.chat.clone());
    let done = list(database, chat, None, params).await;
    done.map_err(ErrorBody::from)
}

/// `by` is there when a company may be asked.
async fn list(
    database: Database,
    chat: Chat,
    by: Option<AppOrigin>,
    params: ListModels,
) -> Result<ModelList, WorkspaceError> {
    let provider = ProviderId::from_name(&params.provider).ok_or_else(|| {
        let known = ProviderId::ALL.map(ProviderId::as_str).join(", ");
        WorkspaceError::refused("provider_unknown", format!("provider: one of {known}"))
    })?;
    if provider == ProviderId::ChatGpt {
        return chat.plan_models(provider, by).await;
    }
    let models =
        database.run(move |store| store.read(|r| Ok::<_, WorkspaceError>(all(r, provider)?)));
    Ok(ModelList {
        models: models.await?,
        missing: None,
    })
}

fn all(db: &impl Rows, provider: ProviderId) -> Result<Vec<ListedModel>, StoreError> {
    let mut models = Vec::new();
    for model in listed(provider) {
        let known = model_prices(db, provider, &model.id)?.model(provider, &model.id);
        // Only those of a plan come without a price. A test of the list sees to it.
        models.push(ListedModel {
            id: model.id.clone(),
            name: model.name.clone(),
            usual: model.usual,
            as_of: model.as_of.clone(),
            rates: known.price.map(|price| ModelRates {
                input: price.rates.input.micro_usd_per_million(),
                cache_read: price.rates.cache_read.micro_usd_per_million(),
                cache_write: price.rates.cache_write.micro_usd_per_million(),
                output: price.rates.output.micro_usd_per_million(),
            }),
        });
    }
    Ok(models)
}

pub(super) fn register(registry: &mut Registry, database: &Database, chat: &Chat) {
    let (database, chat) = (database.clone(), chat.clone());
    registry.method(
        "models.list",
        move |origin: AppOrigin, params: ListModels| {
            let by = (params.ask == Some(true)).then_some(origin);
            let done = list(database.clone(), chat.clone(), by, params);
            async move { done.await.map_err(ErrorBody::from) }
        },
    );
}
