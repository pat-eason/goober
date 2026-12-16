//! The providers there are. Only the till may ask for one.
//!
//! An engine built for tests has the fake ones in their place, all of them: it
//! cannot contact a real provider, whatever it is told.

#[cfg(feature = "test-providers")]
pub(super) use super::fake::Providers;
#[cfg(not(feature = "test-providers"))]
pub(super) use real::Providers;

#[cfg(not(feature = "test-providers"))]
mod real {
    use std::collections::BTreeMap;
    use std::sync::{Arc, Mutex};

    use goober_chat::provider::{Anthropic, ChatProvider, Fireworks, OpenAi, ProviderId};

    use crate::services::chat::lock;

    /// Set up when first used, because most starts of the engine never do.
    #[derive(Default)]
    pub(in crate::services::chat) struct Providers {
        made: Mutex<BTreeMap<ProviderId, Arc<dyn ChatProvider>>>,
    }

    impl Providers {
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
