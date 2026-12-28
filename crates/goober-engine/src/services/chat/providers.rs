//! The providers there are. Only the till may ask for one.
//!
//! An engine built for tests has fake ones in the place of the three companies: it
//! cannot contact a real one, whatever it is told.

#[cfg(feature = "test-providers")]
pub(super) use super::fake::Providers;
#[cfg(not(feature = "test-providers"))]
pub(super) use real::Providers;

use std::sync::{Arc, Mutex};

use goober_chat::provider::{Address, BoxFuture, ChatGpt, ClaudePlan, LiteLlm, PlanModels};
use goober_protocol::claude_plan::UsageCredits;
use goober_protocol::models::{ListedModel, ModelsMissing};
use goober_secrets::Secret;
use goober_store::Id;

use super::claude_plan::PlanProgram;
use super::lock;
use super::till::{Held, InLine, Pass, PlanHeld, PlanRoute, Seat};
use crate::services::chatgpt_tokens::{ChatGptTokens, NoAccess};
use crate::services::providers_chatgpt::{Lists, RequestSignIn, no_list, token};

/// To the user's Claude plan, by their own program. There is no key on this way, and
/// nobody looks for one.
pub(super) struct ClaudeRoute(PlanProgram);

impl ClaudeRoute {
    pub(super) fn new(program: PlanProgram) -> Self {
        Self(program)
    }
}

impl PlanRoute for ClaudeRoute {
    fn place(&self, session: Option<Id>) -> BoxFuture<'_, Result<InLine, Held>> {
        Box::pin(self.0.place(session))
    }

    fn pass(&self, session: Option<Id>, seat: Seat) -> BoxFuture<'_, Result<Pass, Held>> {
        Box::pin(async move {
            let launch = self.0.launch(session, seat).await?;
            Ok(Pass {
                provider: Arc::new(ClaudePlan::new(launch)),
                key: Secret::new(String::new()),
                // Its own program is signed in, and Goober knows no number of that.
                sign_in: None,
            })
        })
    }

    fn goes_on(&self, session: Option<Id>) -> BoxFuture<'_, Result<(), Held>> {
        Box::pin(self.0.goes_on(session))
    }

    fn credits(&self, session: Option<&Id>) -> UsageCredits {
        self.0.credits(session)
    }
}

/// To the user's ChatGPT plan, with the sign-in that Goober keeps. There is no key on
/// this way either: when nobody is signed in, nothing is sent, whatever other keys
/// there are.
pub(super) struct ChatGptRoute {
    tokens: ChatGptTokens,
    /// Set up when first used. In an engine for tests a test brings it, and until then
    /// there is none: it never goes to OpenAI.
    openai: Mutex<Option<ChatGpt>>,
    lists: Arc<Lists>,
}

impl ChatGptRoute {
    pub(super) fn new(tokens: ChatGptTokens) -> Self {
        Self {
            tokens,
            openai: Mutex::default(),
            lists: Arc::default(),
        }
    }

    /// None when the HTTP client could not be set up. Tried again next time.
    fn openai(&self) -> Option<ChatGpt> {
        let mut openai = lock(&self.openai);
        if openai.is_none() && !cfg!(feature = "test-providers") {
            match ChatGpt::new() {
                Ok(made) => *openai = Some(made),
                Err(err) => tracing::error!(%err, "could not set up the way to a chatgpt plan"),
            }
        }
        openai.clone()
    }

    #[cfg(feature = "test-providers")]
    pub(super) fn use_stub(&self, address: std::net::SocketAddr) {
        *lock(&self.openai) = Some(ChatGpt::stub(address));
    }
}

impl From<NoAccess> for Held {
    fn from(why: NoAccess) -> Self {
        Self::Plan(PlanHeld {
            code: why.code(),
            message: why.text(),
            resets_at: None,
            agreement: None,
        })
    }
}

impl PlanRoute for ChatGptRoute {
    /// OpenAI names no number of requests at once.
    fn place(&self, _session: Option<Id>) -> BoxFuture<'_, Result<InLine, Held>> {
        Box::pin(async { Ok(InLine::Now(Seat::free())) })
    }

    fn pass(&self, _session: Option<Id>, _seat: Seat) -> BoxFuture<'_, Result<Pass, Held>> {
        Box::pin(async {
            let openai = self.openai().ok_or(Held::NoProvider)?;
            let access = self.tokens.access().await?;
            let (number, key) = (access.sign_in(), token(&access));
            let sign_in = RequestSignIn::new(self.tokens.clone(), access);
            Ok(Pass {
                provider: Arc::new(openai.signed_in(sign_in)),
                key,
                sign_in: Some(number),
            })
        })
    }

    /// Nothing waits there. Each request brings all of the conversation.
    fn goes_on(&self, _session: Option<Id>) -> BoxFuture<'_, Result<(), Held>> {
        Box::pin(async { Err(Held::NoProvider) })
    }

    fn models(
        &self,
        today: i64,
        may_ask: bool,
    ) -> BoxFuture<'_, Result<Vec<ListedModel>, ModelsMissing>> {
        Box::pin(async move {
            let sign_in = self.tokens.sign_in().await;
            let sign_in = sign_in.map_err(NoAccess::trouble)?;
            // Nothing leaves this Mac here, and no token is renewed.
            if !may_ask {
                let known = self.lists.known(sign_in);
                return known.ok_or(ModelsMissing::ChatgptNotAsked);
            }
            let openai = self.openai().ok_or(ModelsMissing::ChatgptFailed)?;
            let ask = ask_for_models(openai, self.tokens.clone());
            self.lists.get(sign_in, today, ask).await
        })
    }
}

/// What OpenAI says which models there are, and for which sign-in.
async fn ask_for_models(
    openai: ChatGpt,
    tokens: ChatGptTokens,
) -> Result<(u64, PlanModels), ModelsMissing> {
    let access = tokens.access().await.map_err(NoAccess::trouble)?;
    let (sign_in, key) = (access.sign_in(), token(&access));
    let plan = openai.signed_in(RequestSignIn::new(tokens, access));
    let list = plan.models(&key).await;
    Ok((sign_in, list.map_err(|err| no_list(&err))?))
}

/// The proxy at the address that was asked last. Its connections are of no use
/// to another address, so it goes when there is one.
///
/// An engine for tests has this too, because tests bring a proxy of their own.
/// It goes to nothing that is not on this machine.
#[derive(Default)]
pub(super) struct Proxy(Mutex<Option<(Address, Arc<LiteLlm>)>>);

impl Proxy {
    /// None when the HTTP client could not be set up.
    pub(super) fn at(&self, address: &Address) -> Option<Arc<LiteLlm>> {
        if cfg!(feature = "test-providers") && !address.is_on_this_mac() {
            return None;
        }
        let mut made = lock(&self.0);
        if let Some((at, proxy)) = &*made
            && at == address
        {
            return Some(Arc::clone(proxy));
        }
        match LiteLlm::new(address) {
            Ok(proxy) => {
                let proxy = Arc::new(proxy);
                *made = Some((address.clone(), Arc::clone(&proxy)));
                Some(proxy)
            }
            Err(err) => {
                tracing::error!(%err, "could not set up the connection to a proxy");
                None
            }
        }
    }
}

#[cfg(not(feature = "test-providers"))]
mod real {
    use std::collections::BTreeMap;
    use std::sync::{Arc, Mutex};

    use goober_chat::provider::{Anthropic, ChatProvider, Fireworks, OpenAi, ProviderId};

    use super::{ChatGptRoute, ClaudeRoute, PlanRoute};
    use crate::services::chat::lock;

    /// Set up when first used, because most starts of the engine never do.
    pub(in crate::services::chat) struct Providers {
        made: Mutex<BTreeMap<ProviderId, Arc<dyn ChatProvider>>>,
        claude: Arc<ClaudeRoute>,
        chatgpt: Arc<ChatGptRoute>,
    }

    impl Providers {
        pub(in crate::services::chat) fn new(claude: ClaudeRoute, chatgpt: ChatGptRoute) -> Self {
            Self {
                made: Mutex::default(),
                claude: Arc::new(claude),
                chatgpt: Arc::new(chatgpt),
            }
        }

        /// The way to a plan. None for those that only take a key.
        pub(in crate::services::chat) fn plan(&self, id: ProviderId) -> Option<Arc<dyn PlanRoute>> {
            match id {
                ProviderId::ClaudePlan => Some(Arc::clone(&self.claude) as _),
                ProviderId::ChatGpt => Some(Arc::clone(&self.chatgpt) as _),
                ProviderId::Anthropic
                | ProviderId::OpenAi
                | ProviderId::Fireworks
                | ProviderId::LiteLlm => None,
            }
        }

        /// None when the HTTP client could not be set up. Tried again next time.
        pub(in crate::services::chat) fn get(
            &self,
            id: ProviderId,
        ) -> Option<Arc<dyn ChatProvider>> {
            let mut made = lock(&self.made);
            if let Some(provider) = made.get(&id) {
                return Some(Arc::clone(provider));
            }
            let provider: Result<Arc<dyn ChatProvider>, _> = match id {
                ProviderId::Anthropic => Anthropic::new().map(|it| Arc::new(it) as _),
                ProviderId::OpenAi => OpenAi::new().map(|it| Arc::new(it) as _),
                ProviderId::Fireworks => Fireworks::new().map(|it| Arc::new(it) as _),
                // Only at an address: see `Proxy`.
                ProviderId::LiteLlm => return None,
                // Only by its own way: see `plan`.
                ProviderId::ClaudePlan | ProviderId::ChatGpt => return None,
            };
            match provider {
                Ok(provider) => {
                    made.insert(id, Arc::clone(&provider));
                    Some(provider)
                }
                Err(err) => {
                    tracing::error!(%err, provider = id.as_str(), "could not set up a provider");
                    None
                }
            }
        }
    }
}
