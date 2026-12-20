//! API keys: they go in and can be deleted, and nothing in the protocol gives
//! one back.
//!
//! A key is stored under the name of its provider. It is in no event, so
//! clients that want to know whether there is one have to ask.

use goober_chat::provider::ProviderId;
use goober_protocol::message::Empty;
use goober_protocol::workspace::{
    Limits, SecretDeleted, SecretExists, SecretName, SecretText, SetSecret,
};
use goober_secrets::{Secret, SecretError};

use crate::Secrets;

use super::WorkspaceError;

/// Store a key, replacing the one before.
pub(super) async fn set(store: Secrets, params: SetSecret) -> Result<Empty, WorkspaceError> {
    let SetSecret { provider, key } = params;
    let key = sendable(key)?;
    let provider = known(&provider)?;
    ask(move || store.set(provider.as_str(), &key)).await?;
    Ok(Empty {})
}

/// A key as it can be stored and sent.
pub(in crate::services) fn sendable(key: SecretText) -> Result<Secret, WorkspaceError> {
    // Moved, not copied. From here on every way out overwrites it.
    let key = Secret::new(key.into_inner());
    // It becomes part of an HTTP header.
    let printable = key.expose().bytes().all(|it| it.is_ascii_graphic());
    if key.expose().is_empty() || key.expose().len() > Limits::SECRET_BYTES || !printable {
        return Err(WorkspaceError::refused(
            "key_invalid",
            format!(
                "key: 1 to {} letters, digits and signs, without spaces or line breaks",
                Limits::SECRET_BYTES
            ),
        ));
    }
    Ok(key)
}

pub(super) async fn exists(
    store: Secrets,
    params: SecretName,
) -> Result<SecretExists, WorkspaceError> {
    let provider = known(&params.provider)?;
    let exists = ask(move || store.exists(provider.as_str())).await?;
    Ok(SecretExists { exists })
}

/// Take a key back out. Says whether there was one.
pub(super) async fn delete(
    store: Secrets,
    params: SecretName,
) -> Result<SecretDeleted, WorkspaceError> {
    let provider = known(&params.provider)?;
    let deleted = ask(move || store.delete(provider.as_str())).await?;
    Ok(SecretDeleted { deleted })
}

/// Only a company, whose address is always the same. The key of a proxy belongs
/// to the address that it was entered for, and by the name of the provider alone
/// nobody could say which one that is.
fn known(provider: &str) -> Result<ProviderId, WorkspaceError> {
    let provider = super::agents::provider(provider)?;
    if !ProviderId::COMPANIES.contains(&provider) {
        return Err(WorkspaceError::refused(
            "key_has_an_address",
            "provider: its key goes in together with its address, with litellm.set",
        ));
    }
    Ok(provider)
}

/// The Keychain may ask the user something first, so this can take any time.
pub(in crate::services) async fn ask<T: Send + 'static>(
    job: impl FnOnce() -> Result<T, SecretError> + Send + 'static,
) -> Result<T, WorkspaceError> {
    let failed = |code: &'static str| {
        tracing::warn!(code, "could not use the place where keys are kept");
        WorkspaceError::refused(code, "the place where keys are kept did not allow this")
    };
    match tokio::task::spawn_blocking(job).await {
        Ok(done) => done.map_err(|err| failed(err.code())),
        Err(_) => Err(failed("secret_store_failed")),
    }
}
