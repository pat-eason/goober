//! The user's LiteLLM proxy: where it is, its key, and which of its models are
//! used.
//!
//! Two things must never happen: that a key reaches an address it was not
//! entered for, and that a conversation reaches an address before the user has
//! said whether there is a key for it. So there is one command for both,
//! [`LiteLlmSettings::set`], which takes no address without a word about the
//! key, and the address and that word are stored in one transaction.
//!
//! What is stored does not decide by itself. The till reads it with [`chosen`]
//! once for each request, and looks for the key under a name that is made from
//! the address it has just read. Whatever is in the Keychain for another
//! address is out of its reach, also when something here went wrong half way.

use std::sync::Arc;

use goober_chat::provider::Address;
use goober_protocol::litellm::{
    CheckAddress, LiteLlmAddress, LiteLlmKey, LiteLlmModels, LiteLlmSetup, SetLiteLlm,
    SetLiteLlmModels,
};
use goober_protocol::message::{Empty, ErrorBody};
use goober_protocol::settings::SettingsChanged;
use goober_protocol::workspace::Versioned;
use goober_secrets::name_for_address;
use goober_store::{Actor, StoreError};
use serde_json::{Value as Json, json};
use tokio::sync::Mutex;

use crate::Secrets;
use crate::connection::AppOrigin;
use crate::database::Database;
use crate::registry::Registry;
use crate::settings_registry::{
    AUTH_KEPT, AUTH_NOT_NEEDED, LITELLM_ADDRESS, LITELLM_AUTH, LITELLM_MODELS,
};

use super::chat::Chat;
use super::settings::{check_owner, current, set_own};
use super::workspace::secrets::{ask, sendable};
use super::workspace::{Rows, WorkspaceError, versioned, words};

/// Why a command was not carried out.
type LiteLlmError = WorkspaceError;

/// What the user has set up, read in one go.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct Chosen {
    pub address: Address,
    pub auth: Auth,
    /// The models that agents may use.
    pub models: Vec<String>,
}

/// What the user has said about a key for an address.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Auth {
    /// Nothing yet, so nothing may be sent.
    Undecided,
    Kept,
    NotNeeded,
}

impl Chosen {
    /// What the key for this address is called where keys are kept.
    pub(super) fn key_name(&self) -> String {
        key_name(&self.address)
    }
}

fn key_name(address: &Address) -> String {
    name_for_address("litellm", address.as_str())
}

/// None when there is no address, or one that the rules do not allow.
pub(super) fn chosen(db: &impl Rows) -> Result<Option<Chosen>, StoreError> {
    let address = current(db, LITELLM_ADDRESS)?;
    let Some(Ok(address)) = address.as_str().map(Address::parse) else {
        return Ok(None);
    };
    let auth = match current(db, LITELLM_AUTH)?.as_str() {
        Some(AUTH_KEPT) => Auth::Kept,
        Some(AUTH_NOT_NEEDED) => Auth::NotNeeded,
        _ => Auth::Undecided,
    };
    let models = serde_json::from_value(current(db, LITELLM_MODELS)?).unwrap_or_default();
    Ok(Some(Chosen {
        address,
        auth,
        models,
    }))
}

/// The commands and queries of this service. Copies are the same service.
#[derive(Clone)]
pub struct LiteLlmSettings {
    database: Database,
    secrets: Secrets,
    chat: Chat,
    /// Held while the address and the key change, which takes several steps.
    changing: Arc<Mutex<()>>,
}

impl LiteLlmSettings {
    pub(crate) fn new(database: Database, secrets: Secrets, chat: Chat) -> Self {
        Self {
            database,
            secrets,
            chat,
            changing: Arc::default(),
        }
    }

    /// Where this would go, if it can be used at all. Changes and sends nothing.
    pub fn check(params: &CheckAddress) -> Result<LiteLlmAddress, LiteLlmError> {
        parse(&params.address).map(|address| describe(&address))
    }

    pub async fn get(&self) -> Result<LiteLlmSetup, LiteLlmError> {
        let Some(chosen) = self.chosen().await? else {
            return Ok(LiteLlmSetup {
                place: None,
                key: None,
            });
        };
        let key = match chosen.auth {
            Auth::NotNeeded => LiteLlmKey::NotNeeded,
            Auth::Undecided => LiteLlmKey::Missing,
            Auth::Kept => {
                let (secrets, name) = (Arc::clone(&self.secrets), chosen.key_name());
                if ask(move || secrets.exists(&name)).await? {
                    LiteLlmKey::Kept
                } else {
                    LiteLlmKey::Missing
                }
            }
        };
        Ok(LiteLlmSetup {
            place: Some(describe(&chosen.address)),
            key: Some(key),
        })
    }

    /// Use this address from the next request on, with this key or with none.
    /// The key of the address before is deleted, so going back there asks for it
    /// again.
    pub async fn set(
        &self,
        actor: Actor,
        params: SetLiteLlm,
    ) -> Result<LiteLlmSetup, LiteLlmError> {
        // Before the first key is touched.
        check_owner(actor)?;
        let SetLiteLlm {
            address,
            key,
            no_key,
        } = params;
        let key = key.map(sendable).transpose()?;
        let address = parse(&address)?;
        let (auth, key) = match (key, no_key.unwrap_or(false)) {
            (Some(key), false) => (AUTH_KEPT, Some(key)),
            (None, true) => (AUTH_NOT_NEEDED, None),
            _ => {
                return Err(LiteLlmError::refused(
                    "key_undecided",
                    "key: there has to be one for this address, or no_key if it needs none",
                ));
            }
        };
        let changing = self.changing.lock().await;
        let name = key_name(&address);
        // First of all, so that there is never a key for an address that is not
        // in use any more. If it fails nothing has changed.
        let before = self.chosen().await?.map(|it| it.key_name());
        let moves = before.as_ref() != Some(&name);
        if let Some(before) = before.filter(|_| moves) {
            self.delete_key(before).await?;
        }
        match key {
            Some(key) => {
                let (secrets, name) = (Arc::clone(&self.secrets), name.clone());
                ask(move || secrets.set(&name, &key)).await?;
            }
            None => self.delete_key(name.clone()).await?,
        }
        let stored = self.store(actor, json!(address.as_str()), json!(auth));
        if let Err(err) = stored.await {
            // It is for an address that is not in use, so nobody would look for
            // it. If this fails too, the next key for that address goes over it.
            if moves {
                let _ = self.delete_key(name).await;
            }
            return Err(err);
        }
        drop(changing);
        self.get().await
    }

    /// Forget the address and its key. The list of models and their prices stay.
    pub async fn remove(&self, actor: Actor) -> Result<LiteLlmSetup, LiteLlmError> {
        check_owner(actor)?;
        let changing = self.changing.lock().await;
        if let Some(chosen) = self.chosen().await? {
            self.delete_key(chosen.key_name()).await?;
        }
        self.store(actor, Json::Null, Json::Null).await?;
        drop(changing);
        self.get().await
    }

    /// The models that agents may use from now on.
    pub async fn set_models(
        &self,
        actor: Actor,
        params: SetLiteLlmModels,
    ) -> Result<Versioned<SettingsChanged>, LiteLlmError> {
        // The list is checked as a whole again when it is stored. This says which
        // kind of mistake it is.
        params
            .models
            .iter()
            .try_for_each(|it| words::model(it).map(drop))?;
        let done = self
            .database
            .run(move |store| {
                store.write(move |tx| {
                    set_own(tx, actor, LITELLM_MODELS, &json!(params.models))?;
                    let values = [(LITELLM_MODELS.to_owned(), current(tx, LITELLM_MODELS)?)];
                    versioned(
                        tx,
                        SettingsChanged {
                            values: values.into(),
                            change_ids: Vec::new(),
                        },
                    )
                })
            })
            .await?;
        Ok(done.value)
    }

    /// Ask the proxy what it has, which also tells whether it takes the key.
    pub async fn list_models(&self) -> Result<LiteLlmModels, LiteLlmError> {
        self.chat.list_proxy_models().await
    }

    async fn chosen(&self) -> Result<Option<Chosen>, LiteLlmError> {
        let found = self.database.run(|store| store.read(|r| chosen(r)));
        Ok(found.await?)
    }

    /// That there is none is fine.
    async fn delete_key(&self, name: String) -> Result<(), LiteLlmError> {
        let secrets = Arc::clone(&self.secrets);
        ask(move || secrets.delete(&name)).await.map(drop)
    }

    async fn store(&self, actor: Actor, address: Json, auth: Json) -> Result<(), LiteLlmError> {
        let done = self.database.run(move |store| {
            store.write(move |tx| {
                set_own(tx, actor, LITELLM_ADDRESS, &address)?;
                set_own(tx, actor, LITELLM_AUTH, &auth).map(drop)
            })
        });
        done.await.map(drop)
    }
}

fn parse(typed: &str) -> Result<Address, LiteLlmError> {
    Address::parse(typed)
        .map_err(|why| LiteLlmError::refused(why.code(), format!("address: {why}")))
}

fn describe(address: &Address) -> LiteLlmAddress {
    LiteLlmAddress {
        address: address.as_str().to_owned(),
        short: address.short().to_owned(),
        on_this_mac: address.is_on_this_mac(),
        encrypted: address.is_encrypted(),
    }
}

/// Everything the app can ask this service for. The app acts for the user.
#[rustfmt::skip]
pub(super) fn register(registry: &mut Registry, litellm: &LiteLlmSettings) {
    const USER: Actor = Actor::User;
    let mut on = Methods { registry, litellm };
    on.add("litellm.check", |_, p: CheckAddress| async move { LiteLlmSettings::check(&p) });
    on.add("litellm.get", |it, _: Empty| async move { it.get().await });
    on.add("litellm.set", |it, p: SetLiteLlm| async move { it.set(USER, p).await });
    on.add("litellm.remove", |it, _: Empty| async move { it.remove(USER).await });
    on.add("litellm.set_models", |it, p: SetLiteLlmModels| async move { it.set_models(USER, p).await });
    on.add("litellm.list_models", |it, _: Empty| async move { it.list_models().await });
}

struct Methods<'a> {
    registry: &'a mut Registry,
    litellm: &'a LiteLlmSettings,
}

impl Methods<'_> {
    fn add<P, R, F, Fut>(&mut self, name: &'static str, job: F)
    where
        P: serde::de::DeserializeOwned + Send + 'static,
        R: serde::Serialize,
        F: Fn(LiteLlmSettings, P) -> Fut + Send + Sync + 'static,
        Fut: Future<Output = Result<R, LiteLlmError>> + Send + 'static,
    {
        let litellm = self.litellm.clone();
        self.registry
            .method(name, move |_origin: AppOrigin, params: P| {
                let done = job(litellm.clone(), params);
                async move { done.await.map_err(ErrorBody::from) }
            });
    }
}
