//! A LiteLLM proxy that the user runs. It takes the requests of OpenAI's Chat
//! Completions API and passes them on to whichever company it was told to.
//!
//! What it says is not to be trusted like the word of a company. It can be
//! broken, and on this Mac any program can be the one that answers.

use std::collections::{BTreeMap, BTreeSet};
use std::time::{Duration, Instant};

use goober_secrets::Secret;
use serde_json::Value;
use tokio::sync::Mutex;

use super::address::Address;
use super::compatible::stream;
use super::http::{Http, SetupError};
use super::{BoxFuture, ChatProvider, ChatStream, ProviderError, ProviderId, ProviderRequest};

/// Talks to the proxy at one address, and to nothing else for as long as it
/// lives.
pub struct LiteLlm {
    http: Http,
    /// None until the proxy was asked. Whoever asks holds it, so that it is asked once.
    marked: Mutex<Option<Marked>>,
}

struct Marked {
    /// The models that are Anthropic's for sure and have refused no marks.
    names: BTreeSet<String>,
    /// From when on it is worth asking again, because the proxy did not say.
    again: Option<Instant>,
}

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

    /// How long a request waits to find out about the model. Without that it only
    /// costs more.
    const PATIENCE: Duration = Duration::from_secs(2);

    /// How long a proxy that did not say is left alone. It can have been busy, or still
    /// starting.
    const REST: Duration = Duration::from_secs(5 * 60);

    pub fn new(address: &Address) -> Result<Self, SetupError> {
        Http::to_the_users(address).map(|http| Self {
            http,
            marked: Mutex::default(),
        })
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
        Self {
            http: self.http.in_a_hurry(),
            ..self
        }
    }

    #[cfg(test)]
    pub(crate) fn at_most(self, time: std::time::Duration, bytes: usize) -> Self {
        Self {
            http: self.http.at_most(time, bytes),
            ..self
        }
    }

    /// Asks which models there are. Nothing of it costs anything, and the proxy
    /// refuses if it does not know the key.
    pub async fn models(&self, key: &Secret) -> Result<ModelList, ProviderError> {
        let found = list(&self.http.list(key).await?);
        // There can be others than before.
        *self.marked.lock().await = None;
        found
    }

    /// Asks which models can use tools, by the names of the list. Models of which
    /// the proxy doesn't know are left out. Costs nothing, and many proxies
    /// refuse it to a key that may use the models. It is a hint and no more: see
    /// [`Support::of`](crate::tools::Support::of).
    pub async fn can_use_tools(
        &self,
        key: &Secret,
    ) -> Result<BTreeMap<String, bool>, ProviderError> {
        tools(&self.http.about(key).await?)
    }

    /// Whether requests to this model get marks up to where to cache. Only
    /// Anthropic's models need them, and a name proves nothing, so the proxy is
    /// asked, once for as long as this lives if it says something. Whatever it doesn't
    /// say, and what it doesn't say soon, is a no: then a request costs more and nothing
    /// else.
    ///
    /// Dropping the future is fine. The next one asks again.
    pub async fn is_marked(&self, model: &str, key: &Secret) -> bool {
        let mut marked = self.marked.lock().await;
        let is_over = |it: &Marked| it.again.is_some_and(|again| again <= Instant::now());
        if marked.as_ref().is_none_or(is_over) {
            let asked = tokio::time::timeout(Self::PATIENCE, self.http.about(key)).await;
            let about = asked.ok().and_then(Result::ok);
            *marked = Some(Marked {
                again: about.is_none().then(|| Instant::now() + Self::REST),
                names: about.map(|it| anthropics(&it)).unwrap_or_default(),
            });
        }
        marked.as_ref().is_some_and(|it| it.names.contains(model))
    }

    /// The proxy has [refused](crate::call::Settlement::refused_marks) marks for this
    /// model, so it gets no more of them.
    pub async fn leave_unmarked(&self, model: &str) {
        if let Some(marked) = &mut *self.marked.lock().await {
            marked.names.remove(model);
        }
    }
}

impl ChatProvider for LiteLlm {
    fn id(&self) -> ProviderId {
        self.http.id()
    }

    fn stream<'a>(
        &'a self,
        request: &ProviderRequest,
        key: &'a Secret,
    ) -> BoxFuture<'a, Result<ChatStream, ProviderError>> {
        stream(&self.http, request, key)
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

/// Reads `{"data": [{"model_name", "model_info": {"supports_function_calling"}}]}`.
/// A name can stand for several models, and one that can is enough.
fn tools(body: &[u8]) -> Result<BTreeMap<String, bool>, ProviderError> {
    let body: Value = serde_json::from_slice(body).map_err(|_| ProviderError::BadResponse)?;
    let data = body.get("data").and_then(Value::as_array);
    let data = data.ok_or(ProviderError::BadResponse)?;
    let mut found = BTreeMap::new();
    for model in data.iter().take(LiteLlm::MOST_MODELS) {
        let name = model.get("model_name").and_then(Value::as_str);
        let can = model.pointer("/model_info/supports_function_calling");
        if let (Some(name), Some(can)) = (name, can.and_then(Value::as_bool)) {
            *found.entry(name.to_owned()).or_default() |= can;
        }
    }
    Ok(found)
}

/// Reads the names of Anthropic's models from the same. A name can stand for several
/// models, and then each has to be one.
fn anthropics(body: &[u8]) -> BTreeSet<String> {
    let body: Value = serde_json::from_slice(body).unwrap_or_default();
    let data = body.get("data").and_then(Value::as_array);
    let (mut found, mut others) = (BTreeSet::new(), BTreeSet::new());
    for model in data.into_iter().flatten().take(LiteLlm::MOST_MODELS) {
        if let Some(name) = model.get("model_name").and_then(Value::as_str) {
            let names = if is_anthropics(model) {
                &mut found
            } else {
                &mut others
            };
            names.insert(name.to_owned());
        }
    }
    &found - &others
}

/// By what the proxy knows of the model behind a name, and never by that name, which
/// somebody chose. `litellm_provider` is where it runs. On Amazon Bedrock each id says
/// whose model it is, such as `us.anthropic.claude-sonnet-5`.
fn is_anthropics(model: &Value) -> bool {
    let text = |at: &str| {
        model
            .pointer(at)
            .and_then(Value::as_str)
            .unwrap_or_default()
    };
    let is_whose = |id: &str| id.split(['.', '/']).any(|part| part == "anthropic");
    if model.pointer("/model_info/supports_prompt_caching") == Some(&Value::Bool(false)) {
        return false;
    }
    match text("/model_info/litellm_provider") {
        "anthropic" | "vertex_ai-anthropic_models" => true,
        "bedrock" | "bedrock_converse" => {
            is_whose(text("/model_info/key")) || is_whose(text("/litellm_params/model"))
        }
        _ => false,
    }
}

#[cfg(test)]
#[path = "litellm_tests.rs"]
mod tests;
