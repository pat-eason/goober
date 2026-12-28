//! Providers that say what a test tells them to, and the methods to tell them.
//!
//! Only in an engine built with the `test-providers` feature, which has no
//! other providers and keeps API keys in memory. `docs/PROTOCOL.md` says how a
//! test starts one.

use std::collections::VecDeque;
use std::net::{Ipv4Addr, SocketAddr};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, SystemTime};

use goober_chat::context::Role;
use goober_chat::provider::{
    ChatProvider, Chunk, FakeProvider, OpenReply, ProviderError, ProviderId, StopReason, Usage,
};
use goober_chat::rounds::Asked;
use goober_protocol::message::{Empty, ErrorBody};
use goober_store::Id;
use serde::Deserialize;
use serde_json::{Value, json};

use super::claude_plan::stand_in::StandIn;
use super::clock::Clock;
use super::providers::{ChatGptRoute, ClaudeRoute};
use super::reading::access::let_plans_take_tools;
use super::till::PlanRoute;
use super::{Chat, settings};
use crate::connection::AppOrigin;
use crate::registry::Registry;
use crate::services::plan_documents::hold;
use crate::services::tasks::Fault;
use crate::services::{decisions, tasks};

/// Those that a test cannot bring itself. A proxy it can.
const FAKES: [ProviderId; 5] = [
    ProviderId::Anthropic,
    ProviderId::OpenAi,
    ProviderId::Fireworks,
    ProviderId::ClaudePlan,
    ProviderId::ChatGpt,
];

pub(super) struct Providers {
    all: [Fake; FAKES.len()],
    claude: Arc<ClaudeRoute>,
    /// A test has brought a program that stands for the one of the user. Until then
    /// the plan is a fake like the others.
    has_program: AtomicBool,
    chatgpt: Arc<ChatGptRoute>,
    /// The same for OpenAI: a test has brought a server that stands for it. Then a
    /// request needs a sign-in too.
    has_openai: AtomicBool,
}

struct Fake {
    provider: Arc<FakeProvider>,
    /// The replies that wait for more, oldest first.
    open: Mutex<VecDeque<OpenReply>>,
}

impl Providers {
    pub(super) fn new(claude: ClaudeRoute, chatgpt: ChatGptRoute) -> Self {
        Self {
            all: FAKES.map(|id| Fake {
                provider: Arc::new(FakeProvider::passing_for(id)),
                open: Mutex::default(),
            }),
            claude: Arc::new(claude),
            has_program: AtomicBool::new(false),
            chatgpt: Arc::new(chatgpt),
            has_openai: AtomicBool::new(false),
        }
    }

    pub(super) fn plan(&self, id: ProviderId) -> Option<Arc<dyn PlanRoute>> {
        match id {
            ProviderId::ClaudePlan if self.has_program.load(Ordering::SeqCst) => {
                Some(Arc::clone(&self.claude) as _)
            }
            ProviderId::ChatGpt if self.has_openai.load(Ordering::SeqCst) => {
                Some(Arc::clone(&self.chatgpt) as _)
            }
            _ => None,
        }
    }

    pub(super) fn get(&self, id: ProviderId) -> Option<Arc<dyn ChatProvider>> {
        Some(Arc::clone(&self.fake(id)?.provider) as _)
    }

    /// None for a proxy. Tests have a real one, on this machine.
    fn fake(&self, id: ProviderId) -> Option<&Fake> {
        self.all.iter().find(|fake| fake.provider.id() == id)
    }
}

/// Parameters of `fake.script`: what the next requests to this provider get.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Script {
    #[serde(default = "anthropic")]
    provider: String,
    replies: Vec<Reply>,
}

/// Parameters of `fake.more`: how the oldest open reply goes on.
#[derive(Deserialize)]
struct More {
    #[serde(default = "anthropic")]
    provider: String,
    #[serde(flatten)]
    reply: Reply,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Which {
    #[serde(default = "anthropic")]
    provider: String,
}

fn anthropic() -> String {
    ProviderId::Anthropic.as_str().to_owned()
}

#[derive(Default, Deserialize)]
#[serde(default)]
struct Reply {
    /// The pieces, in the order they arrive.
    text: Vec<String>,
    /// Left out, it is the one of `FakeProvider::USAGE`.
    usage: Option<Tokens>,
    /// What the model wants to look at after its text. That is the end of it.
    asks: Vec<Call>,
    /// `end_turn` unless it says something else. Not together with `open`.
    stop: Option<String>,
    /// Does not end. `fake.more` goes on with it.
    open: bool,
    /// Ends with this, or refuses the request when there is no text.
    error: Option<Problem>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Call {
    tool: String,
    /// An object. A text stands for itself, also when it is none.
    arguments: Value,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Tokens {
    input: Option<u64>,
    output: Option<u64>,
    cache_read: Option<u64>,
    cache_write: Option<u64>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Problem {
    code: String,
    #[serde(default)]
    status: u16,
    #[serde(default)]
    retry_after_ms: Option<u64>,
    /// For `plan_used_up`: how far ahead it says that there is usage again. Can be
    /// in the past, because a program can say anything.
    #[serde(default)]
    resets_in_ms: Option<i64>,
}

impl Problem {
    fn error(&self) -> Result<ProviderError, ErrorBody> {
        let retry_after = self.retry_after_ms.map(Duration::from_millis);
        let status = self.status;
        Ok(match self.code.as_str() {
            "rate_limited" => ProviderError::RateLimited { retry_after },
            "overloaded" => ProviderError::Overloaded { retry_after },
            "auth" => ProviderError::Auth,
            "billing" => ProviderError::Billing,
            "context_full" => ProviderError::ContextFull,
            "model_not_found" => ProviderError::ModelNotFound,
            "rejected" => ProviderError::Rejected { status },
            "provider_failed" => ProviderError::Server { status },
            "unreachable" => ProviderError::Unreachable,
            "interrupted" => ProviderError::Interrupted,
            "timed_out" => ProviderError::TimedOut,
            "plan_used_up" => ProviderError::PlanUsedUp {
                resets_at: self.resets_in_ms.and_then(|ahead| {
                    let by = Duration::from_millis(ahead.unsigned_abs());
                    let now = SystemTime::now();
                    match ahead < 0 {
                        true => now.checked_sub(by),
                        false => now.checked_add(by),
                    }
                }),
            },
            _ => return Err(unknown("error.code")),
        })
    }
}

fn unknown(what: &str) -> ErrorBody {
    ErrorBody::new("fake_unknown", format!("{what}: nothing the fake knows"))
}

impl Reply {
    fn chunks(self) -> Result<Vec<Chunk>, ErrorBody> {
        let asked = match self.asks.is_empty() {
            true => None,
            false => Some(asked(&self.text.concat(), &self.asks)?),
        };
        let mut chunks: Vec<_> = self.text.into_iter().map(Chunk::Text).collect();
        let usage = self.usage.map(|tokens| Usage {
            input_tokens: tokens.input,
            cache_read_tokens: tokens.cache_read,
            cache_write_tokens: tokens.cache_write,
            output_tokens: tokens.output,
            regional: false,
        });
        if let Some(problem) = &self.error {
            chunks.extend(usage.map(Chunk::Usage));
            chunks.push(Chunk::Error(problem.error()?));
            return Ok(chunks);
        }
        if self.open {
            chunks.extend(usage.map(Chunk::Usage));
            return Ok(chunks);
        }
        chunks.push(Chunk::Usage(usage.unwrap_or(FakeProvider::USAGE)));
        if let Some(asked) = asked {
            chunks.push(Chunk::Asks(asked));
            chunks.push(Chunk::Done(StopReason::ToolUse));
            return Ok(chunks);
        }
        chunks.push(Chunk::Done(match self.stop.as_deref() {
            None | Some("end_turn") => StopReason::EndTurn,
            Some("max_tokens") => StopReason::MaxTokens,
            Some("context_window") => StopReason::ContextWindow,
            Some("refusal") => StopReason::Refusal,
            Some(_) => return Err(unknown("stop")),
        }));
        Ok(chunks)
    }
}

fn asked(text: &str, calls: &[Call]) -> Result<Asked, ErrorBody> {
    let calls = calls.iter().map(|call| {
        let arguments = match &call.arguments {
            Value::String(text) => text.clone(),
            object => object.to_string(),
        };
        (call.tool.as_str(), arguments)
    });
    let calls: Vec<_> = calls.collect();
    let calls: Vec<_> = calls.iter().map(|it| (it.0, it.1.as_str())).collect();
    Asked::scripted(text, &calls).ok_or_else(|| unknown("asks"))
}

impl Fake {
    fn script(&self, reply: Reply) -> Result<(), ErrorBody> {
        if let Some(problem) = reply.error.as_ref().filter(|_| reply.text.is_empty()) {
            self.provider.refuse(problem.error()?);
        } else if reply.open {
            let reply = self.provider.open(reply.chunks()?);
            lock(&self.open).push_back(reply);
        } else {
            self.provider.chunks(reply.chunks()?);
        }
        Ok(())
    }

    fn more(&self, reply: Reply) -> Result<(), ErrorBody> {
        let mut open = lock(&self.open);
        // Those that were stopped do not wait for anything.
        open.retain(|reply| !reply.is_over());
        let goes_on = reply.open;
        let Some(first) = open.front() else {
            return Err(ErrorBody::new("fake_not_open", "no reply is open"));
        };
        for chunk in reply.chunks()? {
            first.send(chunk);
        }
        if !goes_on {
            open.pop_front();
        }
        Ok(())
    }
}

fn lock<T>(mutex: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

pub(super) fn register(registry: &mut Registry, chat: &Chat) {
    let it = chat.clone();
    registry.method("fake.script", move |_: AppOrigin, params: Script| {
        let done = it.fake(&params.provider).and_then(|fake| {
            let mut replies = params.replies.into_iter();
            replies.try_for_each(|reply| fake.script(reply))
        });
        async move { done.map(|()| Empty {}) }
    });
    let it = chat.clone();
    registry.method("fake.more", move |_: AppOrigin, params: More| {
        let done = it.fake(&params.provider);
        let done = done.and_then(|fake| fake.more(params.reply));
        async move { done.map(|()| Empty {}) }
    });
    let it = chat.clone();
    registry.method("fake.requests", move |_: AppOrigin, params: Which| {
        let seen = it.fake(&params.provider).map(|fake| {
            let seen = fake.provider.seen().into_iter().map(|request| {
                let blocks = request.blocks.into_iter().map(|(role, text)| {
                    let role = match role {
                        Role::User => "user",
                        Role::Assistant => "assistant",
                    };
                    json!({"role": role, "text": text})
                });
                let rounds = request.rounds.into_iter().map(|round| {
                    let calls = round
                        .into_iter()
                        .map(|(tool, answer)| json!({"tool": tool, "answer": answer}));
                    Value::from(calls.collect::<Vec<_>>())
                });
                json!({
                    "model": request.model,
                    "system": request.system,
                    "blocks": blocks.collect::<Vec<_>>(),
                    "breakpoints": request.breakpoints,
                    "max_tokens": request.max_tokens,
                    "tools": request.tools,
                    "last": request.last,
                    "rounds": rounds.collect::<Vec<_>>(),
                })
            });
            Value::from(seen.collect::<Vec<_>>())
        });
        async move { seen }
    });
    let it = chat.clone();
    registry.method("fake.today", move |_: AppOrigin, params: Today| {
        it.inner.till.set_clock(Arc::new(params));
        async { Ok::<_, ErrorBody>(Empty {}) }
    });
    let it = chat.clone();
    registry.method("fake.reading", move |_: AppOrigin, params: Files| {
        let Files {
            live,
            holds_for_ms,
            call_ms,
            search_ms,
            plans,
        } = params;
        let reading = &it.inner.reading;
        reading.set(live, holds_for_ms, call_ms, search_ms);
        let_plans_take_tools(plans);
        async { Ok::<_, ErrorBody>(Empty {}) }
    });
    registry.method("fake.documents", |_: AppOrigin, params: Documents| {
        let held = hold::set(params.hold);
        async move { Ok::<_, ErrorBody>(json!({ "held": held })) }
    });
    let it = chat.clone();
    registry.method("fake.claude_plan", move |_: AppOrigin, params: StandIn| {
        it.inner.claude_plan.stand_in(params);
        let fakes = it.inner.till.fakes();
        fakes.has_program.store(true, Ordering::SeqCst);
        async { Ok::<_, ErrorBody>(Empty {}) }
    });
    let it = chat.clone();
    registry.method("fake.chatgpt", move |_: AppOrigin, params: Port| {
        let fakes = it.inner.till.fakes();
        let address = SocketAddr::from((Ipv4Addr::LOCALHOST, params.port));
        fakes.chatgpt.use_stub(address);
        fakes.has_openai.store(true, Ordering::SeqCst);
        async { Ok::<_, ErrorBody>(Empty {}) }
    });
    let it = chat.clone();
    registry.method("fake.tasks", move |_: AppOrigin, params: Reading| {
        tasks::set_fault(params.fault);
        let it = it.clone();
        async move {
            if let Some(message) = params.read.and_then(|id| Id::parse(&id).ok()) {
                tasks::collect(&it.inner.database, message).await;
            }
            Ok::<_, ErrorBody>(Empty {})
        }
    });
    let it = chat.clone();
    registry.method("fake.decisions", move |_: AppOrigin, params: Reading| {
        decisions::set_fault(params.fault);
        let it = it.clone();
        async move {
            if let Some(message) = params.read.and_then(|id| Id::parse(&id).ok()) {
                decisions::collect(&it.inner.database, message).await;
            }
            Ok::<_, ErrorBody>(Empty {})
        }
    });
}

/// Parameters of `fake.reading`: whether agents are given tools at all, how long
/// a reply keeps what its agent has read while it waits for an answer, how long
/// one look at something can take, and how long a search can go through files,
/// which is as long without a word about it. With `plans` agents on a plan are given
/// tools too.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Files {
    live: bool,
    #[serde(default)]
    holds_for_ms: Option<u64>,
    #[serde(default)]
    call_ms: Option<u64>,
    #[serde(default)]
    search_ms: Option<u64>,
    #[serde(default)]
    plans: bool,
}

/// Parameters of `fake.documents`: whether what is about to be written into a plan
/// document has to wait. The answer has how much of that is waiting.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Documents {
    hold: bool,
}

/// Parameters of `fake.tasks` and `fake.decisions`: what goes wrong from now on
/// when suggestions, or a question, are taken out of a message, and one to read
/// now.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Reading {
    fault: Fault,
    #[serde(default)]
    read: Option<String>,
}

/// Parameters of `fake.chatgpt`: the port on this Mac where a test's server answers
/// like OpenAI does for a ChatGPT plan.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Port {
    port: u16,
}

/// Parameters of `fake.today`, and the clock that stands still there.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Today {
    /// Days since 1 January 1970.
    day: i64,
}

impl Clock for Today {
    fn today(&self) -> i64 {
        self.day
    }
}

impl Chat {
    fn fake(&self, provider: &str) -> Result<&Fake, ErrorBody> {
        let id = settings::provider(provider).map_err(ErrorBody::from)?;
        let fake = self.inner.till.fakes().fake(id);
        fake.ok_or_else(|| unknown("provider"))
    }
}
