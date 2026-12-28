//! What a reply that uses tools costs, what the user is asked about it, and what
//! happens with models that take no tools.

use std::sync::LazyLock;

use serde_json::{Value, json};

use super::*;
use crate::abilities::{DocumentAccess, FileAccess};
use crate::context::{Viewer, render};
use crate::decision::Writer;
use crate::documents::{After, Listed};
use crate::money::Rate;
use crate::prices::Rates;
use crate::provider::{
    Answer as Http, Anthropic, FakeProvider, Fireworks, LiteLlm, OpenAi, StopReason, Stub, Usage,
};
use crate::rounds::{Answer, Asked};
use crate::spend::{Ask, Limit, PlanLimits};
use crate::testing::{Numbers, agent, says, user, viewer};
use crate::tools::{Support, TEXT_PER_CALL, TEXT_PER_REPLY, ToolSet};

const FILE: (&str, &str) = ("read_file", r#"{"path":"beans.md"}"#);

const OFF: Limits = Limits {
    burst_ask: Limit::Off,
    daily_stop: Limit::Off,
    plan: PlanLimits::UNSET,
};

fn prices() -> &'static Prices {
    static PRICES: LazyLock<Prices> = LazyLock::new(Prices::built_in);
    &PRICES
}

fn key() -> Secret {
    Secret::new("not a real key".to_owned())
}

fn question(text: &str, model: &str) -> ProviderRequest {
    render(&viewer("ana"), &[says(user(), text)])
        .request(model)
        .offering(ToolSet::files(), Support::Unknown)
}

async fn read(mut reply: Reply<'_>) -> (Vec<Chunk>, Settlement) {
    let mut chunks = Vec::new();
    while let Some(chunk) = reply.next().await {
        chunks.push(chunk);
    }
    (chunks, reply.finish())
}

/// Sends it without any limit.
async fn go(
    provider: &dyn ChatProvider,
    request: ProviderRequest,
    day: &Ledger,
) -> (Vec<Chunk>, Settlement) {
    let (key, burst) = (key(), Ledger::default());
    let terms = Terms {
        prices: prices(),
        limits: &OFF,
        day,
        burst: Some(&burst),
        known: None,
        approval: None,
    };
    let call = Call::admit(provider, request, terms).expect("no limits");
    read(call.start(&key)).await
}

fn text_of(chunks: &[Chunk]) -> String {
    let texts = chunks.iter().filter_map(|chunk| match chunk {
        Chunk::Text(text) => Some(text.as_str()),
        _ => None,
    });
    texts.collect()
}

fn provider(id: ProviderId, stub: &Stub) -> Box<dyn ChatProvider> {
    match id {
        ProviderId::Anthropic => Box::new(Anthropic::stub(stub.address)),
        ProviderId::OpenAi => Box::new(OpenAi::stub(stub.address)),
        ProviderId::Fireworks => Box::new(Fireworks::stub(stub.address)),
        ProviderId::LiteLlm => Box::new(LiteLlm::stub(stub.address)),
        ProviderId::ClaudePlan => panic!("it has no address"),
        ProviderId::ChatGpt => panic!("it is in chatgpt_tests"),
    }
}

/// A complete answer: "Beans." for 100 tokens in and 10 out.
fn beans(id: ProviderId) -> Http {
    let events = match id {
        ProviderId::Anthropic => vec![
            json!({"type": "message_start", "message": {"usage": {"input_tokens": 100}}}),
            json!({"type": "content_block_delta", "index": 0,
                "delta": {"type": "text_delta", "text": "Beans."}}),
            json!({"type": "message_delta", "delta": {"stop_reason": "end_turn"},
                "usage": {"output_tokens": 10}}),
            json!({"type": "message_stop"}),
        ],
        _ => vec![
            json!({"choices": [{"delta": {"content": "Beans."}, "finish_reason": "stop"}]}),
            json!({"choices": [], "usage": {"prompt_tokens": 100, "completion_tokens": 10}}),
        ],
    };
    sse(&events)
}

fn sse(events: &[Value]) -> Http {
    let events = events.iter().map(|event| format!("data: {event}\n\n"));
    Http::events(&(events.collect::<String>() + "data: [DONE]\n\n"))
}

/// A model of the table, so that it has a price. A proxy's has none.
fn model_of(id: ProviderId) -> &'static str {
    match id {
        ProviderId::Anthropic => "claude-opus-5-6",
        ProviderId::OpenAi => "gpt-5.4",
        ProviderId::Fireworks => "accounts/fireworks/models/glm-5p3",
        ProviderId::LiteLlm | ProviderId::ClaudePlan | ProviderId::ChatGpt => "a-model",
    }
}

/// The model takes no tools. The user gets an answer all the same, sees no
/// error, and pays for one request.
#[tokio::test]
async fn tools_refused_is_free() {
    for id in ProviderId::WITH_KEY {
        for status in [400, 404, 422] {
            let words = r#"{"error":{"message":"nobody knows these words","code":"x"}}"#;
            let refusal = Http::status(status, "", words);
            let stub = Stub::start(vec![refusal, beans(id)]).await;
            let day = Ledger::default();
            let request = question("Which beans?", model_of(id));
            let once = quote(id, &request, prices(), None).reserve;
            let (chunks, settlement) = go(&*provider(id, &stub), request, &day).await;
            assert_eq!(text_of(&chunks), "Beans.");
            assert_eq!(chunks.last(), Some(&Chunk::Done(StopReason::EndTurn)));
            assert_eq!(settlement.takes_tools, Some(false), "{id:?}");
            assert!(settlement.billed);

            // The same request less the tools, once.
            let seen = stub.seen();
            assert_eq!(seen.len(), 2);
            let (mut first, second) = (seen[0].json(), seen[1].json());
            let tools = first.as_object_mut().expect("an object").remove("tools");
            assert!(tools.is_some());
            assert_eq!(first, second);

            // Paid like one that was sent without tools, on one reservation.
            let cost = settlement.cost;
            let plain = render(&viewer("ana"), &[says(user(), "Which beans?")]);
            let stub = Stub::start(vec![beans(id)]).await;
            let plain = plain.request(model_of(id));
            let (_, alone) = go(&*provider(id, &stub), plain, &Ledger::default()).await;
            assert_eq!((cost, settlement.usage), (alone.cost, alone.usage));
            assert!(cost <= once);
            assert_eq!(day.spent(), cost.unwrap_or_default());
            assert_eq!(day.reserved(), MicroUsd::ZERO);
        }
    }

    // Both are refused, so it was not the tools. One error, that of the second
    // try, and nothing to pay.
    let day = Ledger::default();
    for (first, second, error) in [
        (400, 400, ProviderError::Rejected { status: 400 }),
        (404, 404, ProviderError::ModelNotFound),
        (404, 401, ProviderError::Auth),
        (422, 404, ProviderError::ModelNotFound),
    ] {
        let answers = [first, second].map(|status| Http::status(status, "", "{}"));
        let stub = Stub::start(answers.into()).await;
        let proxy = provider(ProviderId::LiteLlm, &stub);
        let (chunks, settlement) = go(&*proxy, question("Which beans?", "a-model"), &day).await;
        assert_eq!(chunks, [Chunk::Error(error)]);
        assert!(!settlement.billed);
        assert_eq!((stub.count(), settlement.takes_tools), (2, None));
    }

    // Nothing else is a reason to try again without them, and neither is a
    // refusal of a request that has none.
    let plain = render(&viewer("ana"), &[says(user(), "Which beans?")]).request("a-model");
    let offered = question("Which beans?", "a-model");
    for (status, request) in [
        (401, offered.clone()),
        (413, offered.clone()),
        (500, offered.clone()),
        (400, plain.clone()),
        (404, plain.clone()),
        (422, plain),
    ] {
        let stub = Stub::start(vec![Http::status(status, "", "{}")]).await;
        let proxy = provider(ProviderId::LiteLlm, &stub);
        let (_, settlement) = go(&*proxy, request, &day).await;
        assert_eq!(
            (stub.count(), settlement.takes_tools),
            (1, None),
            "{status}"
        );
    }
}

/// A model that had begun is paid for, whatever the provider says then, and nothing is
/// sent once more. Thinking is enough for that, and so is anything else that nobody has
/// seen. When nothing came at all, it is free as before.
#[tokio::test]
async fn a_model_that_has_only_thought_is_paid_for() {
    let piece = |delta: Value| json!({"choices": [{"index": 0, "delta": delta}]});
    let thinks = |delta: Value| {
        json!({"type": "content_block_delta", "index": 0,
            "delta": {"type": "thinking_delta", "thinking": delta}})
    };
    // No text and no numbers. What each says before its model does anything is first.
    let quiet = |id| match id {
        ProviderId::Anthropic => json!({"type": "ping"}),
        _ => piece(json!({"role": "assistant", "content": "", "tool_calls": null})),
    };
    let signs = |id| match id {
        ProviderId::Anthropic => vec![
            json!({"type": "message_start", "message": {"id": "m"}}),
            thinks(json!("Hm.")),
        ],
        _ => vec![
            piece(json!({"role": "assistant", "reasoning_content": "Hm."})),
            piece(json!({"thinking_blocks": [{"type": "thinking", "thinking": "Hm."}]})),
            // Of a company that nobody here knows.
            piece(json!({"reasoning": "Hm."})),
            piece(
                json!({"tool_calls": [{"index": 0, "id": "a", "type": "function",
                "function": {"name": "read_file", "arguments": ""}}]}),
            ),
        ],
    };
    let too_long = json!({"type": "error", "error": {"code": "context_length_exceeded"}});
    // Only a proxy says a status by then, and that could be about tools.
    let refused = json!({"type": "error", "error": {"message": "x", "code": "400"}});
    for id in ProviderId::WITH_KEY {
        let is_proxy = id == ProviderId::LiteLlm;
        let errors = [(&too_long, false), (&refused, is_proxy)];
        for (error, is_tried_again) in errors {
            for sign in signs(id) {
                let answers = vec![sse(&[quiet(id), sign.clone(), error.clone()]), beans(id)];
                let stub = Stub::start(answers).await;
                let day = Ledger::default();
                let request = question("Which beans?", model_of(id));
                let (chunks, settlement) = go(&*provider(id, &stub), request, &day).await;
                assert!(matches!(chunks[..], [Chunk::Error(_)]), "{chunks:?}");
                assert_eq!(stub.count(), 1, "{id:?}: {sign}");
                assert!(settlement.billed, "{id:?}: {sign}");
                assert_ne!(settlement.cost, Some(MicroUsd::ZERO));
                assert_eq!(settlement.takes_tools, None);
            }
            if is_tried_again {
                let stub = Stub::start(vec![sse(&[quiet(id), error.clone()]), beans(id)]).await;
                let request = question("Which beans?", model_of(id));
                let (chunks, settlement) =
                    go(&*provider(id, &stub), request, &Ledger::default()).await;
                assert_eq!(text_of(&chunks), "Beans.");
                assert_eq!((stub.count(), settlement.takes_tools), (2, Some(false)));
            }
        }
        let stub = Stub::start(vec![sse(&[quiet(id), too_long.clone()])]).await;
        let request = question("Which beans?", model_of(id));
        let (chunks, settlement) = go(&*provider(id, &stub), request, &Ledger::default()).await;
        assert_eq!(chunks, [Chunk::Error(ProviderError::ContextFull)]);
        assert!(!settlement.billed, "{id:?}");
        assert_eq!(settlement.cost, Some(MicroUsd::ZERO));
    }
}

/// The same for every set there is. An agent that has no tools after all is not
/// told that it has some, and not which plan documents there are.
#[tokio::test]
async fn the_text_goes_with_the_tools() {
    let document = Listed {
        id: "id-plan".to_owned(),
        title: "The plan".to_owned(),
        version: 1,
        written_by: Writer::User,
        after: After::default(),
        bytes: 10,
        waiting: 0,
    };
    let request = |files: FileAccess, documents: DocumentAccess| {
        let told = Viewer {
            files,
            documents,
            ..viewer("ana")
        };
        render(&told, &[says(user(), "Which beans?")]).request("a-model")
    };
    let known = async |request: ProviderRequest, answers: Vec<Http>| {
        let stub = Stub::start(answers).await;
        let proxy = provider(ProviderId::LiteLlm, &stub);
        let (chunks, settlement) = go(&*proxy, request, &Ledger::default()).await;
        assert_eq!(text_of(&chunks), "Beans.");
        (stub.seen(), settlement)
    };
    let beans = || beans(ProviderId::LiteLlm);
    let no_files = FileAccess::Off;
    let no_documents = DocumentAccess::Off;
    let plain = request(no_files, no_documents);
    assert!(plain.system.iter().any(|it| it == no_files.text()));
    let (alone, _) = known(plain.clone(), vec![beans()]).await;
    for (read, write) in [
        (FileAccess::On, DocumentAccess::On),
        (FileAccess::IfGiven, DocumentAccess::IfGiven),
    ] {
        for (files, documents, set) in [
            (read, no_documents, ToolSet::files()),
            (no_files, write, ToolSet::plan()),
            (read, write, ToolSet::files_and_plan()),
        ] {
            let offered = request(files, documents).offering(set, Support::Unknown);
            assert!(offered.system.iter().any(|it| it == files.text()));
            let offered = offered.listing(std::slice::from_ref(&document));
            let answers = vec![Http::status(400, "", "{}"), beans()];
            let (seen, settlement) = known(offered, answers).await;
            assert_eq!(seen.len(), 2);
            let names = seen[0].json()["tools"].as_array().map(Vec::len);
            assert_eq!(names, Some(set.tools().len()));
            let is_listed = seen[0].json().to_string().contains("The plan");
            assert_eq!(is_listed, set.has_documents());
            assert_eq!(seen[1].json(), alone[0].json());
            assert_eq!(settlement.takes_tools, Some(false));
            // So the next one, which begins without tools, goes on from there.
            assert!(settlement.known.expect("counted").begins(&plain));
        }
    }
}

/// Later requests refer to calls, so there is no way back to one without tools.
/// A refusal costs nothing, and a yes of the user is still good.
#[tokio::test]
async fn only_the_first_request_goes_without_tools() {
    let asked = Asked::scripted("", &[FILE]).expect("a call");
    let round = asked.answered(vec![Answer::new("Beans.")]);
    let later = question("Which beans?", "claude-opus-5-6").after(round);
    let (day, burst) = (Ledger::default(), Ledger::default());
    let limits = Limits {
        burst_ask: Limit::Amount(MicroUsd::ZERO),
        ..OFF
    };
    for request in [later.clone(), later.last()] {
        let stub = Stub::start(vec![Http::status(400, "", "{}")]).await;
        let provider = provider(ProviderId::Anthropic, &stub);
        let admit = |approval| {
            let terms = Terms {
                prices: prices(),
                limits: &limits,
                day: &day,
                burst: Some(&burst),
                known: None,
                approval,
            };
            Call::admit(&*provider, request.clone(), terms)
        };
        let Err(Refusal::Ask(ask)) = admit(None).map(drop) else {
            panic!("asks")
        };
        let shown = MicroUsd::new(5_000_000);
        let call = admit(Some(ask.approve_rest(shown))).expect("a yes");
        let key = key();
        let (chunks, settlement) = read(call.start(&key)).await;
        let refused = ProviderError::Rejected { status: 400 };
        assert_eq!(chunks, [Chunk::Error(refused)]);
        assert_eq!(stub.count(), 1);
        assert_eq!(settlement.cost, Some(MicroUsd::ZERO));
        assert_eq!(settlement.takes_tools, None);
        assert_eq!(settlement.approval.expect("all of it").left(), shown);
    }
}

/// What a proxy can do with tools when nobody knows the model behind it.
#[tokio::test]
async fn unknown_model_rules() {
    let id = ProviderId::LiteLlm;
    let request = || question("Which beans?", "a-model");
    let ask = |answers: Vec<Http>, request: ProviderRequest| async move {
        let stub = Stub::start(answers).await;
        let said = go(&*provider(id, &stub), request, &Ledger::default()).await;
        (said, stub.seen())
    };

    // It leaves them out and says nothing. So nothing is known afterwards.
    let ((chunks, settlement), seen) = ask(vec![beans(id)], request()).await;
    assert_eq!(text_of(&chunks), "Beans.");
    assert_eq!((seen.len(), settlement.takes_tools), (1, None));

    // It says that all is well before it has asked, and then it is not.
    let error = json!({"error": {"message": "x", "type": "None", "code": "400"}});
    let late = sse(std::slice::from_ref(&error));
    let ((chunks, settlement), seen) = ask(vec![late, beans(id)], request()).await;
    assert_eq!(text_of(&chunks), "Beans.");
    assert_eq!(chunks.last(), Some(&Chunk::Done(StopReason::EndTurn)));
    assert_eq!((seen.len(), settlement.takes_tools), (2, Some(false)));
    // Not once there was something of a reply: that was paid for, and read.
    let text = json!({"choices": [{"delta": {"content": "Be"}}]});
    let late = sse(&[text, error]);
    let ((chunks, settlement), seen) = ask(vec![late, beans(id)], request()).await;
    assert_eq!(text_of(&chunks), "Be");
    assert!(matches!(chunks.last(), Some(Chunk::Error(_))));
    assert_eq!((seen.len(), settlement.takes_tools), (1, None));

    // A call, whatever the reason says and without an id.
    for reason in ["stop", "tool_calls", "eos_token"] {
        let call = json!({"function": {"name": "read_file", "arguments": FILE.1}});
        let events = [
            json!({"choices": [{"delta": {"content": null, "tool_calls": [call]}}]}),
            json!({"choices": [{"delta": {}, "finish_reason": reason}]}),
        ];
        let ((chunks, settlement), _) = ask(vec![sse(&events)], request()).await;
        assert_eq!(settlement.takes_tools, Some(true), "{reason}");
        assert_eq!(chunks.last(), Some(&Chunk::Done(StopReason::ToolUse)));
    }

    // Nobody knows how much it can read. What it has read is the user's guess
    // no more than Goober's, so it is half as much at most, and a round that was
    // too much is left out again.
    assert_eq!(Room::new(None).text, TEXT_PER_REPLY / 2);
    let full = r#"{"error":{"message":"x","code":"context_length_exceeded"}}"#;
    let asked = Asked::scripted("", &[FILE]).expect("a call");
    let round = asked.answered(vec![Answer::new("Beans. ".repeat(1_000))]);
    let answers = vec![Http::status(400, "", full), beans(id)];
    let stub = Stub::start(answers).await;
    let proxy = provider(id, &stub);
    let day = Ledger::default();
    let (chunks, settlement) = go(&*proxy, request().after(round), &day).await;
    assert_eq!(chunks, [Chunk::Error(ProviderError::ContextFull)]);
    assert!(!settlement.billed);
    let (chunks, _) = go(&*proxy, request().last(), &day).await;
    assert_eq!(text_of(&chunks), "Beans.");
    assert_eq!(stub.seen()[1].json()["tool_choice"], "none");
}

/// Sends it to a proxy with marks, for a model that costs $4 and $20.
async fn go_marked(
    stub: &Stub,
    request: ProviderRequest,
    prices: &Prices,
) -> (Vec<Chunk>, Settlement) {
    let (key, day) = (key(), Ledger::default());
    let terms = Terms {
        prices,
        limits: &OFF,
        day: &day,
        burst: None,
        known: None,
        approval: None,
    };
    let proxy = LiteLlm::stub(stub.address);
    let call = Call::admit(&proxy, request, terms).expect("no limits");
    let set_aside = call.reserve();
    let call = call.marking();
    assert_eq!(
        call.reserve(),
        set_aside,
        "for a prompt that nobody has cached"
    );
    let (chunks, settlement) = read(call.start(&key)).await;
    assert!(settlement.cost <= set_aside);
    assert_eq!(day.spent(), settlement.cost.unwrap_or_default());
    (chunks, settlement)
}

fn priced(cache_read: Option<&str>, cache_write: Option<&str>) -> Prices {
    let rate = |dollars: &str| Rate::parse(dollars).expect("a rate");
    let id = ProviderId::LiteLlm;
    let (read, write) = (cache_read.map(rate), cache_write.map(rate));
    let rates = Rates::entered(id, rate("4"), rate("20"), read, write);
    let mut prices = Prices::built_in();
    prices.set(id, "a-model", rates);
    prices
}

/// Marks that are refused go first, because nobody misses them.
#[tokio::test]
async fn marks_refused_are_free() {
    let id = ProviderId::LiteLlm;
    let prices = priced(None, None);
    let has_marks = |body: &Value| body.to_string().contains("cache_control");
    let has_tools = |body: &Value| body.get("tools").is_some();
    let asked = Asked::scripted("", &[FILE]).expect("a call");
    let round = asked.answered(vec![Answer::new("Runner beans.")]);
    let first = question("Which beans?", "a-model");
    let refuse = |status| Http::status(status, "", "{}");
    let late = json!({"error": {"message": "x", "type": "None", "code": "422"}});
    // The answers of the proxy, and for each request if it had marks and tools.
    for (request, answers, sent, refused_marks, takes_tools) in [
        (
            first.clone(),
            vec![beans(id)],
            vec![(true, true)],
            false,
            None,
        ),
        (
            first.clone(),
            vec![refuse(400), beans(id)],
            vec![(true, true), (false, true)],
            true,
            None,
        ),
        (
            first.clone(),
            vec![refuse(422), beans(id)],
            vec![(true, true), (false, true)],
            true,
            None,
        ),
        (
            first.clone(),
            vec![sse(&[late]), beans(id)],
            vec![(true, true), (false, true)],
            true,
            None,
        ),
        // Also in the middle of a reply.
        (
            first.clone().after(round),
            vec![refuse(400), beans(id)],
            vec![(true, true), (false, true)],
            true,
            None,
        ),
        // It was the tools. So nothing is known about the marks.
        (
            first.clone(),
            vec![refuse(400), refuse(400), beans(id)],
            vec![(true, true), (false, true), (false, false)],
            false,
            Some(false),
        ),
    ] {
        let stub = Stub::start(answers).await;
        let (chunks, settlement) = go_marked(&stub, request, &prices).await;
        assert_eq!(text_of(&chunks), "Beans.");
        let seen = stub.seen().iter().map(|it| it.json()).collect::<Vec<_>>();
        let had: Vec<_> = seen
            .iter()
            .map(|it| (has_marks(it), has_tools(it)))
            .collect();
        assert_eq!(had, sent);
        assert_eq!(settlement.refused_marks, refused_marks);
        assert_eq!(settlement.takes_tools, takes_tools);
        // One request is paid for: 100 tokens in and 10 out.
        assert_eq!(settlement.cost, Some(MicroUsd::new(100 * 4 + 10 * 20)));
    }

    // Everything is refused, so it was something else. One error, and nothing is
    // learned.
    let stub = Stub::start(vec![refuse(400)]).await;
    let (chunks, settlement) = go_marked(&stub, first.clone(), &prices).await;
    assert_eq!(
        chunks,
        [Chunk::Error(ProviderError::Rejected { status: 400 })]
    );
    assert_eq!((stub.count(), settlement.refused_marks), (3, false));
    assert_eq!(settlement.cost, Some(MicroUsd::ZERO));
    // And no other error is a reason to leave them out.
    for status in [401, 429, 500] {
        let stub = Stub::start(vec![refuse(status)]).await;
        let (_, settlement) = go_marked(&stub, first.clone(), &prices).await;
        assert!(!settlement.refused_marks);
        assert!(
            stub.seen().iter().all(|it| has_marks(&it.json())),
            "{status}"
        );
    }
}

/// What it costs goes by what the proxy has counted.
#[tokio::test]
async fn marks_and_what_they_cost() {
    let counted = |usage: Value| {
        sse(&[
            json!({"choices": [{"delta": {"content": "Beans."}, "finish_reason": "stop"}]}),
            json!({"choices": [], "usage": usage}),
        ])
    };
    // 100 tokens, of which 60 are read from the cache and 30 written to it.
    let some = json!({"prompt_tokens": 100, "completion_tokens": 10,
        "prompt_tokens_details": {"cached_tokens": 60}, "cache_creation_input_tokens": 30});
    let none = json!({"prompt_tokens": 100, "completion_tokens": 10});
    let own = priced(Some("1"), Some("6"));
    for (prices, usage, millionths) in [
        // A tenth of the input for reading, and a quarter more for writing.
        (
            priced(None, None),
            &some,
            10 * 40 + 60 * 4 + 30 * 50 + 10 * 200,
        ),
        // The proxy has dropped them without a word: nothing looks saved.
        (priced(None, None), &none, 100 * 40 + 10 * 200),
        // What the user has entered goes first.
        (own, &some, 10 * 40 + 60 * 10 + 30 * 60 + 10 * 200),
    ] {
        let stub = Stub::start(vec![counted(usage.clone())]).await;
        let request = question("Which beans?", "a-model");
        let (_, settlement) = go_marked(&stub, request, &prices).await;
        assert_eq!(settlement.basis, CostBasis::Measured);
        assert_eq!(settlement.cost, Some(MicroUsd::new(millionths / 10)));
    }

    // Without marks nobody knows whose model it is, so nothing is taken to be cheap.
    let stub = Stub::start(vec![counted(some)]).await;
    let (key, day) = (key(), Ledger::default());
    let prices = priced(None, None);
    let terms = Terms {
        prices: &prices,
        limits: &OFF,
        day: &day,
        burst: None,
        known: None,
        approval: None,
    };
    let proxy = LiteLlm::stub(stub.address);
    let call = Call::admit(&proxy, question("Which beans?", "a-model"), terms);
    let (_, settlement) = read(call.expect("no limits").start(&key)).await;
    let cost = 10 * 4 + 60 * 4 + 30 * 8 + 10 * 20;
    assert_eq!(settlement.cost, Some(MicroUsd::new(cost)));
}

/// Some models refuse a conversation with tools in which their earlier thinking
/// is missing. Goober keeps no thinking, so from the second message on they have
/// to do without tools. They do, and the user gets an answer.
#[tokio::test]
async fn models_that_want_their_thinking_back() {
    fn strict(body: &Value) -> Http {
        let messages = body["messages"].as_array().expect("messages");
        let forgets = messages.iter().any(|message| {
            message["role"] == "assistant" && message.get("reasoning_content").is_none()
        });
        let answered = messages.iter().any(|message| message["role"] == "tool");
        if body.get("tools").is_some() && forgets {
            let words = "The `reasoning_content` in the thinking mode must be passed back.";
            return Http::status(400, "", &json!({"error": {"message": words}}).to_string());
        }
        if body.get("tools").is_none() || answered {
            return beans(ProviderId::LiteLlm);
        }
        sse(&[
            json!({"choices": [{"delta": {"reasoning_content": "Let me look."}}]}),
            json!({"choices": [{"delta": {"tool_calls": [{"index": 0, "id": "call_1",
                "function": {"name": "read_file", "arguments": FILE.1}}]}}]}),
            json!({"choices": [{"delta": {}, "finish_reason": "tool_calls"}]}),
        ])
    }
    let stub = Stub::start(vec![Http::Depends(strict)]).await;
    let proxy = LiteLlm::stub(stub.address);
    let day = Ledger::default();
    let mut entries = vec![says(user(), "Which beans?")];
    let request = |entries: &[_], support| {
        let request = render(&viewer("ana"), entries).request("a-model");
        request.offering(ToolSet::files(), support)
    };

    let first = request(&entries, Support::Unknown);
    let (chunks, settlement) = go(&proxy, first.clone(), &day).await;
    assert_eq!(settlement.takes_tools, Some(true));
    let [.., Chunk::Asks(asked), Chunk::Done(_)] = &chunks[..] else {
        panic!("it asks: {chunks:?}")
    };
    let round = asked.clone().answered(vec![Answer::new("Runner beans.")]);
    let (chunks, _) = go(&proxy, first.after(round), &day).await;
    assert_eq!(text_of(&chunks), "Beans.", "its thinking went back");
    entries.push(says(agent("ana"), "Beans."));
    entries.push(says(user(), "Why?"));

    // It has used them, so it is known that it can.
    let known = Support::of(Some(true), Support::Unknown, None);
    let (chunks, settlement) = go(&proxy, request(&entries, known), &day).await;
    assert_eq!(text_of(&chunks), "Beans.");
    assert_eq!(chunks.last(), Some(&Chunk::Done(StopReason::EndTurn)));
    assert_eq!(settlement.takes_tools, Some(false), "and now that it can't");
    let known = Support::of(settlement.takes_tools, Support::Unknown, None);
    let before = stub.count();
    let (chunks, _) = go(&proxy, request(&entries, known), &day).await;
    assert_eq!(text_of(&chunks), "Beans.");
    assert_eq!(stub.count(), before + 1, "it is not tried each time");
}

/// How the agent behaves in a reply, and how the provider counts.
struct Habits {
    calls: usize,
    /// How much of what a call may bring it brings.
    percent: usize,
    /// Tokens of what it writes in each round.
    writes: u64,
    /// How many bytes a token has.
    per_token: u64,
    /// The conversation is in the provider's cache already.
    warm: bool,
}

struct Bill {
    /// Spent when the user was asked, and what they were shown.
    asked: Vec<(MicroUsd, MicroUsd)>,
    /// What was set aside for all requests together.
    reserved: u64,
    requests: usize,
    ceiling: MicroUsd,
    spent: MicroUsd,
}

/// One reply from the first request to the last, the way a caller goes through
/// it. The user says yes to the rest of it whenever they are asked.
async fn reply(model: &str, prompt: u64, limits: &Limits, habits: &Habits) -> Bill {
    let provider = FakeProvider::new();
    let id = ChatProvider::id(&provider);
    let (day, burst, key) = (Ledger::default(), Ledger::default(), key());
    // As long as the provider said the last time.
    let text = "Beans. ".repeat(usize::try_from(prompt / 2).expect("small"));
    let mut request = question(&text, model);
    let counted = prompt - 100;
    let mut known = Some(KnownPrefix::new(&request, counted));
    let mut room = Room::new(prices().model(id, model).context);
    let ceiling = reply_ceiling(id, &request, prices(), known.as_ref(), room);
    let mut bill = Bill {
        asked: Vec::new(),
        reserved: 0,
        requests: 0,
        ceiling: ceiling.expect("priced"),
        spent: MicroUsd::ZERO,
    };
    let (mut tokens, mut cached) = (prompt, if habits.warm { counted } else { 0 });
    let mut approval = None;
    loop {
        let usage = Usage {
            input_tokens: Some(0),
            cache_read_tokens: Some(cached),
            cache_write_tokens: Some(tokens - cached),
            output_tokens: Some(habits.writes),
            regional: false,
        };
        let calls = vec![FILE; habits.calls];
        let asked = Asked::scripted("Let me look.", &calls).expect("calls");
        let is_last = request.is_last();
        // Nothing before the last request is found by it.
        let usage = Usage {
            input_tokens: Some(if is_last { tokens } else { 0 }),
            cache_read_tokens: usage.cache_read_tokens.filter(|_| !is_last).or(Some(0)),
            cache_write_tokens: usage.cache_write_tokens.filter(|_| !is_last).or(Some(0)),
            ..usage
        };
        provider.chunks(if is_last {
            vec![
                Chunk::Text("Beans.".to_owned()),
                Chunk::Usage(usage),
                Chunk::Done(StopReason::EndTurn),
            ]
        } else {
            vec![
                Chunk::Usage(usage),
                Chunk::Asks(asked),
                Chunk::Done(StopReason::ToolUse),
            ]
        });
        let call = loop {
            let terms = Terms {
                prices: prices(),
                limits,
                day: &day,
                burst: Some(&burst),
                known: known.as_ref(),
                approval: approval.take(),
            };
            match Call::admit(&provider, request.clone(), terms) {
                Ok(call) => break call,
                Err(Refusal::Ask(ask)) => {
                    let rest = reply_ceiling(id, &request, prices(), known.as_ref(), room);
                    let shown = Ask::up_to(&ask, rest.expect("priced"));
                    bill.asked.push((ask.spent, shown));
                    approval = Some(ask.approve_rest(shown));
                }
                Err(other) => panic!("{other}"),
            }
        };
        bill.reserved += call.reserve().expect("priced").get();
        bill.requests += 1;
        let (chunks, settlement) = read(call.start(&key)).await;
        assert_eq!(settlement.basis, CostBasis::Measured);
        approval = settlement.approval;
        if is_last {
            break;
        }
        known = settlement.known;
        let Some(Chunk::Asks(asked)) = chunks.get(1) else {
            panic!("it asks: {chunks:?}")
        };
        let Some(each) = room.per_call(asked) else {
            panic!("there was room")
        };
        let brings = Answer::new("a".repeat(each * habits.percent / 100));
        let round = asked.clone().answered(vec![brings; habits.calls]);
        let left = room.after(&round).expect("it fits");
        cached = tokens;
        let bytes = round.answers() + 200;
        tokens += habits.writes + bytes.div_ceil(habits.per_token);
        request = request.after(round);
        room = left;
        // The same calls once more would be too much.
        let next = Asked::scripted("", &calls).expect("calls");
        if room.per_call(&next).is_none() {
            request = request.last();
        }
    }
    bill.spent = burst.spent();
    bill
}

/// With a limit of two dollars and a long conversation the user is asked once,
/// and what they were shown is never passed.
#[tokio::test]
async fn one_question_per_reply() {
    let limits = Limits {
        burst_ask: Limit::Amount(MicroUsd::new(2_000_000)),
        ..OFF
    };
    for (calls, percent) in [(1, 25), (1, 100), (2, 50), (3, 70), (4, 100)] {
        for (warm, questions) in [(false, 1), (true, 0)] {
            let habits = Habits {
                calls,
                percent,
                writes: 500,
                per_token: 4,
                warm,
            };
            let bill = reply("claude-opus-5-6", 150_000, &limits, &habits).await;
            let what = format!("{calls} calls, {percent} %, warm: {warm}");
            println!(
                "{what}: {} requests for {}, asked {:?}, at most {}",
                bill.requests, bill.spent, bill.asked, bill.ceiling
            );
            assert!(bill.asked.len() <= 1, "{what}: {:?}", bill.asked);
            assert!(bill.asked.len() >= questions, "{what}");
            if let Some((spent, shown)) = bill.asked.first() {
                assert!(bill.spent <= spent.plus(*shown), "{what}");
                assert!(*shown < MicroUsd::new(4_000_000), "{what}: {shown}");
            }
        }
    }
}

/// The price of a reply that is shown is one that no reply can pass: what is set
/// aside for its requests is together never more, whatever the agent does.
#[tokio::test]
async fn reply_price_covers_all_rounds() {
    let mut numbers = Numbers(7);
    for prompt in [30_000, 150_000] {
        for model in ["claude-opus-5-6", "claude-haiku-5-5", "claude-haiku-4-5"] {
            for at in 0..12 {
                let habits = Habits {
                    calls: 1 + at % 4,
                    percent: [100, 100, 1 + numbers.below(100)][at % 3],
                    // As much as it may, in some of them.
                    writes: [4_096, 10, 1 + numbers.next() % 4_096][at % 3],
                    // One byte for each token is the most there can be.
                    per_token: [1, 4, 2][at % 3],
                    warm: at % 2 == 0,
                };
                // Haiku 4.5 has no room for that much.
                if prompt == 150_000 && model == "claude-haiku-4-5" {
                    continue;
                }
                let bill = reply(model, prompt, &OFF, &habits).await;
                let ceiling = bill.ceiling.get();
                assert!(bill.reserved <= ceiling, "{model}, {prompt}, {at}");
                assert!(bill.spent.get() <= bill.reserved);
                assert!(bill.requests >= 2);
            }
        }
    }
}

/// What the provider counted is worth something for the request that goes on from
/// there, and for no other.
#[tokio::test]
async fn what_a_round_teaches() {
    let provider = FakeProvider::new();
    let request = question("Which beans?", "a-model");
    let usage = |output| Usage {
        input_tokens: Some(700),
        cache_read_tokens: Some(0),
        cache_write_tokens: Some(0),
        output_tokens: Some(output),
        regional: false,
    };
    let ask = |thought| {
        let asked = Asked::scripted("", &[FILE]).expect("a call");
        provider.chunks(vec![
            Chunk::Usage(usage(thought)),
            Chunk::Asks(asked),
            Chunk::Done(StopReason::ToolUse),
        ]);
    };
    let day = Ledger::default();
    let mut most = Vec::new();
    for thought in [40, 3_000] {
        ask(thought);
        let (chunks, settlement) = go(&provider, request.clone(), &day).await;
        let Some(Chunk::Asks(asked)) = chunks.get(1) else {
            panic!("it asks: {chunks:?}")
        };
        let known = settlement.known.expect("counted");
        let round = asked.clone().answered(vec![Answer::new("Beans.")]);
        let next = request.clone().after(round);
        assert!(known.begins(&next) && known.begins(&next.clone().last()));
        // With other tools it is another prompt.
        let plain = render(&viewer("ana"), &[says(user(), "Which beans?")]);
        assert!(!known.begins(&plain.request("a-model")));
        most.push(estimate(&next, Some(&known)).at_most);
    }
    // It wrote two words, and thought a lot that nobody was shown. All of that is
    // read again.
    assert!(most[0] > 740);
    assert_eq!(most[1] - most[0], 3_000 - 40);

    // The last request ends with a sentence that no other one has.
    provider.chunks(vec![
        Chunk::Text("Beans.".to_owned()),
        Chunk::Usage(usage(3)),
        Chunk::Done(StopReason::EndTurn),
    ]);
    let (_, settlement) = go(&provider, request.last(), &day).await;
    assert_eq!((settlement.billed, settlement.known), (true, None));
}

/// The parts of a ceiling, by hand.
#[test]
fn a_ceiling_adds_up() {
    let id = ProviderId::Anthropic;
    let request = question("Which beans?", "claude-opus-5-6");
    let of = |request: &ProviderRequest, room| {
        reply_ceiling(id, request, prices(), None, room).expect("priced")
    };
    let one = quote(id, &request, prices(), None).reserve.expect("priced");
    let room = |rounds, text| Room { rounds, text };
    // The one with calls that nobody may answer is still one.
    let last = request.clone().last();
    let end = quote(id, &last, prices(), None).reserve.expect("priced");
    assert_eq!(of(&last, room(10, 1_000)), end);
    assert_eq!(of(&request, room(0, 1_000)), end);
    let two = of(&request, room(1, 0));
    assert!(two > one.plus(end));
    // Text that comes in the first round is read again in each later one, at
    // the dearest rate: 8 dollars for a million, and a tenth more.
    let bytes = TEXT_PER_CALL as u64;
    let more = |rounds| {
        let with = of(&request, room(rounds, TEXT_PER_CALL)).get();
        with - of(&request, room(rounds, 0)).get()
    };
    assert!(more(1).abs_diff(bytes * 88 / 10) <= 2);
    assert!(more(3).abs_diff(3 * bytes * 88 / 10) <= 4);
    // Without tools there are no rounds.
    let plain = render(&viewer("ana"), &[says(user(), "Which beans?")]);
    let plain = plain.request("claude-opus-5-6");
    let alone = quote(id, &plain, prices(), None).reserve.expect("priced");
    assert_eq!(of(&plain, Room::new(None)), alone);
    let unpriced = question("Which beans?", "a-model");
    let none = reply_ceiling(id, &unpriced, prices(), None, Room::new(None));
    assert_eq!(none, None);
}
