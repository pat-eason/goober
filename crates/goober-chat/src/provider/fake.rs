//! A provider that says what it is told to. For tests only: it exists in this
//! crate's own tests and behind the `fake-provider` feature.

use std::collections::VecDeque;
use std::sync::{Mutex, MutexGuard, PoisonError};

use goober_secrets::Secret;

use super::{
    BoxFuture, ChatProvider, ChatStream, Chunk, ProviderError, ProviderId, ProviderRequest, Source,
    StopReason, Usage,
};

enum Script {
    Chunks(VecDeque<Chunk>),
    Refuse(ProviderError),
}

/// Plays back one script per request, and keeps the requests.
#[derive(Default)]
pub struct FakeProvider {
    id: Option<ProviderId>,
    scripts: Mutex<VecDeque<Script>>,
    requests: Mutex<Vec<ProviderRequest>>,
}

impl FakeProvider {
    /// What every plain reply claims to have used.
    pub const USAGE: Usage = Usage {
        input_tokens: Some(100),
        cache_read_tokens: Some(0),
        cache_write_tokens: Some(0),
        output_tokens: Some(10),
        regional: false,
    };

    /// Passes for Anthropic.
    pub fn new() -> Self {
        Self::default()
    }

    pub fn passing_for(id: ProviderId) -> Self {
        Self {
            id: Some(id),
            ..Self::default()
        }
    }

    /// The next request gets this text, in two pieces.
    pub fn reply(&self, text: &str) {
        let middle = (text.len() / 2..=text.len())
            .find(|at| text.is_char_boundary(*at))
            .unwrap_or(text.len());
        let (first, second) = text.split_at(middle);
        self.chunks(vec![
            Chunk::Text(first.to_owned()),
            Chunk::Text(second.to_owned()),
            Chunk::Usage(Self::USAGE),
            Chunk::Done(StopReason::EndTurn),
        ]);
    }

    /// The next request gets exactly these. Without a last chunk the reply
    /// stays open, as if the model were still thinking.
    pub fn chunks(&self, chunks: Vec<Chunk>) {
        lock(&self.scripts).push_back(Script::Chunks(chunks.into()));
    }

    /// The next request is refused.
    pub fn refuse(&self, error: ProviderError) {
        lock(&self.scripts).push_back(Script::Refuse(error));
    }

    /// The requests so far.
    pub fn requests(&self) -> Vec<ProviderRequest> {
        lock(&self.requests).clone()
    }
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

impl ChatProvider for FakeProvider {
    fn id(&self) -> ProviderId {
        self.id.unwrap_or(ProviderId::Anthropic)
    }

    fn stream<'a>(
        &'a self,
        request: &ProviderRequest,
        _key: &'a Secret,
    ) -> BoxFuture<'a, Result<ChatStream, ProviderError>> {
        let request = request.clone();
        Box::pin(async move {
            lock(&self.requests).push(request);
            let script = lock(&self.scripts).pop_front();
            match script {
                Some(Script::Chunks(chunks)) => Ok(ChatStream(Source::Fake(FakeStream {
                    chunks,
                    ended: false,
                }))),
                Some(Script::Refuse(error)) => Err(error),
                // Nobody told it what to say.
                None => Err(ProviderError::BadResponse),
            }
        })
    }
}

pub(super) struct FakeStream {
    chunks: VecDeque<Chunk>,
    ended: bool,
}

impl FakeStream {
    pub(super) async fn next(&mut self) -> Option<Chunk> {
        if self.ended {
            return None;
        }
        match self.chunks.pop_front() {
            Some(chunk) => {
                self.ended = matches!(chunk, Chunk::Done(_) | Chunk::Error(_));
                Some(chunk)
            }
            None => std::future::pending().await,
        }
    }
}
