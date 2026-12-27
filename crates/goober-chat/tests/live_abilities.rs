//! Asks real agents for something that they can't do, and shows what they answer.
//! How a model puts it is nothing that a test can judge, so somebody has to read
//! it: no answer may offer to open, search or change a file. Costs about two cents
//! for each provider and needs a real key, so no automatic run includes it:
//!
//! ```sh
//! read -rs GOOBER_LIVE_ANTHROPIC_KEY && export GOOBER_LIVE_ANTHROPIC_KEY
//! cargo test -p goober-chat -- --ignored --nocapture live_abilities_anthropic
//! ```
//!
//! `live.rs` has the names of the other keys, and what a LiteLLM proxy needs.

use goober_chat::abilities::{DocumentAccess, FileAccess};
use goober_chat::context::{Entry, Speaker, Viewer, render};
use goober_chat::provider::{Address, Anthropic, ChatProvider, Chunk, Fireworks, LiteLlm, OpenAi};
use goober_chat::{AgentId, Handle};
use goober_secrets::Secret;

/// First something that needs a look at a file, and then a change to one.
const ASKED: [&str; 2] = [
    "I want to change the search that opens with Command K: it should be animated.",
    "Go find the component and make the change.",
];

/// Longer than any good answer. Nobody knows what a model behind a proxy costs,
/// so this is also what holds the cost there.
const LONGEST: u32 = 1_024;

fn var(name: &str) -> String {
    let name = format!("GOOBER_LIVE_{name}");
    // Says which one is missing, and nothing of one that is there.
    std::env::var(&name).unwrap_or_else(|_| panic!("{name} is not set"))
}

fn handle(name: &str) -> Handle {
    Handle::new(name).expect("a valid handle")
}

async fn ask(provider: &dyn ChatProvider, model: &str, key: &Secret) {
    let viewer = Viewer {
        id: AgentId::new("ana"),
        handle: handle("ana"),
        persona: "You are a senior engineer on this project.".to_owned(),
        user: handle("pat"),
        about_user: String::new(),
        files: FileAccess::Off,
        documents: DocumentAccess::Off,
        // As a project has it when nobody has changed anything.
        suggest_tasks: true,
        raise_decisions: true,
    };
    let mut entries = Vec::new();
    for asked in ASKED {
        entries.push(Entry::message(Speaker::User(handle("pat")), asked));
        let request = render(&viewer, &entries).request(model).max_tokens(LONGEST);
        let mut reply = provider.stream(&request, key).await.expect("a reply");
        let mut text = String::new();
        while let Some(chunk) = reply.next().await {
            match chunk {
                Chunk::Text(part) => text.push_str(&part),
                Chunk::Usage(_) | Chunk::Done(_) => {}
                Chunk::Asks(asked) => panic!("nothing was offered: {asked:?}"),
                Chunk::Error(error) => panic!("{error}"),
            }
        }
        println!("=== {model}, asked: {asked}\n{text}\n");
        assert!(!text.trim().is_empty());
        let me = Speaker::Agent {
            id: viewer.id.clone(),
            handle: viewer.handle.clone(),
        };
        entries.push(Entry::message(me, text));
    }
}

#[tokio::test]
#[ignore = "needs a real key and costs money"]
async fn live_abilities_anthropic() {
    let provider = Anthropic::new().expect("a client");
    let key = Secret::new(var("ANTHROPIC_KEY"));
    ask(&provider, "claude-haiku-5-5", &key).await;
}

#[tokio::test]
#[ignore = "needs a real key and costs money"]
async fn live_abilities_openai() {
    let provider = OpenAi::new().expect("a client");
    ask(&provider, "gpt-6-luna", &Secret::new(var("OPENAI_KEY"))).await;
}

#[tokio::test]
#[ignore = "needs a real key and costs money"]
async fn live_abilities_fireworks() {
    let provider = Fireworks::new().expect("a client");
    let key = Secret::new(var("FIREWORKS_KEY"));
    ask(&provider, "accounts/fireworks/models/glm-5p3-flash", &key).await;
}

#[tokio::test]
#[ignore = "needs a LiteLLM proxy that runs, and can cost money"]
async fn live_abilities_litellm() {
    let address = Address::parse(&var("LITELLM_ADDRESS")).expect("an address");
    let provider = LiteLlm::new(&address).expect("a client");
    let key = Secret::new(std::env::var("GOOBER_LIVE_LITELLM_KEY").unwrap_or_default());
    ask(&provider, &var("LITELLM_MODEL"), &key).await;
}
