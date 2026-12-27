//! The user's Claude plan, through the program that they have signed in to.
//!
//! Goober has no sign-in for it and never sees the one there is. It starts the
//! user's own program, which has it: once to ask how it is signed in, and once for
//! each reply.
//!
//! - `tool` finds the program, makes sure that it is the real one, and asks it.
//! - `start` is the one way to start it, and ends what a killed engine left.
//! - `usage` remembers what the replies said about how much is left.
//!
//! What the program is given to read and what its messages mean is in
//! `goober-chat`. Nothing outside of this module starts it, and nothing here is
//! needed by any other provider: when the program is missing or the switch is off,
//! only the agents on this plan can't answer.
//!
//! **What is never told.** The program can say who the user is, and it says some
//! things in words. None of that is in a log, an event, an error or an answer.

use std::path::Path;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use goober_protocol::claude_plan::{
    ClaudePlanEnabled, ClaudePlanState, PlanKind, PlanSignIn, PlanTool, SetClaudePlan,
};
use goober_store::{Actor, StoreError};
use serde_json::json;

use super::{Chat, ChatError, lock, look_up, now_ms};
use crate::database::Database;
use crate::services::pr_status::find::Places;
use crate::services::settings;
use crate::settings_registry::CLAUDE_PLAN_ENABLED;

mod start;
mod tool;
#[cfg_attr(not(test), expect(dead_code, reason = "for the replies"))]
mod usage;

use start::{NotStarted, Starter};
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
}

/// What tests put something else in place of.
#[derive(Debug, Clone)]
struct Setup {
    places: Places,
    signature: Signature,
    limits: Limits,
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
}

impl Default for Limits {
    fn default() -> Self {
        Self {
            shell: Duration::from_secs(20),
            signature: Duration::from_secs(60),
            version: Duration::from_secs(20),
            answer: Duration::from_secs(5),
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

impl Chat {
    /// Looks at the program each time, and asks it how it is signed in.
    pub(super) async fn claude_plan(&self) -> Result<ClaudePlanState, ChatError> {
        Ok(self.inner.claude_plan.state().await?)
    }

    /// Whether agents may use the plan. Only the user can say so. A reply that is
    /// being written goes on to its end.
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
        Ok(ClaudePlanEnabled { enabled })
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
                },
            };
        }
    }
}
