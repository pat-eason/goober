//! A LiteLLM proxy that the user runs. It takes the requests of OpenAI's Chat
//! Completions API and passes them on to whichever company it was told to.
//!
//! What it says is not to be trusted like the word of a company. It can be
//! broken, and on this Mac any program can be the one that answers.

use goober_secrets::Secret;
use serde_json::Value;

use super::address::Address;
use super::compatible::{body, stream};
use super::http::{Http, SetupError};
use super::{BoxFuture, ChatProvider, ChatStream, ProviderError, ProviderId, ProviderRequest};

/// Talks to the proxy at one address, and to nothing else for as long as it
/// lives.
pub struct LiteLlm(Http);

/// The models that a proxy says it has.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct ModelList {
    /// As the proxy wrote them, so they can be anything. At most
    /// [`LiteLlm::MOST_MODELS`].
    pub names: Vec<String>,
    /// How many more there were, and entries without a name.
    pub left_out: usize,
}

impl LiteLlm {
    /// How many models of a list are taken.
    pub const MOST_MODELS: usize = 1_000;

    pub fn new(address: &Address) -> Result<Self, SetupError> {
        Http::to_the_users(address).map(Self)
    }

    /// The same, to a server of a test, and waits less before it tries again.
    #[cfg(test)]
    pub(crate) fn stub(address: std::net::SocketAddr) -> Self {
        Self::at(&format!("http://{address}")).in_a_hurry()
    }

    #[cfg(test)]
    pub(crate) fn at(address: &str) -> Self {
        Self::new(&Address::parse(address).expect("an address")).expect("a client")
    }

    #[cfg(test)]
    pub(crate) fn in_a_hurry(self) -> Self {
        Self(self.0.in_a_hurry())
    }

    #[cfg(test)]
    pub(crate) fn at_most(self, time: std::time::Duration, bytes: usize) -> Self {
        Self(self.0.at_most(time, bytes))
    }

    /// Asks which models there are. Nothing of it costs anything, and the proxy
    /// refuses if it does not know the key.
    pub async fn models(&self, key: &Secret) -> Result<ModelList, ProviderError> {
        list(&self.0.list(key).await?)
    }
}

impl ChatProvider for LiteLlm {
    fn id(&self) -> ProviderId {
        self.0.id()
    }

    fn stream<'a>(
        &'a self,
        request: &ProviderRequest,
        key: &'a Secret,
    ) -> BoxFuture<'a, Result<ChatStream, ProviderError>> {
        Box::pin(stream(&self.0, body(self.id(), request), key))
    }
}

/// Reads `{"data": [{"id"}]}`.
fn list(body: &[u8]) -> Result<ModelList, ProviderError> {
    let body: Value = serde_json::from_slice(body).map_err(|_| ProviderError::BadResponse)?;
    let data = body.get("data").and_then(Value::as_array);
    let data = data.ok_or(ProviderError::BadResponse)?;
    let names = data
        .iter()
        .filter_map(|model| model.get("id")?.as_str())
        .take(LiteLlm::MOST_MODELS)
        .map(str::to_owned)
        .collect::<Vec<_>>();
    Ok(ModelList {
        left_out: data.len() - names.len(),
        names,
    })
}

#[cfg(test)]
#[path = "litellm_tests.rs"]
mod tests;
