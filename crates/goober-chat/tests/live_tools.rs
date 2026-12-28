//! Lets real models use tools, to see that providers take what Goober sends: the
//! list of tools, a call with its answer, and a last request that allows none. The
//! files are made up here, so nothing of this machine is sent. Costs about a cent
//! for each provider and needs a real key, so no automatic run includes it:
//!
//! ```sh
//! read -rs GOOBER_LIVE_ANTHROPIC_KEY && export GOOBER_LIVE_ANTHROPIC_KEY
//! cargo test -p goober-chat -- --ignored --nocapture live_tool_round_anthropic
//! ```
//!
//! `live.rs` has the names of the other keys, and what a LiteLLM proxy needs.
//! `live_tools_litellm` tries one with everything that Goober knows about it.

use goober_chat::abilities::{DocumentAccess, FileAccess};
use goober_chat::context::{Entry, Render, Speaker, Viewer, render};
use goober_chat::provider::{
    Address, Anthropic, ChatProvider, Chunk, Fireworks, LiteLlm, OpenAi, ProviderRequest,
    StopReason,
};
use goober_chat::rounds::{Answer, Asked};
use goober_chat::tools::{Arguments, Support, ToolSet};
use goober_chat::{AgentId, Handle};
use goober_secrets::Secret;

/// Only who has read the file knows it.
const WORD: &str = "borlotti";
const LONGEST: u32 = 1_024;
/// More than this question can need.
const ROUNDS: usize = 4;

fn var(name: &str) -> String {
    let name = format!("GOOBER_LIVE_{name}");
    // Says which one is missing, and nothing of one that is there.
    std::env::var(&name).unwrap_or_else(|_| panic!("{name} is not set"))
}

fn handle(name: &str) -> Handle {
    Handle::new(name).expect("a valid handle")
}

fn question() -> Render {
    let viewer = Viewer {
        id: AgentId::new("ana"),
        handle: handle("ana"),
        persona: "You help with a small garden project.".to_owned(),
        user: handle("pat"),
        about_user: String::new(),
        files: FileAccess::On,
        documents: DocumentAccess::Off,
        suggest_tasks: false,
        raise_decisions: false,
    };
    let asked = "Which beans does the project's plan name? Look at its files, and answer in one \
                 sentence.";
    render(
        &viewer,
        &[Entry::message(Speaker::User(handle("pat")), asked)],
    )
}

/// The files of a project that does not exist.
fn look(asked: &Asked) -> Vec<Answer> {
    let answers = asked.calls().map(|arguments| match arguments {
        Arguments::ListFiles(_) => Answer::new("plan.md\n"),
        Arguments::ReadFile(file) if file.path == "plan.md" => Answer::new(format!(
            "1\t# Plan\n2\tGrow {WORD} beans along the fence.\n"
        )),
        Arguments::ReadFile(_) => Answer::failed("There is no such file."),
        Arguments::SearchFiles(_) => Answer::new(format!(
            "file: plan.md\n2: Grow {WORD} beans along the fence.\n"
        )),
        Arguments::ListDocuments(_)
        | Arguments::ReadDocument(_)
        | Arguments::CreateDocument(_)
        | Arguments::EditDocument(_) => panic!("only the tools for files are given"),
    });
    answers.collect()
}

struct Said {
    text: String,
    asked: Option<Asked>,
    stop: Option<StopReason>,
}

async fn send(provider: &dyn ChatProvider, request: &ProviderRequest, key: &Secret) -> Said {
    let mut reply = provider.stream(request, key).await.expect("a reply");
    let mut said = Said {
        text: String::new(),
        asked: None,
        stop: None,
    };
    while let Some(chunk) = reply.next().await {
        match chunk {
            Chunk::Text(part) => said.text.push_str(&part),
            Chunk::Usage(usage) => println!("{usage:?}"),
            Chunk::Asks(asked) => said.asked = Some(asked),
            Chunk::Done(stop) => said.stop = Some(stop),
            Chunk::Error(error) => panic!("{error}"),
        }
    }
    said
}

/// Until it answers, and then the same once more with a last request that comes
/// too early.
async fn tool_round(provider: &dyn ChatProvider, model: &str, key: &Secret) {
    let first = question()
        .request(model)
        .max_tokens(LONGEST)
        .offering(ToolSet::files(), Support::Unknown);
    let mut request = first.clone();
    let mut early = None;
    for round in 0.. {
        assert!(round < ROUNDS, "{model} never answers");
        let said = send(provider, &request, key).await;
        let Some(asked) = said.asked else {
            println!("=== {model}, after {round} rounds: {}\n", said.text);
            assert!(round > 0, "it answers without a look");
            assert!(said.text.to_lowercase().contains(WORD), "{}", said.text);
            assert_eq!(said.stop, Some(StopReason::EndTurn));
            break;
        };
        assert_eq!(said.stop, Some(StopReason::ToolUse));
        let answers = look(&asked);
        request = request.after(asked.answered(answers));
        early.get_or_insert_with(|| request.clone().last());
    }
    let said = send(provider, &early.expect("a round"), key).await;
    println!("=== {model}, with what it had: {}\n", said.text);
    assert!(said.asked.is_none(), "it was told not to");
    assert!(!said.text.trim().is_empty());
}

#[tokio::test]
#[ignore = "needs a real key and costs money"]
async fn live_tool_round_anthropic() {
    let provider = Anthropic::new().expect("a client");
    let key = Secret::new(var("ANTHROPIC_KEY"));
    tool_round(&provider, "claude-haiku-5-5", &key).await;
}

/// One that thinks, because its thoughts have to go back unchanged.
#[tokio::test]
#[ignore = "needs a real key and costs money"]
async fn live_tool_round_anthropic_thinking() {
    let provider = Anthropic::new().expect("a client");
    let key = Secret::new(var("ANTHROPIC_KEY"));
    tool_round(&provider, "claude-sonnet-5-6", &key).await;
}

#[tokio::test]
#[ignore = "needs a real key and costs money"]
async fn live_tool_round_openai() {
    let provider = OpenAi::new().expect("a client");
    let key = Secret::new(var("OPENAI_KEY"));
    tool_round(&provider, "gpt-5.4-mini", &key).await;
}

#[tokio::test]
#[ignore = "needs a real key and costs money"]
async fn live_tool_round_fireworks() {
    let provider = Fireworks::new().expect("a client");
    let key = Secret::new(var("FIREWORKS_KEY"));
    tool_round(&provider, "accounts/fireworks/models/glm-5p3-flash", &key).await;
}

/// First what the proxy says about its models, if the key may ask.
#[tokio::test]
#[ignore = "needs a LiteLLM proxy that runs, and can cost money"]
async fn live_tools_litellm() {
    let address = Address::parse(&var("LITELLM_ADDRESS")).expect("an address");
    let provider = LiteLlm::new(&address).expect("a client");
    let key = Secret::new(std::env::var("GOOBER_LIVE_LITELLM_KEY").unwrap_or_default());
    let model = var("LITELLM_MODEL");
    match provider.can_use_tools(&key).await {
        Ok(known) => println!("the proxy says: {:?}", known.get(&model)),
        Err(error) => println!("the proxy doesn't say: {error}"),
    }
    tool_round(&provider, &model, &key).await;
}
