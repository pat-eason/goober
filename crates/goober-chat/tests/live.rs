//! Asks the real providers. Costs a little money and needs real keys, so these
//! tests are ignored and no automatic run includes them.
//!
//! Give each key to the shell without showing it, then run them by hand:
//!
//! ```sh
//! read -rs GOOBER_LIVE_ANTHROPIC_KEY && export GOOBER_LIVE_ANTHROPIC_KEY
//! read -rs GOOBER_LIVE_OPENAI_KEY && export GOOBER_LIVE_OPENAI_KEY
//! read -rs GOOBER_LIVE_FIREWORKS_KEY && export GOOBER_LIVE_FIREWORKS_KEY
//! cargo test -p goober-chat -- --ignored live_
//! ```

use std::hash::{BuildHasher, Hasher, RandomState};

use goober_chat::call::{Call, CostBasis, Settlement, Terms};
use goober_chat::context::{Entry, Speaker, Viewer, render};
use goober_chat::money::MicroUsd;
use goober_chat::prices::Prices;
use goober_chat::provider::{Anthropic, ChatProvider, Chunk, Fireworks, OpenAi, StopReason};
use goober_chat::spend::{Ledger, Limit, Limits};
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
                suggest_tasks: false,
            },
        }
    }

    async fn ask(&self, entries: &[Entry]) -> (String, Settlement) {
        let limits = Limits {
            burst_ask: Limit::Off,
            daily_stop: Limit::Amount(MicroUsd::new(BUDGET)),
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

#[tokio::test]
#[ignore = "needs a real key and costs money"]
async fn live_fireworks() {
    let provider = Fireworks::new().expect("a client");
    let model = "accounts/fireworks/models/glm-5p3-flash";
    let session = Session::new(&provider, model, key("FIREWORKS"));
    session.ask(&conversation()).await;
}
