//! The providers there are. Only the till may ask for one.
//!
//! An engine built for tests has fake ones in the place of the three companies: it
//! cannot contact a real one, whatever it is told.

#[cfg(feature = "test-providers")]
pub(super) use super::fake::Providers;
#[cfg(not(feature = "test-providers"))]
pub(super) use real::Providers;

use std::sync::{Arc, Mutex};

use goober_chat::provider::{Address, BoxFuture, ClaudePlan, LiteLlm};
use goober_secrets::Secret;
use goober_store::Id;

use super::claude_plan::PlanProgram;
use super::lock;
use super::till::{Held, InLine, Pass, PlanRoute, Seat};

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
            })
        })
    }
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

    use super::{ClaudeRoute, PlanRoute};
    use crate::services::chat::lock;

    /// Set up when first used, because most starts of the engine never do.
    pub(in crate::services::chat) struct Providers {
        made: Mutex<BTreeMap<ProviderId, Arc<dyn ChatProvider>>>,
        claude: Arc<ClaudeRoute>,
    }

    impl Providers {
        pub(in crate::services::chat) fn new(claude: ClaudeRoute) -> Self {
            Self {
                made: Mutex::default(),
                claude: Arc::new(claude),
            }
        }

        /// The way to a plan. None for those that only take a key.
        pub(in crate::services::chat) fn plan(&self, id: ProviderId) -> Option<Arc<dyn PlanRoute>> {
            (id == ProviderId::ClaudePlan).then(|| Arc::clone(&self.claude) as _)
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
                ProviderId::ClaudePlan => return None,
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
