//! The user's Claude plan, through the program that they have signed in to.
//!
//! Goober has no sign-in for it and never sees the one there is. It starts the
//! user's own program, which has it: once to ask how it is signed in, and once for
//! each reply.
//!
//! - `tool` finds the program, makes sure that it is the real one, and asks it.
//! - `start` is the one way to start it, and ends what a killed engine left.
//! - `talk` stays with it for one reply, and ends it.
//! - `usage` remembers what the replies said about how much is left.
//!
//! What the program is given to read and what its messages mean is in
//! `goober-chat`. Nothing outside of this module starts it, and nothing here is
//! needed by any other provider: when the program is missing or the switch is off,
//! only the agents on this plan can't answer.
//!
//! **What is never told.** The program can say who the user is, and it says some
//! things in words. None of that is in a log, an event, an error or an answer.

use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use goober_protocol::claude_plan::{
    AskUsedUp, ClaudePlanEnabled, ClaudePlanState, ClaudePlanUsedUp, PlanKind, PlanSignIn,
    PlanTool, PlanTrouble, SetClaudePlan, UsageCredits,
};
use goober_store::{Actor, Id, StoreError};
use serde_json::json;
use tokio::sync::{Semaphore, watch};

use super::send::no_session;
use super::till::{Agreement, Held, InLine, PlanHeld, Seat};
use super::{Chat, ChatError, lock, look_up, now_ms};
use crate::database::Database;
use crate::services::pr_status::find::Places;
use crate::services::settings;
use crate::settings_registry::CLAUDE_PLAN_ENABLED;

mod start;
mod talk;
mod tool;
mod usage;

pub(super) use talk::Launch;

use start::{GRACE, NotStarted, Starter};
use tool::{Desk, OLDEST, Tool, Unusable};
use usage::Usage;

/// In the data directory.
const FOLDER: &str = "claude-plan";

/// Copies are the same.
#[derive(Clone)]
pub(super) struct PlanProgram {
    inner: Arc<Inner>,
}

struct Inner {
    database: Database,
    starter: Arc<Starter>,
    setup: Mutex<Setup>,
    /// Held while the program is looked for, so that this happens once for
    /// everybody who waits for it.
    desk: tokio::sync::Mutex<Desk>,
    /// Held while the app is told the state. One question at a time is enough.
    asking: tokio::sync::Mutex<()>,
    usage: Mutex<Usage>,
    /// One for each program that may write a reply.
    seats: Arc<Semaphore>,
    /// Changes each time that the user turns the plan off.
    turned_off: watch::Sender<()>,
}

/// How many replies are written at once, in all of Goober. Each is a program of its
/// own, and a large one.
const SEATS: usize = 2;

/// What tests put something else in place of.
#[derive(Debug, Clone)]
struct Setup {
    places: Places,
    signature: Signature,
    limits: Limits,
    /// Where an organization says which servers the program has. It does not go
    /// together with having none. Only whether it is there matters.
    organization: PathBuf,
}

impl Default for Setup {
    fn default() -> Self {
        Self {
            // An engine for tests never finds the one that the user has.
            places: match cfg!(feature = "test-providers") {
                true => Places {
                    login: false,
                    folders: Vec::new(),
                },
                false => Places {
                    login: true,
                    folders: tool::usual_folders(),
                },
            },
            signature: Signature::OfItsMaker,
            limits: Limits::default(),
            organization: "/Library/Application Support/ClaudeCode/managed-mcp.json".into(),
        }
    }
}

/// Which program is the real one.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Signature {
    OfItsMaker,
    /// Stand-ins are scripts, and nobody has signed them.
    #[cfg(feature = "test-providers")]
    TakenForGranted,
}

/// How long things may take.
#[derive(Debug, Clone, Copy)]
struct Limits {
    /// For the user's login shell, which says where the program is.
    shell: Duration,
    /// For macOS, which reads all of the file to check who has signed it.
    signature: Duration,
    /// Until it has said its version. The first time after an update it is slow.
    version: Duration,
    /// Until it has said how it is signed in.
    answer: Duration,

    /// For a reply: how long the conversation waits for the program to say how it
    /// is set up. It may say so only once it has the conversation.
    head_start: Duration,
    /// Between two things that it says.
    silence: Duration,
    /// Between two requests, when it waits for Goober or for the user, whatever it says
    /// meanwhile. It is a large program and has a seat that others wait for, so it is
    /// not kept for as long as a question can take. After that another one goes on with
    /// what there is.
    waits: Duration,
    /// In all.
    whole: Duration,
    /// For its end, once the reply is there.
    ending: Duration,
    /// For what it has printed to arrive, once it has ended.
    linger: Duration,
    /// Between asking it to end and killing it.
    grace: Duration,
}

impl Default for Limits {
    fn default() -> Self {
        Self {
            shell: Duration::from_secs(20),
            signature: Duration::from_secs(60),
            version: Duration::from_secs(20),
            answer: Duration::from_secs(5),
            head_start: Duration::from_secs(1),
            silence: Duration::from_secs(2 * 60),
            waits: Duration::from_secs(20 * 60),
            whole: Duration::from_secs(30 * 60),
            ending: Duration::from_secs(10),
            linger: Duration::from_millis(500),
            grace: GRACE,
        }
    }
}

impl PlanProgram {
    pub(super) fn new(database: Database, data_dir: &Path) -> Self {
        Self {
            inner: Arc::new(Inner {
                database,
                starter: Arc::new(Starter::new(&data_dir.join(FOLDER))),
                setup: Mutex::default(),
                desk: tokio::sync::Mutex::default(),
                asking: tokio::sync::Mutex::default(),
                usage: Mutex::default(),
                seats: Arc::new(Semaphore::new(SEATS)),
                turned_off: watch::Sender::new(()),
            }),
        }
    }

    /// For the start of the engine: end what the last one left.
    pub(super) async fn tidy_up(&self) {
        let starter = Arc::clone(&self.inner.starter);
        let _ = tokio::task::spawn_blocking(move || starter.end_what_was_left()).await;
    }

    async fn is_on(&self) -> Result<bool, StoreError> {
        let read = look_up(&self.inner.database, |r| {
            settings::current(r, CLAUDE_PLAN_ENABLED)
        });
        Ok(read.await? == true)
    }

    fn setup(&self) -> Setup {
        lock(&self.inner.setup).clone()
    }

    async fn tool(&self, setup: &Setup) -> Result<Tool, Unusable> {
        let mut desk = self.inner.desk.lock().await;
        desk.tool(setup, &self.inner.starter).await
    }

    /// The program, and how it is signed in just now.
    async fn signed_in(
        &self,
        setup: &Setup,
    ) -> Result<(Tool, PlanSignIn, Option<PlanKind>), Unusable> {
        // When it was changed after it was looked at, it is looked for again once.
        for _ in 0..2 {
            let tool = self.tool(setup).await?;
            match tool::ask_sign_in(&tool, setup, &self.inner.starter).await {
                Ok((sign_in, plan)) => return Ok((tool, sign_in, plan)),
                Err(NotStarted::Changed) => {}
                Err(NotStarted::Failed) => return Err(PlanTool::Silent.into()),
            }
        }
        Err(PlanTool::NotSafe.into())
    }

    /// A seat for one reply, or a place in the line for one. There is none for a
    /// reply that could not begin now either.
    pub(super) async fn place(&self, session: Option<Id>) -> Result<InLine, Held> {
        self.may_begin(session.as_ref()).await?;
        let seats = Arc::clone(&self.inner.seats);
        Ok(match Arc::clone(&seats).try_acquire_owned() {
            Ok(permit) => InLine::Now(Seat::of(permit)),
            Err(_) => InLine::Later(Box::pin(async move {
                match seats.acquire_owned().await {
                    Ok(permit) => Seat::of(permit),
                    // They are never taken away.
                    Err(_) => std::future::pending().await,
                }
            })),
        })
    }

    /// Everything for one reply. This asks how the program is signed in, by the same
    /// way and just before the reply, so that a key or somebody else's sign-in is
    /// noticed before anything is sent.
    pub(super) async fn launch(&self, session: Option<Id>, seat: Seat) -> Result<Launch, Held> {
        self.may_begin(session.as_ref()).await?;
        let setup = self.setup();
        let asked = self.signed_in(&setup).await;
        let (tool, sign_in, _) = asked.map_err(|it| held(trouble(it.why)))?;
        match sign_in {
            PlanSignIn::Plan => {}
            PlanSignIn::None => return Err(held(PlanTrouble::PlanSignedOut)),
            PlanSignIn::Key => return Err(held(PlanTrouble::PlanPaysByKey)),
            PlanSignIn::Other | PlanSignIn::Unknown => {
                return Err(held(PlanTrouble::PlanOtherSignIn));
            }
        }
        // Asking takes a moment, and a reply can have said something meanwhile.
        self.may_pay(session.as_ref())?;
        Ok(Launch {
            program: self.clone(),
            tool,
            setup,
            session,
            seat: Mutex::new(Some(seat)),
        })
    }

    /// Whether a program that waits may go on with its reply. How it is signed in was
    /// looked at right before it began, and its own word about that came after.
    pub(super) async fn goes_on(&self, session: Option<Id>) -> Result<(), Held> {
        self.may_begin(session.as_ref()).await
    }

    async fn may_begin(&self, session: Option<&Id>) -> Result<(), Held> {
        if !self.is_on().await? {
            return Err(held(PlanTrouble::PlanOff));
        }
        self.may_pay(session)
    }

    /// Once the plan is used up and usage credits pay, nothing begins without a yes
    /// in the session that it is for.
    fn may_pay(&self, session: Option<&Id>) -> Result<(), Held> {
        let Some(ask) = lock(&self.inner.usage).asks(now_ms(), session) else {
            return Ok(());
        };
        let agreement = session.map(|session| {
            let (inner, session) = (Arc::clone(&self.inner), session.clone());
            Agreement::new(move || lock(&inner.usage).allow(now_ms(), ask, session))
        });
        Err(Held::Plan(PlanHeld {
            resets_at: ask.resets_at,
            agreement,
            ..about(PlanTrouble::PlanUsageCredits)
        }))
    }

    /// Whether usage credits would pay for what comes next in this session.
    pub(super) fn credits(&self, session: Option<&Id>) -> UsageCredits {
        let here = lock(&self.inner.usage).used_up_in(now_ms(), session);
        here.used_up.map_or(UsageCredits::No, |it| it.credits)
    }

    /// Everything that was said in this session is deleted, with the question about
    /// usage credits. So a yes to that is no yes to what comes next in it.
    pub(super) fn forget(&self, session: &Id) {
        lock(&self.inner.usage).forget(session);
    }

    /// Returns when no reply is being written any more and all of the programs are
    /// gone. None begins after that.
    pub(super) async fn all_gone(&self) {
        let all = u32::try_from(SEATS).unwrap_or(u32::MAX);
        if let Ok(all) = self.inner.seats.acquire_many(all).await {
            all.forget();
        }
    }

    async fn state(&self) -> Result<ClaudePlanState, StoreError> {
        let _one = self.inner.asking.lock().await;
        let asked = self.signed_in(&self.setup()).await;
        let (tool, version, sign_in, plan) = match asked {
            Ok((tool, sign_in, plan)) => (PlanTool::Ready, Some(tool.version), Some(sign_in), plan),
            Err(Unusable { why, version }) => (why, version, None, None),
        };
        Ok(ClaudePlanState {
            // Last, so that it is not older than the rest.
            enabled: self.is_on().await?,
            tool,
            version: version.map(|it| it.to_string()),
            oldest: OLDEST.to_string(),
            sign_in,
            plan,
            used_up: lock(&self.inner.usage).used_up(now_ms()),
        })
    }
}

fn held(why: PlanTrouble) -> Held {
    Held::Plan(about(why))
}

fn about(why: PlanTrouble) -> PlanHeld {
    PlanHeld {
        code: why.as_str(),
        message: words(why),
        resets_at: None,
        agreement: None,
    }
}

fn trouble(tool: PlanTool) -> PlanTrouble {
    match tool {
        PlanTool::Missing => PlanTrouble::PlanToolMissing,
        PlanTool::TooOld => PlanTrouble::PlanToolTooOld,
        PlanTool::NotOriginal => PlanTrouble::PlanToolNotOriginal,
        PlanTool::NotSafe => PlanTrouble::PlanToolNotSafe,
        // Nobody is refused because of one that is ready.
        PlanTool::Silent | PlanTool::Ready => PlanTrouble::PlanToolSilent,
    }
}

/// For a client that has no words of its own for the code.
fn words(why: PlanTrouble) -> &'static str {
    match why {
        PlanTrouble::PlanOff => "agents may not use this plan; it is turned off in the settings",
        PlanTrouble::PlanToolMissing => "the program that answers for this plan is not there",
        PlanTrouble::PlanToolTooOld => "the program that answers for this plan is too old",
        PlanTrouble::PlanToolNotOriginal => {
            "the program that answers for this plan is not as its maker has signed it"
        }
        PlanTrouble::PlanToolNotSafe => {
            "somebody else can change the program that answers for this plan, or it keeps changing"
        }
        PlanTrouble::PlanToolSilent => "the program that answers for this plan gave no answer",
        PlanTrouble::PlanSignedOut => "nobody is signed in to the program for this plan",
        PlanTrouble::PlanOtherSignIn => "the program for this plan is not signed in with a plan",
        PlanTrouble::PlanUsageCredits => {
            "the plan is used up, and going on uses usage credits, which cost money; that needs a \
             yes in this session first"
        }
        PlanTrouble::PlanPaysByKey => "an API key would pay for this, and not the plan",
        PlanTrouble::PlanPaidByKey => "this reply may have been paid with an API key",
        PlanTrouble::PlanToolNotClean => "the program for this plan had more than it was told to",
        PlanTrouble::PlanToolNotAllowed => {
            "the settings of an organization do not allow how the program for this plan is started"
        }
        PlanTrouble::PlanToolUnfit => "the program for this plan does not take what it is given",
        PlanTrouble::PlanCallUnreadable => {
            "the model asked for something in a way that can't be read; trying again can help"
        }
    }
}

impl Chat {
    /// Looks at the program each time, and asks it how it is signed in.
    pub(super) async fn claude_plan(&self) -> Result<ClaudePlanState, ChatError> {
        Ok(self.inner.claude_plan.state().await?)
    }

    /// What the last replies have said, for one session. A page asks this often, so it
    /// is only looked up: nothing is started and nothing is read from the disk. One
    /// that isn't there is told the same as one that has yet to begin.
    pub(super) fn claude_plan_used_up(
        &self,
        params: &AskUsedUp,
    ) -> Result<ClaudePlanUsedUp, ChatError> {
        let session = params.session_id.as_deref().map(Id::parse).transpose();
        let session = session.map_err(|_| no_session())?;
        let mut usage = lock(&self.inner.claude_plan.inner.usage);
        Ok(usage.used_up_in(now_ms(), session.as_ref()))
    }

    /// Whether agents may use the plan. Only the user can say so. A request that is out
    /// goes on to its end. There is no further one for that reply, so a program that
    /// waits for one is ended.
    pub(super) async fn set_claude_plan(
        &self,
        actor: Actor,
        params: SetClaudePlan,
    ) -> Result<ClaudePlanEnabled, ChatError> {
        let SetClaudePlan { enabled } = params;
        self.write(move |tx| {
            settings::set_own(tx, actor, CLAUDE_PLAN_ENABLED, &json!(enabled)).map(drop)
        })
        .await?;
        if !enabled {
            self.inner.claude_plan.inner.turned_off.send_replace(());
        }
        Ok(ClaudePlanEnabled { enabled })
    }
}

#[cfg(test)]
mod tests {
    use goober_chat::provider::PlanFault;

    use super::*;

    /// How a reply ends is the code of the question that comes after it, so the app
    /// has to know all of them.
    #[test]
    fn each_fault_has_a_code_that_the_app_knows() {
        let known = PlanTrouble::ALL.map(PlanTrouble::as_str);
        for fault in PlanFault::ALL {
            assert!(known.contains(&fault.code()), "{fault:?}");
        }
    }

    /// A client without words of its own shows these.
    #[test]
    fn no_words_name_the_program() {
        for why in PlanTrouble::ALL {
            let words = words(why).to_lowercase();
            assert!(!words.is_empty());
            for name in ["claude", "anthropic", "free"] {
                assert!(!words.contains(name), "{words}");
            }
        }
    }

    /// Nothing but the engine for tests can look somewhere else or take a program
    /// that nobody has signed.
    #[test]
    fn the_normal_setup_asks_who_has_signed_it() {
        let setup = Setup::default();
        assert_eq!(setup.signature, Signature::OfItsMaker);
        let limits = setup.limits;
        assert_eq!(limits.silence, Duration::from_secs(120));
        assert_eq!(limits.waits, Duration::from_secs(1_200));
        assert_eq!(limits.whole, Duration::from_secs(1_800));
        assert_eq!(limits.answer, Duration::from_secs(5));
    }
}

/// For the stand-ins of tests.
#[cfg(feature = "test-providers")]
pub(super) mod stand_in {
    use std::path::PathBuf;

    use serde::Deserialize;

    use super::{Duration, Limits, Places, PlanProgram, Setup, Signature, lock};

    /// Parameters of `fake.claude_plan`. What is left out takes as long as it wants.
    #[derive(Debug, Deserialize)]
    #[serde(deny_unknown_fields)]
    pub(in crate::services::chat) struct StandIn {
        /// Where to look for the program.
        folders: Vec<PathBuf>,
        /// Whether it has to be signed by the maker of the real one.
        #[serde(default)]
        signed: bool,
        #[serde(default = "long")]
        answer_ms: u64,
        /// The conversation does not wait, unless a test wants it to.
        #[serde(default)]
        head_start_ms: u64,
        #[serde(default = "long")]
        silence_ms: u64,
        #[serde(default = "long")]
        waits_ms: u64,
        #[serde(default = "long")]
        whole_ms: u64,
        #[serde(default = "long")]
        ending_ms: u64,
        #[serde(default = "long")]
        linger_ms: u64,
        #[serde(default = "long")]
        grace_ms: u64,
        /// Never the real one.
        #[serde(default = "nowhere")]
        organization: PathBuf,
    }

    fn nowhere() -> PathBuf {
        "/nonexistent".into()
    }

    fn long() -> u64 {
        3_600_000
    }

    impl PlanProgram {
        /// Take the program that is there from now on.
        pub(in crate::services::chat) fn stand_in(&self, it: StandIn) {
            let ms = Duration::from_millis;
            *lock(&self.inner.setup) = Setup {
                places: Places {
                    login: false,
                    folders: it.folders,
                },
                signature: match it.signed {
                    true => Signature::OfItsMaker,
                    #[cfg(feature = "test-providers")]
                    false => Signature::TakenForGranted,
                },
                limits: Limits {
                    shell: ms(long()),
                    signature: ms(long()),
                    version: ms(it.answer_ms),
                    answer: ms(it.answer_ms),
                    head_start: ms(it.head_start_ms),
                    silence: ms(it.silence_ms),
                    waits: ms(it.waits_ms),
                    whole: ms(it.whole_ms),
                    ending: ms(it.ending_ms),
                    linger: ms(it.linger_ms),
                    grace: ms(it.grace_ms),
                },
                organization: it.organization,
            };
        }
    }
}
