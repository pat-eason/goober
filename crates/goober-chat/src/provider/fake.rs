//! A provider that says what it is told to. For tests only: it exists in this
//! crate's own tests and behind the `fake-provider` feature.

use std::collections::VecDeque;
use std::sync::{Mutex, MutexGuard, PoisonError};

use goober_secrets::Secret;
use tokio::sync::mpsc::{UnboundedReceiver, UnboundedSender, unbounded_channel};

use super::{
    BoxFuture, ChatProvider, ChatStream, Chunk, ProviderError, ProviderId, ProviderRequest, Source,
    StopReason, Usage,
};
use crate::context::Role;
use crate::rounds::Asked;

enum Script {
    Stream(FakeStream),
    Refuse(ProviderError),
}

/// Plays back one script per request, and keeps the requests.
#[derive(Default)]
pub struct FakeProvider {
    id: Option<ProviderId>,
    scripts: Mutex<VecDeque<Script>>,
    requests: Mutex<Vec<ProviderRequest>>,
}

/// A request as the provider got it, for a test to look into.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Seen {
    pub model: String,
    pub system: Vec<String>,
    pub blocks: Vec<(Role, String)>,
    /// Indexes of the blocks to cache up to.
    pub breakpoints: Vec<usize>,
    pub max_tokens: u32,
    /// The names of the tools that it came with.
    pub tools: Vec<&'static str>,
    /// Whether it said that none of them may be used any more.
    pub last: bool,
    /// For each round so far, what was asked for and what came of it.
    pub rounds: Vec<Vec<(&'static str, String)>>,
}

/// A reply that goes on when the test says so.
pub struct OpenReply(UnboundedSender<Chunk>);

impl OpenReply {
    /// False when nobody listens any more.
    pub fn send(&self, chunk: Chunk) -> bool {
        self.0.send(chunk).is_ok()
    }

    /// Nobody listens any more.
    pub fn is_over(&self) -> bool {
        self.0.is_closed()
    }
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

    /// The next request gets this text and then calls, each by the name of its
    /// tool and its arguments as JSON. False if no model could ask for that.
    pub fn asks(&self, text: &str, calls: &[(&str, &str)]) -> bool {
        let Some(asked) = Asked::scripted(text, calls) else {
            return false;
        };
        let text = (!text.is_empty()).then(|| Chunk::Text(text.to_owned()));
        let rest = [
            Chunk::Usage(Self::USAGE),
            Chunk::Asks(asked),
            Chunk::Done(StopReason::ToolUse),
        ];
        self.chunks(text.into_iter().chain(rest).collect());
        true
    }

    /// The next request gets exactly these. Without a last chunk the reply
    /// stays open, as if the model were still thinking.
    pub fn chunks(&self, chunks: Vec<Chunk>) {
        self.script(FakeStream::new(chunks, None));
    }

    /// The next request gets these, and then whatever is sent through the
    /// result.
    pub fn open(&self, chunks: Vec<Chunk>) -> OpenReply {
        let (more, rest) = unbounded_channel();
        self.script(FakeStream::new(chunks, Some(rest)));
        OpenReply(more)
    }

    /// The next request is refused.
    pub fn refuse(&self, error: ProviderError) {
        lock(&self.scripts).push_back(Script::Refuse(error));
    }

    /// The requests so far.
    pub fn requests(&self) -> Vec<ProviderRequest> {
        lock(&self.requests).clone()
    }

    /// The requests so far, to look into.
    pub fn seen(&self) -> Vec<Seen> {
        let requests = lock(&self.requests);
        let seen = requests.iter().map(|request| Seen {
            model: request.model.clone(),
            system: request.system.clone(),
            blocks: request
                .blocks
                .iter()
                .map(|block| (block.role, block.text.clone()))
                .collect(),
            breakpoints: request.breakpoints.clone(),
            max_tokens: request.max_tokens,
            tools: request
                .tools
                .map(|offer| offer.set.tools().iter().map(|it| it.name()).collect())
                .unwrap_or_default(),
            last: request.is_last(),
            rounds: request
                .rounds
                .iter()
                .map(|round| {
                    let calls = round.calls();
                    calls
                        .map(|(call, answer)| (call.tool.name(), answer.text.clone()))
                        .collect()
                })
                .collect(),
        });
        seen.collect()
    }

    fn script(&self, stream: FakeStream) {
        lock(&self.scripts).push_back(Script::Stream(stream));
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
                Some(Script::Stream(mut stream)) => {
                    // Nobody says who paid where credits can.
                    stream.on_plan = !self.id().plan_or_credits();
                    Ok(ChatStream(Source::Fake(stream)))
                }
                Some(Script::Refuse(error)) => Err(error),
                // Nobody told it what to say.
                None => Err(ProviderError::BadResponse),
            }
        })
    }
}

pub(super) struct FakeStream {
    chunks: VecDeque<Chunk>,
    /// Where more may come from.
    rest: Option<UnboundedReceiver<Chunk>>,
    ended: bool,
    /// What it says when somebody asks whether a plan has paid.
    pub(super) on_plan: bool,
}

impl FakeStream {
    fn new(chunks: Vec<Chunk>, rest: Option<UnboundedReceiver<Chunk>>) -> Self {
        Self {
            chunks: chunks.into(),
            rest,
            ended: false,
            on_plan: true,
        }
    }

    pub(super) async fn next(&mut self) -> Option<Chunk> {
        if self.ended {
            return None;
        }
        let chunk = match (self.chunks.pop_front(), &mut self.rest) {
            (Some(chunk), _) => Some(chunk),
            (None, Some(rest)) => rest.recv().await,
            (None, None) => None,
        };
        let Some(chunk) = chunk else {
            return std::future::pending().await;
        };
        self.ended = matches!(chunk, Chunk::Done(_) | Chunk::Error(_));
        Some(chunk)
    }
}
