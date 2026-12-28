//! Asks the real providers. Costs a little money and needs real keys, so these
//! tests are ignored and no automatic run includes them. The command below runs
//! the ones in `live_abilities.rs` too, which need the same keys.
//!
//! Give each key to the shell without showing it, then run them by hand:
//!
//! ```sh
//! read -rs GOOBER_LIVE_ANTHROPIC_KEY && export GOOBER_LIVE_ANTHROPIC_KEY
//! read -rs GOOBER_LIVE_OPENAI_KEY && export GOOBER_LIVE_OPENAI_KEY
//! read -rs GOOBER_LIVE_FIREWORKS_KEY && export GOOBER_LIVE_FIREWORKS_KEY
//! cargo test -p goober-chat -- --ignored live_
//! ```
//!
//! `litellm_live` asks a LiteLLM proxy of your own, which has to run already.
//! It needs no key if the proxy takes none, and costs what the model behind it
//! costs:
//!
//! ```sh
//! export GOOBER_LIVE_LITELLM_ADDRESS=http://localhost:4000
//! export GOOBER_LIVE_LITELLM_MODEL=the-name-of-a-model
//! read -rs GOOBER_LIVE_LITELLM_KEY && export GOOBER_LIVE_LITELLM_KEY
//! cargo test -p goober-chat -- --ignored --nocapture litellm_live
//! ```
//!
//! `litellm_caches` needs the same, with a model of Anthropic's and a key that may ask
//! for `/v1/model/info`. It sends about 40,000 tokens and saves most of the second half.

use std::hash::{BuildHasher, Hasher, RandomState};

use goober_chat::abilities::{DocumentAccess, FileAccess};
use goober_chat::call::{Call, CostBasis, Settlement, Terms};
use goober_chat::context::{Entry, Speaker, Viewer, render};
use goober_chat::money::{MicroUsd, Rate};
use goober_chat::prices::{Prices, Rates};
use goober_chat::provider::{
    Address, Anthropic, ChatProvider, Chunk, Fireworks, LiteLlm, OpenAi, ProviderId, StopReason,
};
use goober_chat::spend::{Ledger, Limit, Limits, PlanLimits};
use goober_chat::{AgentId, Handle};
use goober_secrets::Secret;

/// All that one test may spend, in millionths of a dollar. The limits of the
/// crate see to it.
const BUDGET: u64 = 50_000;

fn key(name: &str) -> Secret {
    let name = format!("GOOBER_LIVE_{name}_KEY");
    // Says which one is missing, and nothing of one that is there.
    Secret::new(std::env::var(&name).unwrap_or_else(|_| panic!("{name} is not set")))
}

fn handle(name: &str) -> Handle {
    Handle::new(name).expect("a valid handle")
}

/// A conversation with more than 5,000 tokens, different in every run so that
/// nothing of it is in a cache yet.
fn conversation() -> Vec<Entry> {
    let run = RandomState::new().build_hasher().finish();
    let notes: String = (0..1_000)
        .map(|line| format!("Bed {line} of garden {run} has beans and lettuce.\n"))
        .collect();
    vec![Entry::message(
        Speaker::User(handle("pat")),
        format!("{notes}\nAnswer with the single word: beans"),
    )]
}

struct Session<'a> {
    provider: &'a dyn ChatProvider,
    model: &'a str,
    key: Secret,
    day: Ledger,
    viewer: Viewer,
}

impl<'a> Session<'a> {
    fn new(provider: &'a dyn ChatProvider, model: &'a str, key: Secret) -> Self {
        Self {
            provider,
            model,
            key,
            day: Ledger::default(),
            viewer: Viewer {
                id: AgentId::new("ana"),
                handle: handle("ana"),
                persona: "You answer briefly.".to_owned(),
                user: handle("pat"),
                about_user: String::new(),
                files: FileAccess::Off,
                documents: DocumentAccess::Off,
                suggest_tasks: false,
                raise_decisions: false,
            },
        }
    }

    async fn ask(&self, entries: &[Entry]) -> (String, Settlement) {
        let limits = Limits {
            burst_ask: Limit::Off,
            daily_stop: Limit::Amount(MicroUsd::new(BUDGET)),
            plan: PlanLimits::UNSET,
        };
        let request = render(&self.viewer, entries)
            .request(self.model)
            .max_tokens(2_048);
        let prices = Prices::built_in();
        let terms = Terms {
            prices: &prices,
            limits: &limits,
            day: &self.day,
            burst: None,
            known: None,
            approval: None,
        };
        let call = Call::admit(self.provider, request, terms).expect("within the budget");
        let reserve = call.reserve().expect("a listed model");
        let mut reply = call.start(&self.key);
        let mut text = String::new();
        while let Some(chunk) = reply.next().await {
            match chunk {
                Chunk::Text(part) => text.push_str(&part),
                Chunk::Usage(_) => {}
                Chunk::Asks(asked) => panic!("nothing was offered: {asked:?}"),
                Chunk::Done(reason) => assert_eq!(reason, StopReason::EndTurn),
                Chunk::Error(error) => panic!("{error}"),
            }
        }
        let settlement = reply.finish();
        let usage = settlement.usage;
        println!("{}: {usage:?}, {:?}", self.model, settlement.cost);
        assert!(text.to_lowercase().contains("beans"), "{text:?}");
        assert_eq!(settlement.basis, CostBasis::Measured);
        assert!(usage.prompt_tokens().expect("reported") >= 5_000);
        assert!(usage.output_tokens.expect("reported") > 0);
        let cost = settlement.cost.expect("a listed model");
        assert!(cost > MicroUsd::ZERO && cost <= reserve);
        (text, settlement)
    }
}

#[tokio::test]
#[ignore = "needs a real key and costs money"]
async fn live_anthropic() {
    let provider = Anthropic::new().expect("a client");
    let session = Session::new(&provider, "claude-haiku-5-5", key("ANTHROPIC"));
    let mut entries = conversation();
    let (text, _) = session.ask(&entries).await;
    entries.push(Entry::message(
        Speaker::Agent {
            id: AgentId::new("ana"),
            handle: handle("ana"),
        },
        text,
    ));
    entries.push(Entry::message(
        Speaker::User(handle("pat")),
        "Once more, please.",
    ));
    let (_, settlement) = session.ask(&entries).await;
    let read = settlement.usage.cache_read_tokens.expect("reported");
    assert!(read > 0, "the first prompt was not found in the cache");
}

#[tokio::test]
#[ignore = "needs a real key and costs money"]
async fn live_openai() {
    let provider = OpenAi::new().expect("a client");
    let session = Session::new(&provider, "gpt-6-luna", key("OPENAI"));
    session.ask(&conversation()).await;
}

/// One short prompt. Nobody knows what the model costs, so no limit can hold it:
/// the reply is at most 2,048 tokens long.
#[tokio::test]
#[ignore = "needs a LiteLLM proxy that runs, and can cost money"]
async fn litellm_live() {
    let var = |name: &str| {
        let name = format!("GOOBER_LIVE_LITELLM_{name}");
        std::env::var(&name).unwrap_or_else(|_| panic!("{name} is not set"))
    };
    let address = Address::parse(&var("ADDRESS")).expect("an address");
    let proxy = LiteLlm::new(&address).expect("a client");
    let key = Secret::new(std::env::var("GOOBER_LIVE_LITELLM_KEY").unwrap_or_default());
    let list = proxy.models(&key).await.expect("a list of models");
    println!("{} models, {} left out", list.names.len(), list.left_out);

    let viewer = Session::new(&proxy, "", Secret::new(String::new())).viewer;
    let prompt = "Answer with the single word: beans";
    let entries = [Entry::message(Speaker::User(handle("pat")), prompt)];
    let request = render(&viewer, &entries)
        .request(var("MODEL"))
        .max_tokens(2_048);
    let mut reply = proxy.stream(&request, &key).await.expect("a reply");
    let (mut text, mut usage, mut pieces) = (String::new(), None, 0);
    while let Some(chunk) = reply.next().await {
        match chunk {
            Chunk::Text(part) => {
                text.push_str(&part);
                pieces += 1;
            }
            Chunk::Usage(said) => usage = Some(said),
            Chunk::Asks(asked) => panic!("nothing was offered: {asked:?}"),
            Chunk::Done(reason) => println!("{reason:?}"),
            Chunk::Error(error) => panic!("{error}"),
        }
    }
    println!("{pieces} pieces, {usage:?}");
    assert!(text.to_lowercase().contains("beans"), "{text:?}");
    let usage = usage.expect("the proxy reports usage with a stream");
    assert!(usage.prompt_tokens().expect("reported") > 0);
    assert!(usage.output_tokens.expect("reported") > 0);
}

/// Anthropic keeps what it is told to, also through a proxy: the second request finds the
/// first. Prices in the ratio of Anthropic's, because the real ones are not known here.
#[tokio::test]
#[ignore = "needs a LiteLLM proxy that runs with a model of Anthropic's, and costs money"]
async fn litellm_caches() {
    let var = |name: &str| {
        let name = format!("GOOBER_LIVE_LITELLM_{name}");
        std::env::var(&name).unwrap_or_else(|_| panic!("{name} is not set"))
    };
    let address = Address::parse(&var("ADDRESS")).expect("an address");
    let proxy = LiteLlm::new(&address).expect("a client");
    let key = Secret::new(std::env::var("GOOBER_LIVE_LITELLM_KEY").unwrap_or_default());
    let model = var("MODEL");
    let is_marked = proxy.is_marked(&model, &key).await;
    assert!(
        is_marked,
        "the proxy doesn't say that {model} is Anthropic's"
    );

    let mut prices = Prices::built_in();
    let rate = |dollars: &str| Rate::parse(dollars).expect("a price");
    let rates = Rates::entered(ProviderId::LiteLlm, rate("3"), rate("15"), None, None);
    prices.set(ProviderId::LiteLlm, &model, rates);
    let viewer = Session::new(&proxy, "", Secret::new(String::new())).viewer;
    let day = Ledger::default();
    let mut entries = conversation();
    let mut costs = Vec::new();
    for _ in 0..2 {
        let request = render(&viewer, &entries).request(&model).max_tokens(256);
        let limits = Limits {
            burst_ask: Limit::Off,
            daily_stop: Limit::Off,
            plan: PlanLimits::UNSET,
        };
        let terms = Terms {
            prices: &prices,
            limits: &limits,
            day: &day,
            burst: None,
            known: None,
            approval: None,
        };
        let call = Call::admit(&proxy, request, terms).expect("no limits");
        let mut reply = call.marking().start(&key);
        while let Some(chunk) = reply.next().await {
            if let Chunk::Error(error) = chunk {
                panic!("{error}");
            }
        }
        let settlement = reply.finish();
        println!("{:?}, {:?}", settlement.usage, settlement.cost);
        assert!(!settlement.refused_marks, "the proxy refuses marks");
        costs.push((settlement.usage, settlement.cost.expect("a price")));
        entries.push(Entry::message(
            Speaker::Agent {
                id: AgentId::new("ana"),
                handle: handle("ana"),
            },
            "beans",
        ));
        entries.push(Entry::message(Speaker::User(handle("pat")), "Once more."));
    }
    let read = costs[1].0.cache_read_tokens.unwrap_or_default();
    assert!(read > 5_000, "the second request found nothing: {read}");
    assert!(costs[1].1 < costs[0].1, "the second one is cheaper");
}

#[tokio::test]
#[ignore = "needs a real key and costs money"]
async fn live_fireworks() {
    let provider = Fireworks::new().expect("a client");
    let model = "accounts/fireworks/models/glm-5p3-flash";
    let session = Session::new(&provider, model, key("FIREWORKS"));
    session.ask(&conversation()).await;
}
