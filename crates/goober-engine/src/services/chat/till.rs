//! The only way to a provider, and the books about it.
//!
//! Nothing outside this module can get hold of a provider, and [`Till::call`]
//! is the one function in here that sends something. So every request, whatever
//! it is for, is held against both limits and counted in the same day.
//! `scripts/check-provider-calls.sh` fails when other code names a provider.
//!
//! What is written down, and when:
//!
//! 1. The request is admitted, which sets its largest possible cost aside in
//!    memory.
//! 2. One transaction stores a row in `usage_event` with that amount as its
//!    cost, beside whatever the request is for, such as the message that is
//!    about to be written. If this fails nothing is sent.
//! 3. The request leaves.
//! 4. One transaction stores how it ended, such as the text of the reply, and
//!    puts the real cost in the row. If the provider refused the request it was
//!    free, and the row goes away.
//!
//! So wherever the engine dies, the rows add up to no less than what may have
//! been spent: before 2 nothing was sent, after 4 the cost is known, and in
//! between the row holds the most it can be. A row that was never settled stays
//! `estimated`. Only a power cut can undo step 2 after step 3, because the
//! database does not wait for the drive at each commit.
//!
//! An agent that looks at files makes one request for each time it does, and
//! each goes through here like any other. What it is for stays in one place
//! ([`Same`](super::reading::access::Same)), and that is checked here because
//! here is where a request gets its address.
//!
//! # Plans
//!
//! What a request costs that a monthly plan pays for nobody can say. So such
//! requests are counted instead, against two limits of their own, and their row
//! has no amount. All the rest is the same: a request is counted before it leaves,
//! whatever it is for, and only one that was clearly refused is taken back. Which of
//! the two it is comes from [`ProviderId::pays`]; nothing here asks which provider
//! it has.
//!
//! That a request was for a plan does not say that the plan has paid. So its row
//! begins as `unknown` and becomes `plan` at its end, if that is known by then.
//! Where the engine dies in between it stays `unknown`. The limits count it either
//! way: they go by the provider of a row, see [`Counted`].
//!
//! With a ChatGPT plan it hardly ever is known, because OpenAI takes a request from
//! the plan or from credits and does not say which. The row stays `unknown` then,
//! and whoever reads it says that it was one of the two, see [`paid_by`].
//!
//! A plan can need more than a key: that somebody is signed in, or that not too
//! many use it at once. That comes before the first of the four steps, see
//! [`PlanRoute`]. A request that waits there or is held back is in no book.
//!
//! # Days
//!
//! The limit is for a calendar day where the user is. A new day begins when
//! there is a later date than the last one, and that is written down as an
//! event with a number, which the costs after it are counted from. Nothing else
//! makes the total smaller. When the clock is set back, or the user travels
//! west, the day simply goes on until there is a later date again.
//!
//! A clock that was far ahead is the one odd case: its date would keep the next
//! day from coming. Once it is put right, the day takes the right date, and
//! keeps what was spent in it.
//!
//! # Where a request goes
//!
//! A company has one address for everybody. A LiteLLM proxy is where the user
//! said, and they can say something else at any moment. So each request takes one
//! [`Route`], read in one go: the address, and under which name its key is kept.
//! That name is made from that address. Nothing is read a second time, so no key
//! and no text can end up at an address that came in between.

use std::collections::HashSet;
use std::sync::Arc;
use std::time::Duration;

use goober_chat::call::{
    Call, ContextUse, CostBasis, Refusal, Settlement, Terms, check_plan, quote, reply_ceiling,
};
use goober_chat::money::MicroUsd;
use goober_chat::provider::{
    Address, BoxFuture, ChatProvider, Chunk, ModelList, ProviderError, ProviderId, ProviderRequest,
    StopReason, Strayed, Usage,
};
use goober_chat::rounds::Asked;
use goober_chat::spend::{Approval, Ask, Ledger, Pays};
use goober_chat::tokens::KnownPrefix;
use goober_protocol::chat::{Cost, UsageToday};
use goober_protocol::claude_plan::UsageCredits;
use goober_protocol::models::{ListedModel, ModelsMissing};
use goober_protocol::search::AgentToday;
use goober_secrets::Secret;
use goober_store::{Actor, Id, NewEvent, Row, RowChange, StoreError, Value, WriteTx};
use tokio::sync::{Mutex, OwnedSemaphorePermit, watch};
use tokio::time::Instant;

use super::clock::Clock;
use super::drafts::Shown;
use super::providers::{Providers, Proxy};
use super::reading::access::{Changed, Leave};
use super::{lock, look_up, settings};
use crate::Secrets;
use crate::connection::AppOrigin;
use crate::database::Database;
use crate::services::providers_litellm::{Auth, chosen};
use crate::services::workspace::Rows;

/// How often a reply is saved while it is being written. If the engine dies,
/// this much of it is lost at most, and what came in while saving.
const SAVE_EVERY: Duration = Duration::from_secs(2);

/// A date this many days before the one we had is not a matter of time zones,
/// which are 26 hours apart at most.
const WRONG_CLOCK: i64 = 3;

/// Part of a transaction. See [`Errand`].
pub(super) type Job = Box<dyn FnOnce(&mut WriteTx<'_>) -> Result<(), StoreError> + Send>;

/// The way to a plan that has more to it than a key. Everything about one provider
/// is behind this, so that the till treats all plans the same.
///
/// `session` is where the request comes from, a thread or a draft as well. What the
/// user agrees to can be for that one only.
pub(super) trait PlanRoute: Send + Sync {
    /// A place for one request, before anything else is asked. An error is for one
    /// that could not go now even if nobody was before it.
    fn place(&self, session: Option<Id>) -> BoxFuture<'_, Result<InLine, Held>>;

    /// Look whether the plan can be used just now, and give what the request needs.
    /// It is this one's turn, and it keeps its seat until it is all over.
    fn pass(&self, session: Option<Id>, seat: Seat) -> BoxFuture<'_, Result<Pass, Held>>;

    /// The same for a further request of a reply, to one that has waited for it and
    /// has its seat. It was let in a while ago, and the user can have said something
    /// since then.
    fn goes_on(&self, session: Option<Id>) -> BoxFuture<'_, Result<(), Held>>;

    /// Whether usage credits would pay for the next request of this session and not
    /// the plan, as far as anything has said so.
    fn credits(&self, _session: Option<&Id>) -> UsageCredits {
        UsageCredits::No
    }

    /// The models that this user has there, as far as that is known here. Only with
    /// `may_ask` is the company asked, which takes nothing from the plan. `today` is the
    /// day that a new list is from.
    fn models(
        &self,
        _today: i64,
        _may_ask: bool,
    ) -> BoxFuture<'_, Result<Vec<ListedModel>, ModelsMissing>> {
        Box::pin(async { Err(ModelsMissing::ChatgptFailed) })
    }
}

pub(super) enum InLine {
    Now(Seat),
    /// Others are before it. Giving up is dropping this.
    Later(BoxFuture<'static, Seat>),
}

/// Lets one request go on where only some may at once.
pub(super) struct Seat {
    _permit: Option<OwnedSemaphorePermit>,
}

impl Seat {
    pub(super) fn of(permit: OwnedSemaphorePermit) -> Self {
        Self {
            _permit: Some(permit),
        }
    }

    /// Where any number may.
    pub(super) fn free() -> Self {
        Self { _permit: None }
    }
}

/// For one request.
pub(super) struct Pass {
    pub provider: Arc<dyn ChatProvider>,
    /// Empty where there is none.
    pub key: Secret,
    /// The number of the sign-in that it goes out with, where Goober has one for the
    /// plan. Every sign-in has another, also one of the same person.
    pub sign_in: Option<u64>,
}

/// Who answers for a reply, between two of its requests. One that keeps the
/// conversation waits for what its agent has asked for, and is a program that runs
/// meanwhile. So somebody has to listen to it, and it is ended when this is dropped.
///
/// It belongs to one reply. The next request goes to it if it fits, see
/// [`ChatProvider::waits_for`], and it never gets one for something else.
#[derive(Default)]
pub(super) struct Parked(Option<Waits>);

struct Waits {
    provider: Arc<dyn ChatProvider>,
    /// As in the request before.
    of: Entry,
}

/// What a request to a plan has in the books, beside its end.
struct Entry {
    provider: ProviderId,
    model: Value,
    belongs: Belongs,
}

/// One that was to wait and has gone on by itself.
pub(super) struct Astray {
    strayed: Strayed,
    of: Entry,
}

impl Astray {
    /// How the reply ends for that.
    pub(super) fn error(&self) -> ProviderError {
        self.strayed.error
    }
}

impl Parked {
    /// Returns when it has gone on by itself, and it is ended by then. Never, if
    /// nothing waits. Can be given up and asked for again.
    pub(super) async fn strays(&mut self) -> Astray {
        if let Some(waits) = &self.0 {
            let strayed = waits.provider.strays().await;
            if let Some(Waits { of, .. }) = self.0.take() {
                return Astray { strayed, of };
            }
        }
        std::future::pending().await
    }

    /// The same for what it has done by now, without waiting.
    pub(super) async fn strayed(&mut self) -> Option<Astray> {
        tokio::select! {
            biased;
            astray = self.strays() => Some(astray),
            () = std::future::ready(()) => None,
        }
    }

    /// Nobody goes on with it.
    pub(super) fn end(&mut self) {
        self.0 = None;
    }

    /// The one that has all of this but what the last round has brought.
    fn waits_for(&self, request: &ProviderRequest) -> Option<Arc<dyn ChatProvider>> {
        let waits = self.0.as_ref()?;
        let provider = waits.provider.waits_for(request);
        provider.then(|| Arc::clone(&waits.provider))
    }
}

/// Why nothing goes to a plan just now.
#[derive(Debug)]
pub(super) struct PlanHeld {
    /// Of the question to the user.
    pub code: &'static str,
    /// For somebody who can't be asked. Without the name of a program.
    pub message: &'static str,
    /// Milliseconds since 1970.
    pub resets_at: Option<i64>,
    /// What the user's yes changes. None when it is only to try again.
    pub agreement: Option<Agreement>,
}

/// To be used once, after the user's own click.
pub(super) struct Agreement(Box<dyn FnOnce() + Send>);

impl Agreement {
    pub(super) fn new(yes: impl FnOnce() + Send + 'static) -> Self {
        Self(Box::new(yes))
    }

    pub(super) fn give(self) {
        (self.0)();
    }
}

impl std::fmt::Debug for Agreement {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Agreement")
    }
}

/// What a request is for: what is written beside its cost, and where the text
/// goes.
pub(super) trait Errand: Send {
    /// It waits for its turn on a plan, or not any more. Nothing is written down.
    fn waits(&mut self, _waits: bool) {}

    /// Written before the request leaves.
    fn started(&mut self, context: ContextUse) -> Job;

    /// The next piece of the reply. False when it is too long and has to end.
    fn text(&mut self, text: &str) -> bool;

    /// What to write so that the text so far survives the engine. None when
    /// nothing is new. It counts as written only after [`Self::saved`].
    fn save(&mut self) -> Option<Job> {
        None
    }

    fn saved(&mut self) {}

    /// Written with the final cost.
    fn ended(&mut self, how: How) -> Job;
}

/// How a request ended that was sent.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum How {
    Done(StopReason),
    /// The agent wants to look at something first. See [`Done::asked`].
    Asked,
    Failed(ProviderError),
    /// By the user, or by the engine itself as it shuts down.
    Stopped(Actor),
    /// The reply went on and on.
    TooLong,
}

/// A request that was not sent. Nothing was written down and it cost nothing.
#[derive(Debug)]
pub(super) enum Held {
    Refused(Refusal),
    /// There is no key for the provider, or for the address of the proxy.
    NoKey,
    /// The user has entered no address for the proxy.
    NoAddress,
    /// The user has not chosen this model of the proxy.
    NotChosen,
    /// The place where keys are kept did not give one, with its code.
    Keys(&'static str),
    /// The engine could not set up its side of the connection.
    NoProvider,
    /// It is for a plan that can't be used just now.
    Plan(PlanHeld),
    /// It can cost more than the user was shown, or is paid for in another way: this
    /// much, or nobody knows. Usage credits are another way than their plan.
    Dearer(Pays, Option<MicroUsd>),
    /// The user has to say yes first, and is asked once for all the rest of the
    /// reply.
    Rest(Rest),
    /// With tools it would leave the model too little room for the answer.
    Full,
    /// What the agent has read is not for where this would go, or not any more.
    Changed(Changed),
    Stopped,
    Store(StoreError),
}

/// What the rest of a reply can cost.
#[derive(Debug)]
pub(super) struct Rest {
    pub ask: Ask,
    /// The most for all of it.
    pub most: MicroUsd,
    /// The most for an answer without looking at anything more.
    pub answer: MicroUsd,
}

/// What came out of a transaction before a request, if that was to leave.
type Before = Option<Changed>;

impl From<StoreError> for Held {
    fn from(err: StoreError) -> Self {
        Self::Store(err)
    }
}

/// Ends something when it is asked to.
#[derive(Clone)]
pub(in crate::services) struct Stop(watch::Receiver<Option<Actor>>);

impl Stop {
    pub(in crate::services) fn new() -> (watch::Sender<Option<Actor>>, Self) {
        let (ask, asked) = watch::channel(None);
        (ask, Self(asked))
    }

    /// Who asked, if somebody did.
    pub(super) fn by(&self) -> Option<Actor> {
        *self.0.borrow()
    }

    /// Returns when somebody has asked, or never.
    pub(super) async fn asked(&mut self) -> Actor {
        if let Ok(by) = self.0.wait_for(Option::is_some).await
            && let Some(by) = *by
        {
            return by;
        }
        // Nobody is left who could.
        std::future::pending().await
    }
}

/// What a call belongs to, for the books.
#[derive(Debug, Clone, Default)]
pub(super) struct Belongs {
    pub session: Option<Id>,
    pub burst: Option<Id>,
    pub message: Option<Id>,
    pub agent: Option<Id>,
}

pub(super) struct Order<'a> {
    pub provider: ProviderId,
    pub request: &'a ProviderRequest,
    /// `reply`, `recap`, `handoff`, `brief`, `tasks` or `test`, and `reply_round`
    /// for all but the first request of a reply.
    pub purpose: &'static str,
    pub belongs: Belongs,
    pub burst: Option<&'a Ledger>,
    pub known: Option<&'a KnownPrefix>,
    /// Taken once the request is held against the limits.
    pub approval: &'a mut Option<Approval>,
    /// For something the user was shown a price for and that is not asked about
    /// again: what they were shown.
    pub shown: Option<Shown>,
    /// For a reply that began with tools. Without it an agent that asks for
    /// something is a fault of the provider.
    pub leave: Option<&'a Leave>,
    /// Of this reply. When the agent has asked for something, whoever waits for that
    /// is in it afterwards. It stays as it is when the request is held back: with a
    /// yes the same one goes on.
    pub parked: &'a mut Parked,
    /// Of this reply as well: the sign-in that its request before went out with, see
    /// [`Pass::sign_in`]. What the agent has read and thought by then is for that one
    /// and for no other.
    pub sign_in: &'a mut Option<u64>,
}

pub(super) struct Done {
    pub how: How,
    pub known: Option<KnownPrefix>,
    /// As it is in the books. None when it is not in them, because the provider has
    /// refused it.
    pub cost: Option<Cost>,
    /// What the agent wants to look at. There when it ended with [`How::Asked`].
    pub asked: Option<Asked>,
    /// What is left of the user's yes to all of the reply.
    pub approval: Option<Approval>,
}

/// Where one request goes, and what it brings along. Made once and never looked
/// up again.
struct Route {
    /// Of the user's proxy. None for a company.
    proxy: Option<Address>,
    key: KeyFor,
}

enum KeyFor {
    /// What it is called where keys are kept.
    Named(String),
    /// The user said that the proxy at this address needs none, or a plan pays.
    Nobody,
}

impl Route {
    /// `model` is None for a request that is about no model. The second error is
    /// why nothing may be sent.
    fn read(
        db: &impl Rows,
        id: ProviderId,
        model: Option<&str>,
    ) -> Result<Result<Self, Held>, StoreError> {
        if id != ProviderId::LiteLlm {
            // No key is looked at for a plan, so none can be used by mistake.
            let key = match id.pays() {
                Pays::Money => KeyFor::Named(id.as_str().to_owned()),
                Pays::Plan => KeyFor::Nobody,
            };
            return Ok(Ok(Self { proxy: None, key }));
        }
        let Some(chosen) = chosen(db)? else {
            return Ok(Err(Held::NoAddress));
        };
        if model.is_some_and(|model| !chosen.models.iter().any(|it| it == model)) {
            return Ok(Err(Held::NotChosen));
        }
        let key = match chosen.auth {
            Auth::Undecided => return Ok(Err(Held::NoKey)),
            Auth::Kept => KeyFor::Named(chosen.key_name()),
            Auth::NotNeeded => KeyFor::Nobody,
        };
        Ok(Ok(Self {
            proxy: Some(chosen.address),
            key,
        }))
    }
}

pub(super) struct Till {
    database: Database,
    secrets: Secrets,
    providers: Providers,
    proxy: Proxy,
    clock: std::sync::RwLock<Arc<dyn Clock>>,
    /// None until it is first needed. Held while a day begins, so that two
    /// requests cannot begin it twice.
    day: Mutex<Option<Day>>,
    under_way: UnderWay,
}

/// The rows of the requests to a plan that have not ended yet. Who pays for one of
/// those is known at its end, and until then it is not told as a cost that nobody
/// knows.
#[derive(Debug, Clone, Default)]
pub(super) struct UnderWay(Arc<std::sync::Mutex<HashSet<String>>>);

impl UnderWay {
    /// It is under way until what this gives is dropped.
    fn add(&self, row: &Id) -> OneUnderWay {
        let row = row.as_str().to_owned();
        lock(&self.0).insert(row.clone());
        OneUnderWay {
            all: self.clone(),
            row,
        }
    }

    fn has(&self, row: &str) -> bool {
        lock(&self.0).contains(row)
    }
}

struct OneUnderWay {
    all: UnderWay,
    row: String,
}

impl Drop for OneUnderWay {
    fn drop(&mut self) {
        lock(&self.all.0).remove(&self.row);
    }
}

/// What the user is told about who paid, for a row of the books. A request to a
/// ChatGPT plan is in there as `unknown` unless the plan is known to have paid. That
/// is no gap in the books: it was the plan or the user's credits, and OpenAI does not
/// say which. So it is told like that, also when the reply was stopped or cut off.
pub(super) fn paid_by(provider: Option<ProviderId>, basis: String) -> String {
    if basis == CostBasis::Unknown.as_str() && provider.is_some_and(ProviderId::plan_or_credits) {
        PLAN_OR_CREDITS.to_owned()
    } else {
        basis
    }
}

/// Only for whoever reads the books. It is never stored.
pub(super) const PLAN_OR_CREDITS: &str = "plan_or_credits";

/// What rows without an amount are counted as. The same request can be both.
#[derive(Debug, Clone, Copy, Default)]
pub(super) struct Counted {
    /// For a plan, whoever has paid for it.
    pub plan_requests: u64,
    /// What it has cost nobody knows. Those that the plan or credits have paid for are
    /// not among them: see [`paid_by`].
    pub unpriced: u64,
}

impl Counted {
    /// The columns that [`Self::add`] takes.
    pub(super) const COLUMNS: &str = "id, provider, cost_basis = 'unknown'";

    /// `at` is where those columns begin.
    pub(super) fn add(
        &mut self,
        row: &Row<'_>,
        at: usize,
        under_way: &UnderWay,
    ) -> rusqlite::Result<()> {
        let provider = row.get::<_, Option<String>>(at + 1)?;
        let provider = provider.and_then(|name| ProviderId::from_name(&name));
        let is_for_plan = provider.is_some_and(|it| it.pays() == Pays::Plan);
        let is_unknown = row.get(at + 2)?
            && !provider.is_some_and(ProviderId::plan_or_credits)
            && !under_way.has(&row.get::<_, String>(at)?);
        self.plan_requests += u64::from(is_for_plan);
        self.unpriced += u64::from(is_unknown);
        Ok(())
    }
}

struct Day {
    day: i64,
    /// Costs count from the event with this number on.
    start: i64,
    ledger: Ledger,
}

/// What the day has cost so far.
#[derive(Debug, Clone, Copy)]
pub(in crate::services) struct Today {
    /// Names the day. It is the number of the event with which it began.
    pub(in crate::services) start: i64,
    /// Millionths of a dollar.
    pub(in crate::services) spent: u64,
    /// Requests to plans, those that are on their way included.
    pub(in crate::services) plan_requests: u64,
}

/// When the costs of a day came to `amount`. None as long as they have not.
pub(in crate::services) fn reached(
    db: &impl Rows,
    day: Today,
    amount: u64,
) -> Result<Option<i64>, StoreError> {
    let mut sum = 0_u64;
    let costs = db.rows(
        "SELECT cost_micro_usd, ts FROM usage_event
         WHERE seq > ?1 AND source = 'chat' AND cost_micro_usd IS NOT NULL ORDER BY seq",
        [day.start],
        |row| Ok((row.get::<_, i64>(0)?, row.get::<_, i64>(1)?)),
    )?;
    Ok(costs.into_iter().find_map(|(cost, at)| {
        sum = sum.saturating_add(cost.unsigned_abs());
        (sum >= amount).then_some(at)
    }))
}

impl Till {
    pub(super) fn new(
        database: Database,
        secrets: Secrets,
        providers: Providers,
        clock: Arc<dyn Clock>,
    ) -> Self {
        Self {
            database,
            secrets,
            providers,
            proxy: Proxy::default(),
            clock: std::sync::RwLock::new(clock),
            day: Mutex::new(None),
            under_way: UnderWay::default(),
        }
    }

    pub(super) fn under_way(&self) -> UnderWay {
        self.under_way.clone()
    }

    #[cfg(feature = "test-providers")]
    pub(super) fn set_clock(&self, clock: Arc<dyn Clock>) {
        *self.clock.write().expect("no panic while it is held") = clock;
    }

    #[cfg(feature = "test-providers")]
    pub(super) fn fakes(&self) -> &Providers {
        &self.providers
    }

    /// Send one request and take in the reply, or find out why it has to wait.
    ///
    /// When the future is dropped the connection closes, and the request counts
    /// with the most it can have cost.
    pub(super) async fn call(
        &self,
        order: Order<'_>,
        errand: &mut impl Errand,
        mut stop: Stop,
    ) -> Result<Done, Held> {
        let Order {
            provider: id,
            request,
            purpose,
            belongs,
            burst,
            known,
            approval,
            shown,
            leave,
            parked,
            sign_in,
        } = order;
        let model = request.model().to_owned();
        let token = Value::token(&model)?;
        // First, because it can take long. What is read below is newer then.
        let pass = match self.providers.plan(id) {
            Some(plan) => {
                let session = belongs.session.clone();
                self.has_room(burst).await?;
                Some(match parked.waits_for(request) {
                    Some(provider) => {
                        tokio::select! {
                            biased;
                            _ = stop.asked() => return Err(Held::Stopped),
                            goes_on = plan.goes_on(session) => goes_on?,
                        }
                        // It was given what it needs when it began.
                        let key = Secret::new(String::new());
                        Pass {
                            provider,
                            key,
                            sign_in: None,
                        }
                    }
                    None => {
                        // Before there is a line, in which it would be first.
                        parked.end();
                        self.pass(&*plan, session, errand, &mut stop).await?
                    }
                })
            }
            None => None,
        };
        // The user may have signed out and somebody else in, while a question was open
        // or the agent was looking at something. This goes out with the sign-in that
        // was just looked at, or not at all.
        let now = pass.as_ref().and_then(|pass| pass.sign_in);
        if request.has_rounds() && now != *sign_in {
            return Err(Held::Changed(Changed::SignIn));
        }
        *sign_in = now;
        let same = leave.map(|leave| leave.same.clone());
        // In one go with where it is sent to: what an agent has read for one
        // place is never sent to another.
        let its = same.clone();
        let (limits, prices, route, changed) = look_up(&self.database, move |r| {
            let prices = settings::prices(r, id, &model)?;
            let route = Route::read(r, id, Some(&model))?;
            let changed = its.as_ref().map(|it| it.changed(r)).transpose()?.flatten();
            Ok((settings::limits(r)?, prices, route, changed))
        })
        .await?;
        if let Some(changed) = changed {
            return Err(Held::Changed(changed));
        }
        // Also refused by `admit`, but that is after a new day has begun, and
        // no day begins with a request that is not sent.
        if limits.unset(id.pays()) {
            return Err(Held::Refused(Refusal::not_set(id.pays())));
        }
        let route = route?;
        let proxy = route.proxy.as_ref().and_then(|it| self.proxy.at(it));
        let (provider, own_key) = match (pass, &route.proxy) {
            (Some(Pass { provider, key, .. }), _) => (Some(provider), Some(key)),
            (None, Some(_)) => (proxy.clone().map(|it| it as _), None),
            (None, None) => (self.providers.get(id), None),
        };
        let provider: Arc<dyn ChatProvider> = provider.ok_or(Held::NoProvider)?;
        let may_ask = leave.filter(|_| request.has_tools());
        if may_ask.is_some() && quote(id, request, &prices, known).context.nearly_full() {
            return Err(Held::Full);
        }
        let day = self.today().await?;
        let terms = Terms {
            prices: &prices,
            limits: &limits,
            day: &day,
            burst,
            known,
            approval: approval.take(),
        };
        let call = Call::admit(&*provider, request.clone(), terms).map_err(|refusal| {
            let Some(leave) = may_ask else {
                return Held::Refused(refusal);
            };
            let most = reply_ceiling(id, request, &prices, known, leave.room);
            let answer = quote(id, &request.clone().last(), &prices, known).reserve;
            match (refusal, most, answer) {
                (Refusal::Ask(ask), Some(most), Some(answer)) => Held::Rest(Rest {
                    most: ask.up_to(most),
                    ask,
                    answer,
                }),
                (refusal, ..) => Held::Refused(refusal),
            }
        })?;
        if let Some(shown) = shown {
            // After it has waited: the plan can be used up since then.
            let credits = self.credits(id, belongs.session.as_ref());
            if !shown.covers(id.pays(), credits, call.reserve()) {
                return Err(Held::Dearer(id.pays(), call.reserve()));
            }
        }
        // Not before: the Keychain may ask the user something.
        let key = async {
            match own_key {
                Some(key) => Ok(key),
                None => self.key(route.key).await,
            }
        };
        let key = tokio::select! {
            biased;
            _ = stop.asked() => return Err(Held::Stopped),
            key = key => key?,
        };
        let call = match &proxy {
            Some(proxy) => tokio::select! {
                biased;
                _ = stop.asked() => return Err(Held::Stopped),
                yes = proxy.is_marked(request.model(), &key) => match yes {
                    true => call.marking(),
                    false => call,
                },
            },
            None => call,
        };

        let row = Id::new();
        let started = errand.started(call.context());
        let under_way = (id.pays() == Pays::Plan).then(|| self.under_way.add(&row));
        let books = opened(&row, id, token.clone(), purpose, &belongs, call.reserve());
        // The key can have taken a while, so this is looked at once more. After
        // this it leaves.
        let its = same.clone();
        let before = self.database.run(move |store| {
            store.write(move |tx| -> Result<Before, StoreError> {
                if let Some(changed) = its.map(|it| it.changed(tx)).transpose()?.flatten() {
                    return Ok(Some(changed));
                }
                started(tx)?;
                tx.append(books)?;
                Ok(None)
            })
        });
        if let Some(changed) = before.await?.value {
            return Err(Held::Changed(changed));
        }

        let mut reply = call.start(&key);
        let mut asked = None;
        let mut save_at = Instant::now() + SAVE_EVERY;
        let how = loop {
            let chunk = tokio::select! {
                biased;
                by = stop.asked() => break How::Stopped(by),
                () = tokio::time::sleep_until(save_at) => {
                    if let Some(job) = errand.save() {
                        match self.write(job).await {
                            Ok(()) => errand.saved(),
                            // The next one has this part too.
                            Err(err) => tracing::warn!(%err, "could not save part of a reply"),
                        }
                    }
                    save_at = Instant::now() + SAVE_EVERY;
                    continue;
                }
                chunk = reply.next() => chunk,
            };
            match chunk {
                Some(Chunk::Text(text)) => {
                    if !errand.text(&text) {
                        break How::TooLong;
                    }
                }
                Some(Chunk::Usage(_)) => {}
                // The end comes right after this.
                Some(Chunk::Asks(it)) if may_ask.is_some() => asked = Some(it),
                // Nobody gave it a tool that it could use.
                Some(Chunk::Asks(_)) => break How::Failed(ProviderError::BadResponse),
                Some(Chunk::Done(StopReason::ToolUse)) if asked.is_some() => break How::Asked,
                Some(Chunk::Done(reason)) => break How::Done(reason),
                Some(Chunk::Error(err)) => break How::Failed(err),
                None => break How::Failed(ProviderError::Interrupted),
            }
        };
        // Before the text is written, so that a slow disk does not keep the
        // connection open.
        let mut settlement = reply.finish();
        if let Some(proxy) = proxy.filter(|_| settlement.refused_marks) {
            proxy.leave_unmarked(request.model()).await;
        }
        let (known, approval) = (settlement.known.clone(), settlement.approval.take());
        let cost = settlement.billed.then(|| Cost {
            micro_usd: settlement.cost.map(MicroUsd::get),
            basis: paid_by(Some(id), settlement.basis.as_str().to_owned()),
        });
        let of = Entry {
            provider: id,
            model: token,
            belongs,
        };
        let further = of.further(settlement.further, settlement.basis, purpose);
        // Any other end is one for whoever has answered as well.
        parked.0 = (how == How::Asked).then_some(Waits { provider, of });
        let ended = errand.ended(how);
        // Before anybody can be told of its end, and ask what it has cost.
        drop(under_way);
        self.write(move |tx| {
            ended(tx)?;
            if let Some((same, takes)) = same.zip(settlement.takes_tools) {
                same.learn(tx, takes)?;
            }
            tx.append(settled(&row, &settlement))?;
            for event in further {
                tx.append(event)?;
            }
            Ok(())
        })
        .await?;
        Ok(Done {
            how,
            known,
            cost,
            asked: asked.filter(|_| how == How::Asked),
            approval,
        })
    }

    /// Put into the books what somebody can have asked for who was to wait, see
    /// [`Parked`]. It counts for the limits like any other request.
    pub(super) async fn strayed(&self, astray: &Astray, burst: &Ledger) -> Result<(), StoreError> {
        let Astray { strayed, of } = astray;
        let basis = match strayed.on_plan {
            true => CostBasis::Plan,
            false => CostBasis::Unknown,
        };
        let day = self.today().await?;
        for ledger in [&day, burst] {
            ledger.count_further(strayed.further);
        }
        let further = of.further(strayed.further, basis, "reply_round");
        self.write(move |tx| {
            for event in further {
                tx.append(event)?;
            }
            Ok(())
        })
        .await
    }

    /// See [`PlanRoute::credits`]. No for who is paid by key.
    pub(super) fn credits(&self, id: ProviderId, session: Option<&Id>) -> UsageCredits {
        let plan = self.providers.plan(id);
        plan.map_or(UsageCredits::No, |plan| plan.credits(session))
    }

    /// Whether the limits have room for one more request to a plan. Nobody waits for
    /// something that they don't allow anyway. Nothing is counted: that is for when it
    /// leaves.
    async fn has_room(&self, burst: Option<&Ledger>) -> Result<(), Held> {
        let limits = look_up(&self.database, |r| settings::limits(r)).await?;
        let day = self.shown_day().await?.map(|(_, day)| day);
        check_plan(&limits, &day.unwrap_or_default(), burst).map_err(Held::Refused)
    }

    /// Wait until a request to a plan may go, or find out why it may not. Like above
    /// nothing is counted.
    async fn pass(
        &self,
        plan: &dyn PlanRoute,
        session: Option<Id>,
        errand: &mut impl Errand,
        stop: &mut Stop,
    ) -> Result<Pass, Held> {
        let line = tokio::select! {
            biased;
            _ = stop.asked() => return Err(Held::Stopped),
            line = plan.place(session.clone()) => line?,
        };
        let seat = match line {
            InLine::Now(seat) => seat,
            InLine::Later(turn) => {
                errand.waits(true);
                let seat = tokio::select! {
                    biased;
                    _ = stop.asked() => None,
                    seat = turn => Some(seat),
                };
                errand.waits(false);
                seat.ok_or(Held::Stopped)?
            }
        };
        tokio::select! {
            biased;
            _ = stop.asked() => Err(Held::Stopped),
            pass = plan.pass(session, seat) => pass,
        }
    }

    async fn write(
        &self,
        job: impl FnOnce(&mut WriteTx<'_>) -> Result<(), StoreError> + Send + 'static,
    ) -> Result<(), StoreError> {
        let done = self.database.run(move |store| store.write(job)).await;
        done.map(drop)
    }

    /// Ask the user's proxy which models it has. It costs nothing, so it is in no
    /// book, but like everything else it is not sent before the limits are
    /// chosen. Gives the address that was asked as well.
    pub(super) async fn proxy_models(
        &self,
    ) -> Result<(Address, Result<ModelList, ProviderError>), Held> {
        let (limits, route) = look_up(&self.database, |r| {
            let route = Route::read(r, ProviderId::LiteLlm, None)?;
            Ok((settings::limits(r)?, route))
        })
        .await?;
        if limits.unset(Pays::Money) {
            return Err(Held::Refused(Refusal::LimitsNotSet));
        }
        let Route { proxy, key } = route?;
        let address = proxy.ok_or(Held::NoAddress)?;
        let proxy = self.proxy.at(&address).ok_or(Held::NoProvider)?;
        let key = self.key(key).await?;
        Ok((address, proxy.models(&key).await))
    }

    /// Which models the user has on a plan. The company is asked only for a request of
    /// the app's, which is `by`: nothing else here can make one. Like with the proxy that
    /// costs nothing, is in no book, and is not sent before the limits are chosen.
    pub(super) async fn plan_models(
        &self,
        id: ProviderId,
        by: Option<AppOrigin>,
    ) -> Result<Result<Vec<ListedModel>, ModelsMissing>, StoreError> {
        let limits = look_up(&self.database, |r| settings::limits(r)).await?;
        if limits.unset(id.pays()) {
            return Ok(Err(ModelsMissing::PlanLimitsNotSet));
        }
        match self.providers.plan(id) {
            Some(plan) => Ok(plan.models(self.date(), by.is_some()).await),
            None => Ok(Err(ModelsMissing::ChatgptFailed)),
        }
    }

    /// The Keychain may ask the user something, so this can take any time.
    async fn key(&self, wanted: KeyFor) -> Result<Secret, Held> {
        let name = match wanted {
            KeyFor::Named(name) => name,
            // An empty one stands for none.
            KeyFor::Nobody => return Ok(Secret::new(String::new())),
        };
        let secrets = Arc::clone(&self.secrets);
        let found = tokio::task::spawn_blocking(move || secrets.get(&name)).await;
        match found {
            Ok(Ok(Some(key))) => Ok(key),
            Ok(Ok(None)) => Err(Held::NoKey),
            Ok(Err(err)) => {
                tracing::warn!(code = err.code(), "could not read an API key");
                Err(Held::Keys(err.code()))
            }
            Err(_) => Err(Held::Keys("secret_store_failed")),
        }
    }

    /// What was spent today. A new day begins here if it is time.
    async fn today(&self) -> Result<Ledger, StoreError> {
        let mut now = self.day.lock().await;
        if now.is_none() {
            *now = self.load().await?;
        }
        let today = self.date();
        // The old day stays in place until the new one is written down: this
        // can end at any await, and no ledger may be lost then.
        let day = match &mut *now {
            Some(day) => {
                if today > day.day {
                    *day = self.begin(today).await?;
                } else if today <= day.day - WRONG_CLOCK {
                    self.correct(day.start, today).await?;
                    day.day = today;
                }
                day
            }
            none => none.insert(self.begin(today).await?),
        };
        Ok(day.ledger.clone())
    }

    fn date(&self) -> i64 {
        let clock = self.clock.read();
        let clock = clock.unwrap_or_else(std::sync::PoisonError::into_inner);
        clock.today()
    }

    async fn begin(&self, today: i64) -> Result<Day, StoreError> {
        let event = NewEvent::new(Actor::System, "spend.day_started", "spend_day", "spend_day")
            .data("day", today)
            .row(RowChange::insert(
                "spend_day",
                [("start_seq", Value::SEQ)],
                [("day", today.into())],
            ));
        let begun = self
            .database
            .run(move |store| store.write(move |tx| tx.append(event)))
            .await?;
        Ok(Day {
            day: today,
            start: begun.value,
            ledger: Ledger::default(),
        })
    }

    async fn correct(&self, start: i64, today: i64) -> Result<(), StoreError> {
        let event = NewEvent::new(
            Actor::System,
            "spend.day_corrected",
            "spend_day",
            "spend_day",
        )
        .data("day", today)
        .row(RowChange::update(
            "spend_day",
            [("start_seq", start.into())],
            [("day", today.into())],
        ));
        self.write(move |tx| tx.append(event).map(drop)).await
    }

    /// The day as the last engine left it.
    async fn load(&self) -> Result<Option<Day>, StoreError> {
        let under_way = self.under_way();
        look_up(&self.database, move |r| {
            let last = r.one(
                "SELECT start_seq, day FROM spend_day ORDER BY start_seq DESC LIMIT 1",
                [],
                |row| Ok((row.get::<_, i64>(0)?, row.get::<_, i64>(1)?)),
            )?;
            let Some((start, day)) = last else {
                return Ok(None);
            };
            let spent = Ledger::new(MicroUsd::new(spent_since(r, start)?));
            let counted = counted_since(r, start, &under_way)?;
            Ok(Some(Day {
                day,
                start,
                ledger: spent.with_requests(counted.plan_requests),
            }))
        })
        .await
    }

    /// Where the day began and what was spent in it, for showing. None when
    /// nothing was asked for on this date. Begins no day.
    async fn shown_day(&self) -> Result<Option<(i64, Ledger)>, StoreError> {
        let mut now = self.day.lock().await;
        if now.is_none() {
            *now = self.load().await?;
        }
        let day = now.as_ref().filter(|day| self.date() <= day.day);
        Ok(day.map(|day| (day.start, day.ledger.clone())))
    }

    /// The same without what is set aside for replies that are on their way.
    pub(super) async fn spent_today(&self) -> Result<Option<Today>, StoreError> {
        let day = self.shown_day().await?;
        Ok(day.map(|(start, ledger)| Today {
            start,
            spent: ledger.spent().get(),
            plan_requests: ledger.requests(),
        }))
    }

    /// What one agent did today.
    pub(super) async fn usage_today_of(&self, agent: Id) -> Result<AgentToday, StoreError> {
        let Some((start, _)) = self.shown_day().await? else {
            return Ok(AgentToday::default());
        };
        let under_way = self.under_way();
        look_up(&self.database, move |r| {
            let (mut today, mut counted) = (AgentToday::default(), Counted::default());
            let calls = format!(
                "SELECT cost_micro_usd, purpose = 'reply', {} FROM usage_event
                 WHERE seq > ?1 AND source = 'chat' AND agent_id = ?2",
                Counted::COLUMNS
            );
            r.rows(&calls, (start, agent.as_str()), |row| {
                let cost = row.get::<_, Option<i64>>(0)?.map_or(0, i64::unsigned_abs);
                today.cost_micro_usd = today.cost_micro_usd.saturating_add(cost);
                today.replies += u64::from(row.get::<_, bool>(1)?);
                counted.add(row, 2, &under_way)
            })?;
            today.plan_requests = counted.plan_requests;
            today.unpriced = counted.unpriced;
            Ok(today)
        })
        .await
    }

    /// For showing.
    pub(super) async fn usage_today(&self) -> Result<UsageToday, StoreError> {
        let Some((start, ledger)) = self.shown_day().await? else {
            return Ok(UsageToday {
                spent_micro_usd: 0,
                reserved_micro_usd: 0,
                unpriced: 0,
                plan_requests: 0,
            });
        };
        let under_way = self.under_way();
        let counted = look_up(&self.database, move |r| counted_since(r, start, &under_way)).await?;
        Ok(UsageToday {
            spent_micro_usd: ledger.spent().get(),
            reserved_micro_usd: ledger.reserved().get(),
            unpriced: counted.unpriced,
            plan_requests: ledger.requests(),
        })
    }
}

fn counted_since(db: &impl Rows, start: i64, under_way: &UnderWay) -> Result<Counted, StoreError> {
    let mut counted = Counted::default();
    let rows = format!(
        "SELECT {} FROM usage_event
         WHERE seq > ?1 AND source = 'chat' AND cost_micro_usd IS NULL",
        Counted::COLUMNS
    );
    db.rows(&rows, [start], |row| counted.add(row, 0, under_way))?;
    Ok(counted)
}

/// Added up here: SQLite's `sum` fails on an amount that does not fit, and the
/// most there can be is a better answer than none.
fn spent_since(db: &impl Rows, start: i64) -> Result<u64, StoreError> {
    let costs = db.rows(
        "SELECT cost_micro_usd FROM usage_event
         WHERE seq > ?1 AND source = 'chat' AND cost_micro_usd IS NOT NULL",
        [start],
        |row| row.get::<_, i64>(0),
    )?;
    Ok(costs
        .into_iter()
        .fold(0, |sum, cost| sum.saturating_add(cost.unsigned_abs())))
}

/// A request is about to leave.
fn opened(
    row: &Id,
    provider: ProviderId,
    model: Value,
    purpose: &'static str,
    belongs: &Belongs,
    reserve: Option<MicroUsd>,
) -> NewEvent {
    let basis = match reserve {
        Some(_) => CostBasis::Estimated,
        // Also for a plan. Whether that pays is known at the end.
        None => CostBasis::Unknown,
    };
    NewEvent::new(Actor::System, "call.started", "usage_event", row)
        .data("purpose", purpose)
        .data("session_id", belongs.session.as_ref())
        .data("message_id", belongs.message.as_ref())
        .data("reserve_micro_usd", amount(reserve))
        .row(RowChange::insert(
            "usage_event",
            [("id", row.into())],
            [
                ("ts", Value::NOW),
                ("source", "chat".into()),
                ("kind", "response".into()),
                ("purpose", purpose.into()),
                ("session_id", belongs.session.as_ref().into()),
                ("burst_id", belongs.burst.as_ref().into()),
                ("message_id", belongs.message.as_ref().into()),
                ("agent_id", belongs.agent.as_ref().into()),
                ("provider", provider.as_str().into()),
                ("model", model),
                ("cost_micro_usd", amount(reserve)),
                ("cost_basis", basis.as_str().into()),
                ("seq", Value::SEQ),
            ],
        ))
}

/// It is over.
fn settled(row: &Id, settlement: &Settlement) -> NewEvent {
    let key = [("id", Value::from(row))];
    if !settlement.billed {
        return NewEvent::new(Actor::System, "call.not_billed", "usage_event", row)
            .row(RowChange::delete("usage_event", key));
    }
    let usage = &settlement.usage;
    let tokens = |tokens: Option<u64>| Value::from(tokens.map(whole));
    NewEvent::new(Actor::System, "call.settled", "usage_event", row)
        .data("cost_micro_usd", amount(settlement.cost))
        .data("cost_basis", settlement.basis.as_str())
        .row(RowChange::update(
            "usage_event",
            key,
            [
                ("input_tokens", tokens(usage.input_tokens)),
                ("output_tokens", tokens(usage.output_tokens)),
                ("cache_read_tokens", tokens(usage.cache_read_tokens)),
                ("cache_write_tokens", tokens(usage.cache_write_tokens)),
                ("cost_micro_usd", amount(settlement.cost)),
                ("cost_basis", settlement.basis.as_str().into()),
            ],
        ))
}

impl Entry {
    /// Those that whoever answers for a plan can have made by itself. Nothing is known
    /// of them but who would pay. No message names them, because each has one request
    /// that its text came with, and they are no replies.
    fn further(&self, number: u64, basis: CostBasis, purpose: &'static str) -> Vec<NewEvent> {
        let purpose = match purpose {
            "reply" => "reply_round",
            other => other,
        };
        let belongs = Belongs {
            message: None,
            ..self.belongs.clone()
        };
        let all = (0..number).flat_map(|_| {
            let (row, model) = (Id::new(), self.model.clone());
            let settlement = Settlement {
                billed: true,
                usage: Usage::default(),
                cost: None,
                basis,
                further: 0,
                known: None,
                takes_tools: None,
                refused_marks: false,
                approval: None,
            };
            [
                opened(&row, self.provider, model, purpose, &belongs, None),
                settled(&row, &settlement),
            ]
        });
        all.collect()
    }
}

fn amount(amount: Option<MicroUsd>) -> Value {
    amount.map(|amount| whole(amount.get())).into()
}

pub(super) fn whole(number: u64) -> i64 {
    i64::try_from(number).unwrap_or(i64::MAX)
}
