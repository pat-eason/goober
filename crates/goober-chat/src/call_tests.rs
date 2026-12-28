use super::*;
use crate::context::render;
use crate::money::Rate;
use crate::prices::Rates;
use crate::provider::{Answer, Anthropic, FakeProvider, ProviderId, StopReason, Stub};
use crate::spend::{AskReason, Limit, PlanLimits};
use crate::testing::{says, user, viewer};

const MODEL: &str = "a-model";

fn rate(dollars: &str) -> Rate {
    Rate::parse(dollars).expect("a price")
}

/// The books of one burst on one day, and a key that is never looked at.
struct Books {
    prices: Prices,
    day: Ledger,
    burst: Ledger,
    key: Secret,
}

impl Books {
    /// One dollar for a million tokens of input, two to cache them, five for
    /// the same of output.
    fn new() -> Self {
        Self::of(ProviderId::Anthropic)
    }

    fn of(id: ProviderId) -> Self {
        let mut books = Self::unpriced();
        books.prices.set(
            id,
            MODEL,
            Rates {
                input: rate("1"),
                cache_read: rate("0.10"),
                cache_write: rate("2"),
                output: rate("5"),
            },
        );
        books
    }

    fn unpriced() -> Self {
        Self {
            prices: Prices::built_in(),
            day: Ledger::default(),
            burst: Ledger::default(),
            key: Secret::new("not a real key".to_owned()),
        }
    }

    fn terms<'a>(&'a self, limits: &'a Limits) -> Terms<'a> {
        Terms {
            prices: &self.prices,
            limits,
            day: &self.day,
            burst: Some(&self.burst),
            known: None,
            approval: None,
        }
    }

    fn admit<'a>(
        &'a self,
        provider: &'a dyn ChatProvider,
        limits: &Limits,
    ) -> Result<Call<'a>, Refusal> {
        Call::admit(provider, request(), self.terms(limits))
    }

    /// Admits a request, sends it and reads the whole reply.
    async fn go(
        &self,
        provider: &dyn ChatProvider,
        limits: &Limits,
    ) -> Result<(Vec<Chunk>, Settlement), Refusal> {
        Ok(read(self.admit(provider, limits)?.start(&self.key)).await)
    }
}

async fn read(mut reply: Reply<'_>) -> (Vec<Chunk>, Settlement) {
    let mut chunks = Vec::new();
    while let Some(chunk) = reply.next().await {
        chunks.push(chunk);
    }
    (chunks, reply.finish())
}

fn request() -> ProviderRequest {
    render(&viewer("ana"), &[says(user(), "Hello.")]).request(MODEL)
}

fn limits(burst_ask: Limit, daily_stop: Limit) -> Limits {
    Limits {
        burst_ask,
        daily_stop,
        plan: PlanLimits::UNSET,
    }
}

/// Only for a plan. Nobody was asked for dollars.
fn plan_limits(burst_ask: Limit<u64>, daily_stop: Limit<u64>) -> Limits {
    Limits {
        plan: PlanLimits {
            burst_ask,
            daily_stop,
        },
        ..limits(Limit::Unset, Limit::Unset)
    }
}

fn amount(micro: u64) -> Limit {
    Limit::Amount(MicroUsd::new(micro))
}

const OFF: Limits = Limits {
    burst_ask: Limit::Off,
    daily_stop: Limit::Off,
    plan: PlanLimits::UNSET,
};

fn fake(replies: usize) -> FakeProvider {
    let provider = FakeProvider::new();
    for _ in 0..replies {
        provider.reply("Hello.");
    }
    provider
}

/// What [`FakeProvider::USAGE`] costs: 100 in and 10 out.
const COST: u64 = 100 + 50;

/// What is set aside for [`request`].
fn reserve() -> u64 {
    let books = Books::new();
    let provider = fake(0);
    let call = books.admit(&provider, &OFF).expect("no limits");
    call.reserve().expect("priced").get()
}

#[tokio::test]
async fn burst_reserve() {
    // Every input token as if written to the cache, and a reply of full length.
    let books = Books::new();
    let long = "bean".repeat(10_000);
    let request = render(&viewer("ana"), &[says(user(), &long)]).request(MODEL);
    let provider = fake(0);
    let call = Call::admit(&provider, request, books.terms(&OFF)).expect("no limits");
    assert!(call.reserve().expect("priced").get() >= 40_000 * 2 + 4096 * 5);

    // A real request over the wire, counted by the server.
    let reply = concat!(
        r#"data: {"type":"message_start","message":{"usage":{"input_tokens":100}}}"#,
        "\n\n",
        r#"data: {"type":"message_delta","delta":{"stop_reason":"end_turn"},"usage":{"output_tokens":10}}"#,
        "\n\ndata: {\"type\":\"message_stop\"}\n\n"
    );
    let stub = Stub::start(vec![Answer::events(reply)]).await;
    let provider = Anthropic::stub(stub.address);
    let books = Books::new();
    let reserve = reserve();
    // Room for one, and for what the first one really costs, less one millionth.
    let tight = limits(amount(reserve + COST - 1), Limit::Off);
    let (_, settlement) = books.go(&provider, &tight).await.expect("fits");
    assert_eq!(settlement.cost, Some(MicroUsd::new(COST)));
    assert_eq!(stub.count(), 1);

    let refusal = books.go(&provider, &tight).await.expect_err("over");
    let Refusal::Ask(ask) = refusal else {
        panic!("{refusal:?}")
    };
    assert_eq!(ask.reason, AskReason::Limit);
    assert_eq!(ask.reserve, MicroUsd::new(reserve), "the amount to show");
    assert_eq!(ask.spent, MicroUsd::new(COST));
    assert_eq!(stub.count(), 1, "nothing was sent");

    // With the user's yes it goes out, and the next one is asked about again.
    let terms = Terms {
        approval: Some(ask.approve()),
        ..books.terms(&tight)
    };
    let call = Call::admit(&provider, self::request(), terms).expect("approved");
    read(call.start(&books.key)).await;
    assert_eq!(stub.count(), 2);
    assert!(matches!(
        books.go(&provider, &tight).await,
        Err(Refusal::Ask(_))
    ));
    assert_eq!(stub.count(), 2);
}

#[tokio::test]
async fn overrun_bounded() {
    let reserve = reserve();
    let books = Books::new();
    let provider = FakeProvider::new();
    // The prompt had far more tokens than it has bytes.
    provider.chunks(vec![
        Chunk::Usage(Usage {
            input_tokens: Some(reserve * 2),
            ..FakeProvider::USAGE
        }),
        Chunk::Done(StopReason::EndTurn),
    ]);
    provider.reply("Hello.");
    provider.reply("Hello.");
    // So high that the limit itself is not the reason.
    let wide = limits(amount(1_000_000_000), amount(1_000_000_000));
    let (_, settlement) = books.go(&provider, &wide).await.expect("fits");
    let cost = settlement.cost.expect("priced");
    assert!(cost.get() > reserve);
    assert_eq!(books.burst.spent(), cost, "all of it counts");
    assert_eq!(books.day.spent(), cost);

    let Err(Refusal::Ask(ask)) = books.go(&provider, &wide).await else {
        panic!("asks")
    };
    assert_eq!(ask.reason, AskReason::Overrun);
    assert_eq!(provider.requests().len(), 1, "nothing was sent");
    // Still so until somebody answers.
    assert!(books.go(&provider, &wide).await.is_err());

    let terms = Terms {
        approval: Some(ask.approve()),
        ..books.terms(&wide)
    };
    let call = Call::admit(&provider, request(), terms).expect("approved");
    read(call.start(&books.key)).await;
    // That one kept to what was expected, so the burst goes on.
    books.go(&provider, &wide).await.expect("fits");
    assert_eq!(provider.requests().len(), 3);
}

#[tokio::test]
async fn limit_change_applies() {
    let reserve = reserve();
    let books = Books::new();
    let provider = fake(3);
    let high = limits(amount(10 * reserve), Limit::Off);
    let low = limits(amount(reserve), Limit::Off);
    books.go(&provider, &high).await.expect("fits");
    assert!(matches!(
        books.go(&provider, &low).await,
        Err(Refusal::Ask(_))
    ));
    assert_eq!(provider.requests().len(), 1);
    books.go(&provider, &high).await.expect("fits again");
    assert_eq!(provider.requests().len(), 2);
}

#[tokio::test]
async fn limit_off() {
    let reserve = reserve();
    let books = Books::new();
    let provider = fake(3);
    let both = limits(amount(reserve), amount(reserve));
    books.go(&provider, &both).await.expect("fits exactly");
    // Over both now.
    assert!(matches!(
        books.go(&provider, &both).await,
        Err(Refusal::DailyStop { .. })
    ));
    assert!(matches!(
        books
            .go(&provider, &limits(amount(reserve), Limit::Off))
            .await,
        Err(Refusal::Ask(_))
    ));
    assert!(matches!(
        books
            .go(&provider, &limits(Limit::Off, amount(reserve)))
            .await,
        Err(Refusal::DailyStop { .. })
    ));
    assert_eq!(provider.requests().len(), 1);
    books.go(&provider, &OFF).await.expect("nothing asks");
    books.go(&provider, &OFF).await.expect("nothing stops");
    assert_eq!(provider.requests().len(), 3);
    assert_eq!(books.day.spent(), MicroUsd::new(3 * COST));
}

#[tokio::test]
async fn limits_not_set() {
    let books = Books::new();
    let provider = fake(1);
    let some = amount(u64::MAX);
    for limits in [
        limits(Limit::Unset, Limit::Unset),
        limits(Limit::Unset, some),
        limits(some, Limit::Unset),
        limits(Limit::Unset, Limit::Off),
        limits(Limit::Off, Limit::Unset),
    ] {
        let refusal = books.go(&provider, &limits).await.expect_err("not set");
        assert_eq!(refusal, Refusal::LimitsNotSet);
    }
    assert!(provider.requests().is_empty());
    // A limit of nothing is a limit.
    let refusal = books
        .go(&provider, &limits(Limit::Off, amount(0)))
        .await
        .expect_err("over");
    assert!(matches!(refusal, Refusal::DailyStop { .. }));
    assert!(provider.requests().is_empty());
}

#[tokio::test]
async fn unpriced_model() {
    let mut books = Books::unpriced();
    let provider = fake(2);
    let some = amount(1_000_000_000);
    for limits in [
        limits(some, some),
        limits(some, Limit::Off),
        limits(Limit::Off, some),
    ] {
        let refusal = books.go(&provider, &limits).await.expect_err("no price");
        assert_eq!(refusal, Refusal::PriceUnknown);
        assert_eq!(refusal.code(), "price_unknown");
    }
    assert!(provider.requests().is_empty());

    let (_, settlement) = books.go(&provider, &OFF).await.expect("no limits");
    assert!(settlement.billed);
    assert_eq!(settlement.cost, None);
    assert_eq!(settlement.basis.as_str(), "unknown");
    assert_eq!(settlement.usage, FakeProvider::USAGE);

    let rates = Rates::entered(ProviderId::Anthropic, rate("1"), rate("5"), None, None);
    books.prices.set(ProviderId::Anthropic, MODEL, rates);
    // What this burst spent before cannot be known any more.
    let Err(Refusal::Ask(ask)) = books.go(&provider, &limits(some, some)).await else {
        panic!("asks")
    };
    assert_eq!(ask.reason, AskReason::Unpriced);
    books.burst = Ledger::default();
    let (_, settlement) = books
        .go(&provider, &limits(some, some))
        .await
        .expect("priced");
    assert_eq!(settlement.cost, Some(MicroUsd::new(COST)));
    assert_eq!(settlement.basis, CostBasis::Measured);
}

#[tokio::test]
async fn context_limits() {
    let books = Books::new();
    let provider = fake(1);
    let (model, window) = books
        .prices
        .models()
        .find_map(|(id, name, model)| {
            let window = model.context.filter(|window| *window <= 200_000)?;
            (id == ProviderId::Anthropic).then(|| (name.to_owned(), window))
        })
        .expect("a small model");
    let admit = |tokens: u64, known: bool| {
        let base = request().model;
        assert_eq!(base, MODEL);
        let short = render(&viewer("ana"), &[says(user(), "Hello.")]).request(&model);
        let known = known.then(|| KnownPrefix::new(&short, tokens));
        let request = if known.is_some() {
            short
        } else {
            let text = "bean".repeat(usize::try_from(tokens * 3 / 4).expect("small"));
            render(&viewer("ana"), &[says(user(), &text)]).request(&model)
        };
        let terms = Terms {
            known: known.as_ref(),
            ..books.terms(&OFF)
        };
        Call::admit(&provider, request, terms).map(|call| call.context())
    };
    for known in [true, false] {
        // A few more tokens come from the system prompt.
        let spare = if known { 0 } else { 1_000 };
        let fine = admit(window * 80 / 100 - 1 - spare, known).expect("fits");
        assert!(!fine.nearly_full(), "{fine:?}");
        let warned = admit(window * 80 / 100, known).expect("fits");
        assert!(warned.nearly_full(), "{warned:?}");
        admit(window - spare, known).expect("just fits");
        let refusal = admit(window + 1, known).expect_err("too long");
        assert!(matches!(refusal, Refusal::ContextFull { .. }));
        assert_eq!(refusal.code(), "context_full");
    }
    assert!(provider.requests().is_empty());
    assert_eq!(books.day.reserved(), MicroUsd::ZERO);

    // What the provider finds too long has the same name.
    provider.requests();
    let provider = FakeProvider::new();
    provider.refuse(ProviderError::ContextFull);
    let (chunks, settlement) = books.go(&provider, &OFF).await.expect("sent");
    assert_eq!(chunks, [Chunk::Error(ProviderError::ContextFull)]);
    assert_eq!(ProviderError::ContextFull.code(), "context_full");
    assert!(!settlement.billed);

    // Nothing is said about a model of unknown size.
    let unknown = Books::new()
        .admit(&fake(0), &OFF)
        .map(|call| call.context());
    assert!(!unknown.expect("sent").nearly_full());
}

/// However a reply ends, its cost is in the books, and never as zero for not
/// knowing.
#[tokio::test]
async fn broken_replies_are_paid_for() {
    paid_for_by(ProviderId::Anthropic, reserve()).await;
    let books = Books::of(ProviderId::LiteLlm);
    let proxy = FakeProvider::passing_for(ProviderId::LiteLlm);
    let reserve = books.admit(&proxy, &OFF).expect("no limits").reserve();
    paid_for_by(ProviderId::LiteLlm, reserve.expect("priced").get()).await;
}

/// What a proxy reports is only believed if the request can have used it.
#[tokio::test]
async fn provider_hostile_answer_about_tokens() {
    let huge = 1_000_000_000_000_000_000;
    let usage = |prompt, reply| Usage {
        input_tokens: Some(prompt),
        output_tokens: Some(reply),
        ..FakeProvider::USAGE
    };
    let most = estimate(&request(), None).at_most;
    for (id, usage, believed) in [
        (ProviderId::LiteLlm, usage(100, 10), true),
        (ProviderId::LiteLlm, usage(most, 4096), true),
        (ProviderId::LiteLlm, usage(most + 1, 10), false),
        (ProviderId::LiteLlm, usage(100, 4097), false),
        (ProviderId::LiteLlm, usage(huge, huge), false),
        (ProviderId::LiteLlm, usage(u64::MAX, u64::MAX), false),
        // A company is believed, and the next request is asked about.
        (ProviderId::Anthropic, usage(most + 1, 10), true),
    ] {
        let books = Books::of(id);
        let provider = FakeProvider::passing_for(id);
        provider.chunks(vec![Chunk::Usage(usage), Chunk::Done(StopReason::EndTurn)]);
        let call = books.admit(&provider, &OFF).expect("sent");
        let reserve = call.reserve().expect("priced");
        let (_, settlement) = read(call.start(&books.key)).await;
        if believed {
            assert_eq!(settlement.basis, CostBasis::Measured, "{usage:?}");
            assert_eq!(settlement.usage, usage);
            assert!(settlement.known.is_some());
        } else {
            assert_eq!(settlement.basis, CostBasis::Estimated, "{usage:?}");
            assert_eq!(settlement.cost, Some(reserve));
            assert_eq!(settlement.usage, Usage::default());
            assert!(settlement.known.is_none());
        }
        assert_eq!(books.day.spent(), settlement.cost.expect("priced"));
    }

    // Without a price nobody knows what it cost, whatever it says.
    for usage in [usage(0, 0), usage(100, 10), usage(huge, huge)] {
        let books = Books::unpriced();
        let provider = FakeProvider::passing_for(ProviderId::LiteLlm);
        provider.chunks(vec![Chunk::Usage(usage), Chunk::Done(StopReason::EndTurn)]);
        let (_, settlement) = books.go(&provider, &OFF).await.expect("sent");
        assert_eq!(settlement.cost, None);
        assert_eq!(settlement.basis, CostBasis::Unknown);
    }
}

async fn paid_for_by(id: ProviderId, reserve: u64) {
    let seen = Usage {
        output_tokens: None,
        ..FakeProvider::USAGE
    };
    let text = || Chunk::Text("Hel".to_owned());
    let broken = Chunk::Error(ProviderError::Interrupted);
    // The prompt is known, and the reply can have been as long as asked for.
    let known = 100 + 4096 * 5;
    for (chunks, cost) in [
        (vec![Chunk::Usage(seen), text(), broken.clone()], known),
        (vec![text(), broken.clone()], reserve),
        (vec![broken.clone()], reserve),
        // Complete, but without a word about usage, or with one that says
        // nothing was read.
        (vec![text(), Chunk::Done(StopReason::EndTurn)], reserve),
        (
            vec![
                Chunk::Usage(Usage {
                    input_tokens: Some(0),
                    output_tokens: Some(0),
                    ..FakeProvider::USAGE
                }),
                Chunk::Done(StopReason::EndTurn),
            ],
            reserve,
        ),
        // Refused in the middle: not free any more.
        (
            vec![Chunk::Error(ProviderError::Overloaded {
                retry_after: None,
            })],
            reserve,
        ),
    ] {
        let books = Books::of(id);
        let provider = FakeProvider::passing_for(id);
        provider.chunks(chunks.clone());
        let (_, settlement) = books.go(&provider, &OFF).await.expect("sent");
        assert!(settlement.billed);
        assert_eq!(settlement.basis, CostBasis::Estimated, "{chunks:?}");
        assert_eq!(settlement.cost, Some(MicroUsd::new(cost)), "{chunks:?}");
        for ledger in [&books.day, &books.burst] {
            assert_eq!(ledger.spent(), MicroUsd::new(cost));
            assert_eq!(ledger.reserved(), MicroUsd::ZERO);
        }
        assert_eq!(provider.requests().len(), 1, "not sent again");
    }
}

#[tokio::test]
async fn refused_requests_are_free() {
    for (error, free) in [
        (ProviderError::RateLimited { retry_after: None }, true),
        (ProviderError::Auth, true),
        (ProviderError::Unreachable, true),
        (ProviderError::Interrupted, false),
        (ProviderError::TimedOut, false),
        (ProviderError::Server { status: 500 }, false),
    ] {
        let books = Books::new();
        let provider = FakeProvider::new();
        provider.refuse(error);
        let (chunks, settlement) = books.go(&provider, &OFF).await.expect("sent");
        assert_eq!(chunks, [Chunk::Error(error)]);
        assert_eq!(settlement.billed, !free);
        let cost = if free { 0 } else { reserve() };
        assert_eq!(settlement.cost, Some(MicroUsd::new(cost)), "{error}");
        assert_eq!(books.day.spent(), MicroUsd::new(cost));
        assert_eq!(books.day.reserved(), MicroUsd::ZERO);
    }
}

fn plan(replies: usize) -> FakeProvider {
    let provider = FakeProvider::passing_for(ProviderId::ClaudePlan);
    for _ in 0..replies {
        provider.reply("Hello.");
    }
    provider
}

/// Without both of its limits nothing goes to a plan, and those in dollars make
/// no difference. Neither does it help a company to have limits for a plan.
#[tokio::test]
async fn plan_limits_not_set() {
    let books = Books::new();
    let provider = plan(1);
    let some = Limit::Amount(9);
    for limits in [
        OFF,
        plan_limits(Limit::Unset, some),
        plan_limits(some, Limit::Unset),
        plan_limits(Limit::Off, Limit::Unset),
    ] {
        let refusal = books.go(&provider, &limits).await.expect_err("not set");
        assert_eq!(refusal, Refusal::PlanLimitsNotSet);
        assert_eq!(refusal.code(), "plan_limits_not_set");
    }
    assert!(provider.requests().is_empty());

    let only_plan = plan_limits(Limit::Off, Limit::Off);
    books.go(&provider, &only_plan).await.expect("sent");
    assert_eq!(provider.requests().len(), 1);
    let company = fake(1);
    let refusal = books.go(&company, &only_plan).await.expect_err("not set");
    assert_eq!(refusal, Refusal::LimitsNotSet);
    assert!(company.requests().is_empty());
}

/// It has no price, also where the table or the user has one for the model, and
/// what it used is written down all the same.
#[tokio::test]
async fn a_plan_has_no_amount() {
    let books = Books::of(ProviderId::ClaudePlan);
    let provider = plan(1);
    let limits = plan_limits(Limit::Amount(1), Limit::Amount(5));
    let call = books.admit(&provider, &limits).expect("one is left");
    assert_eq!(call.reserve(), None);
    let quoted = quote(ProviderId::ClaudePlan, &request(), &books.prices, None);
    assert_eq!(quoted.reserve, None);
    assert!(quoted.context.tokens > 0);
    let room = Room { rounds: 3, text: 9 };
    let ceiling = reply_ceiling(
        ProviderId::ClaudePlan,
        &request(),
        &books.prices,
        None,
        room,
    );
    assert_eq!(ceiling, None);

    let (_, settlement) = read(call.start(&books.key)).await;
    assert!(settlement.billed);
    assert_eq!(settlement.cost, None);
    assert_eq!(settlement.basis, CostBasis::Plan);
    assert_eq!(settlement.basis.as_str(), "plan");
    assert_eq!(settlement.usage, FakeProvider::USAGE);
    assert!(settlement.known.is_some());
    assert_eq!((books.day.requests(), books.burst.requests()), (1, 1));
    assert_eq!(books.day.spent(), MicroUsd::ZERO);

    let refusal = books.go(&provider, &limits).await.expect_err("used up");
    assert_eq!(refusal.code(), "plan_ask_to_continue");
    let Refusal::PlanAsk(ask) = refusal else {
        panic!("asks")
    };
    ask.approve();
    provider.reply("And more.");
    books.go(&provider, &limits).await.expect("said yes");
    let day = plan_limits(Limit::Off, Limit::Amount(2));
    let refusal = books
        .go(&provider, &day)
        .await
        .expect_err("the day is full");
    assert_eq!(refusal, Refusal::PlanDailyStop { used: 2, limit: 2 });
    assert_eq!(refusal.code(), "plan_daily_stop");
    assert_eq!(provider.requests().len(), 2);
}

/// Somebody who only wants to know hears the same as one who sends, and takes
/// nothing away from them.
#[tokio::test]
async fn a_look_at_the_limits_of_a_plan_counts_nothing() {
    let some = Limit::Amount;
    for (limits, sent) in [
        (plan_limits(Limit::Unset, some(9)), 0),
        (plan_limits(some(0), Limit::Off), 0),
        (plan_limits(some(2), some(9)), 2),
        (plan_limits(some(9), some(2)), 2),
        (plan_limits(some(3), some(3)), 3),
    ] {
        let books = Books::unpriced();
        let provider = plan(4);
        let look = || check_plan(&limits, &books.day, Some(&books.burst));
        for _ in 0..sent {
            assert_eq!((look(), look()), (Ok(()), Ok(())));
            books.go(&provider, &limits).await.expect("sent");
        }
        let refusal = look().expect_err("no more");
        let same = books.go(&provider, &limits).await;
        assert_eq!(same.expect_err("no more"), refusal);
        assert_eq!(books.day.requests(), sent);
        // A yes counts for both.
        if let Refusal::PlanAsk(ask) = refusal {
            ask.approve();
            assert_eq!(look(), Ok(()));
        }
    }
}

/// Only a clear refusal gives a request back. A plan that is used up is one, and
/// it is asked once: whoever asks again gets the same answer until it resets.
#[tokio::test]
async fn a_request_to_a_plan_stays_counted() {
    let resets_at = Some(std::time::SystemTime::UNIX_EPOCH + std::time::Duration::from_secs(9));
    let off = plan_limits(Limit::Off, Limit::Off);
    for (error, counted) in [
        (ProviderError::PlanUsedUp { resets_at }, 0),
        (ProviderError::PlanUsedUp { resets_at: None }, 0),
        (ProviderError::Auth, 0),
        (ProviderError::Interrupted, 1),
        (ProviderError::TimedOut, 1),
    ] {
        let books = Books::unpriced();
        let provider = plan(0);
        provider.refuse(error);
        let (chunks, settlement) = books.go(&provider, &off).await.expect("sent");
        assert_eq!(chunks, [Chunk::Error(error)]);
        assert_eq!(settlement.billed, counted == 1, "{error}");
        assert_eq!(books.day.requests(), counted, "{error}");
        assert_eq!(books.burst.requests(), counted, "{error}");
        assert_eq!(provider.requests().len(), 1, "{error}");
    }

    let books = Books::unpriced();
    let provider = plan(2);
    drop(books.admit(&provider, &off).expect("no limits"));
    assert_eq!(books.day.requests(), 0, "it was never sent");
    let mut reply = books
        .admit(&provider, &off)
        .expect("no limits")
        .start(&books.key);
    assert_eq!(books.day.requests(), 1, "counted before it is sent");
    reply.next().await;
    drop(reply);
    assert_eq!(books.day.requests(), 1, "nobody knows what became of it");
}

#[tokio::test]
async fn a_stopped_reply_is_closed_and_paid_for() {
    let start =
        "data: {\"type\":\"message_start\",\"message\":{\"usage\":{\"input_tokens\":100}}}\n\n";
    let stub = Stub::start(vec![Answer::events_then_hang(start)]).await;
    let provider = Anthropic::stub(stub.address);
    let books = Books::new();

    // Stopped before anything was sent.
    let reply = books.admit(&provider, &OFF).expect("ok").start(&books.key);
    let settlement = reply.finish();
    assert!(!settlement.billed);
    drop(books.admit(&provider, &OFF).expect("ok"));
    assert_eq!(stub.count(), 0);
    assert_eq!(books.day.spent(), MicroUsd::ZERO);
    assert_eq!(books.day.reserved(), MicroUsd::ZERO);

    // Stopped in the middle.
    let mut reply = books.admit(&provider, &OFF).expect("ok").start(&books.key);
    assert!(matches!(reply.next().await, Some(Chunk::Usage(_))));
    assert_eq!(books.day.reserved(), MicroUsd::new(reserve()));
    let settlement = reply.finish();
    stub.closed(1).await;
    assert_eq!(settlement.basis, CostBasis::Estimated);
    let cost = MicroUsd::new(100 + 4096 * 5);
    assert_eq!(settlement.cost, Some(cost));
    assert_eq!(books.day.spent(), cost);

    // Dropped without a word, as when a task panics.
    let mut reply = books.admit(&provider, &OFF).expect("ok").start(&books.key);
    reply.next().await;
    drop(reply);
    stub.closed(2).await;
    assert_eq!(books.day.spent().get(), cost.get() + reserve());
    assert_eq!(books.day.reserved(), MicroUsd::ZERO);
}

#[tokio::test]
async fn a_reply_makes_the_next_estimate_closer() {
    let books = Books::new();
    let provider = fake(1);
    let long = "bean ".repeat(10_000);
    let mut entries = vec![says(user(), &long)];
    let ask = |entries: &[crate::context::Entry], known: Option<&KnownPrefix>| {
        let request = render(&viewer("ana"), entries).request(MODEL);
        let terms = Terms {
            known,
            ..books.terms(&OFF)
        };
        Call::admit(&provider, request, terms).expect("no limits")
    };
    let first = ask(&entries, None);
    let cold = first.reserve().expect("priced");
    let (_, settlement) = read(first.start(&books.key)).await;
    let known = settlement.known.expect("the prompt was counted");
    entries.push(says(crate::testing::agent("ana"), "Hello."));
    entries.push(says(user(), "And?"));
    let warm = ask(&entries, Some(&known)).reserve().expect("priced");
    assert!(warm.get() * 3 < cold.get(), "{warm} after {cold}");
}

/// The app runs each reply in a task of its own.
#[test]
fn replies_can_move_between_threads() {
    fn can<T: Send>() {}
    can::<Reply<'static>>();
    can::<Call<'static>>();
    can::<ChatStream>();
}
