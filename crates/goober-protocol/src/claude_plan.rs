//! Agents on the user's Claude plan.
//!
//! A program that the user has installed answers for these agents. It is signed in
//! because the user has done that there. Goober has no sign-in for it, and it never
//! sees the one there is: it asks the program what kind it is, and that is all.
//!
//! No answer has a word of the program's in it. What it said is one of the values
//! here, or nothing.

use serde::{Deserialize, Serialize};
#[cfg(test)]
use ts_rs::TS;

/// The answer of `claude_plan.state`. The engine looks each time that it is asked.
/// The first time it can take some seconds, and again after an update of the
/// program.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(test, derive(TS), ts(export, export_to = "claude_plan.ts"))]
pub struct ClaudePlanState {
    /// Whether agents may use the plan: `providers.claude_plan.enabled`, which only
    /// `claude_plan.set_enabled` changes.
    pub enabled: bool,
    pub tool: PlanTool,
    /// What the program says about itself, such as `2.1.358`. Null when it was not
    /// asked or did not say.
    pub version: Option<String>,
    /// The oldest one that Goober can use.
    pub oldest: String,
    /// Null unless `tool` is `ready`.
    pub sign_in: Option<PlanSignIn>,
    /// Null when nobody is signed in with a plan. Also when it is one that Goober
    /// has no name for: `sign_in` is `plan` then, and agents can answer.
    pub plan: Option<PlanKind>,
    /// Null as long as nothing says that the plan is used up. Goober only knows
    /// what the last reply said.
    pub used_up: Option<PlanUsedUp>,
}

/// Whether the program is there, and whether Goober starts it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
#[cfg_attr(test, derive(TS), ts(export, export_to = "claude_plan.ts"))]
pub enum PlanTool {
    Ready,
    /// There is none.
    Missing,
    /// `version` is older than `oldest`.
    TooOld,
    /// It is not the program as its maker has signed it. A script of the user's own
    /// that starts the program is this as well.
    NotOriginal,
    /// Somebody else on this Mac can change the program or a folder that it is in.
    NotSafe,
    /// It gave no answer in time, or none that makes sense.
    Silent,
}

/// How the program is signed in, as it says itself.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
#[cfg_attr(test, derive(TS), ts(export, export_to = "claude_plan.ts"))]
pub enum PlanSignIn {
    /// With a plan of the user's. Agents answer with this one only.
    Plan,
    None,
    /// It pays with an API key, which costs money for each reply.
    Key,
    /// In another way, such as through another company or with a token for scripts.
    Other,
    /// It gave no answer in time, or none that makes sense.
    Unknown,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
#[cfg_attr(test, derive(TS), ts(export, export_to = "claude_plan.ts"))]
pub enum PlanKind {
    Pro,
    Max,
    Ultra,
    Team,
    Enterprise,
}

impl PlanKind {
    /// The one with this name. None for a new one, which is a plan all the same.
    pub fn named(name: &str) -> Option<Self> {
        Some(match name {
            "pro" => Self::Pro,
            "max" => Self::Max,
            "ultra" => Self::Ultra,
            "team" => Self::Team,
            "enterprise" => Self::Enterprise,
            _ => return None,
        })
    }
}

/// The plan has nothing left.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(test, derive(TS), ts(export, export_to = "claude_plan.ts"))]
pub struct PlanUsedUp {
    /// When there is more, in milliseconds since 1970, UTC. Null when nobody has
    /// said so.
    pub resets_at: Option<i64>,
    pub credits: UsageCredits,
}

/// Usage credits are what the user pays for beside the plan, if they have turned
/// that on in their account. This is one value for the plan. Whether one session may
/// use them says the question there.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
#[cfg_attr(test, derive(TS), ts(export, export_to = "claude_plan.ts"))]
pub enum UsageCredits {
    /// Nothing has said that they are used.
    No,
    /// A reply has begun to use them. In each session no other one starts before the
    /// user says yes to the question `plan_usage_credits` there, and they have said
    /// so in none.
    Asks,
    /// The user has said yes in one session or more. That holds there, until the plan
    /// has usage again or the engine ends, and for 24 hours at most. Every other
    /// session still asks.
    Allowed,
}

/// Parameters of `claude_plan.used_up`.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields, default)]
#[cfg_attr(
    test,
    derive(TS),
    ts(export, export_to = "claude_plan.ts", optional_fields)
)]
pub struct AskUsedUp {
    /// Its threads are part of it. Without one it is about a session that has yet to
    /// begin, in which nobody has said yes.
    pub session_id: Option<String>,
}

/// The answer of `claude_plan.used_up`. It comes from memory, so asking starts no
/// program, and it says nothing about how the user is signed in.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(test, derive(TS), ts(export, export_to = "claude_plan.ts"))]
pub struct ClaudePlanUsedUp {
    /// As in the state, but `credits` is about this session only: `allowed` when the
    /// user has said yes here, and `asks` when they have not.
    pub used_up: Option<PlanUsedUp>,
    /// Until when that yes is good, in milliseconds since 1970, UTC. Null without one.
    pub yes_until: Option<i64>,
}

/// Parameters of `claude_plan.set_enabled`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
#[cfg_attr(test, derive(TS), ts(export, export_to = "claude_plan.ts"))]
pub struct SetClaudePlan {
    pub enabled: bool,
}

/// The answer of `claude_plan.set_enabled`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(test, derive(TS), ts(export, export_to = "claude_plan.ts"))]
pub struct ClaudePlanEnabled {
    pub enabled: bool,
}

/// Why an agent on a plan can't answer. Each is the `code` of a question. Those in
/// the second half can be at the end of a reply as well, and so can
/// `plan_tool_silent`, `plan_tool_not_safe` and `plan_signed_out`. Which plan it is
/// says the agent's provider. Two more are `plan_used_up` and what `chat.rs` has
/// about limits.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
#[cfg_attr(test, derive(TS), ts(export, export_to = "claude_plan.ts"))]
pub enum PlanTrouble {
    /// The user has not said that agents may use it, or has taken that back.
    PlanOff,
    /// These five as in [`PlanTool`].
    PlanToolMissing,
    PlanToolTooOld,
    PlanToolNotOriginal,
    PlanToolNotSafe,
    PlanToolSilent,
    PlanSignedOut,
    /// Signed in, but not with a plan, or nobody can tell.
    PlanOtherSignIn,
    /// The plan is used up, and going on uses credits, which cost money. A yes is
    /// good for this session with its threads, until the `resets_at` of the question
    /// or for 24 hours after the click, whichever is first. No limit in dollars
    /// counts what they cost, because nobody says it.
    PlanUsageCredits,

    /// A key pays, not the plan. At the end of a reply: it was stopped before the
    /// program had read anything.
    PlanPaysByKey,
    /// The same, but the program had the conversation by then. The reply may have
    /// been paid with that key.
    PlanPaidByKey,
    /// The program had tools, servers or hooks although it was told to have none.
    PlanToolNotClean,
    /// The settings of the user's organization don't allow what Goober needs.
    PlanToolNotAllowed,
    /// The program doesn't take what Goober passes to it.
    PlanToolUnfit,
    /// The model asked for something in a way that nobody can read. The next try can
    /// be fine.
    PlanCallUnreadable,
}

impl PlanTrouble {
    pub const ALL: [Self; 15] = [
        Self::PlanOff,
        Self::PlanToolMissing,
        Self::PlanToolTooOld,
        Self::PlanToolNotOriginal,
        Self::PlanToolNotSafe,
        Self::PlanToolSilent,
        Self::PlanSignedOut,
        Self::PlanOtherSignIn,
        Self::PlanUsageCredits,
        Self::PlanPaysByKey,
        Self::PlanPaidByKey,
        Self::PlanToolNotClean,
        Self::PlanToolNotAllowed,
        Self::PlanToolUnfit,
        Self::PlanCallUnreadable,
    ];

    /// The code, as it is stored.
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::PlanOff => "plan_off",
            Self::PlanToolMissing => "plan_tool_missing",
            Self::PlanToolTooOld => "plan_tool_too_old",
            Self::PlanToolNotOriginal => "plan_tool_not_original",
            Self::PlanToolNotSafe => "plan_tool_not_safe",
            Self::PlanToolSilent => "plan_tool_silent",
            Self::PlanSignedOut => "plan_signed_out",
            Self::PlanOtherSignIn => "plan_other_sign_in",
            Self::PlanUsageCredits => "plan_usage_credits",
            Self::PlanPaysByKey => "plan_pays_by_key",
            Self::PlanPaidByKey => "plan_paid_by_key",
            Self::PlanToolNotClean => "plan_tool_not_clean",
            Self::PlanToolNotAllowed => "plan_tool_not_allowed",
            Self::PlanToolUnfit => "plan_tool_unfit",
            Self::PlanCallUnreadable => "plan_call_unreadable",
        }
    }
}

/// The program's own sign-in, for a terminal of the user's. Goober reads nothing of
/// what it prints there: when it has ended, `claude_plan.state` says what came of
/// it.
pub const SIGN_IN: [&str; 3] = ["claude", "auth", "login"];

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn a_code_is_what_goes_over_the_wire() {
        for trouble in PlanTrouble::ALL {
            assert_eq!(json!(trouble), trouble.as_str());
        }
    }

    #[test]
    fn a_plan_that_nobody_knows_has_no_name() {
        for name in ["pro", "max", "ultra", "team", "enterprise"] {
            let kind = PlanKind::named(name).expect("is one of them");
            assert_eq!(json!(kind), name);
        }
        for name in ["mega", "", "Pro", "max "] {
            assert_eq!(PlanKind::named(name), None, "{name:?}");
        }
    }
}
