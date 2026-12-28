//! The models that Goober knows by name, to pick one for an agent.
//!
//! Every model can be used, also one that is not in here. The list comes with
//! the app, so it gets old, and `as_of` says how old it is. For a ChatGPT plan OpenAI
//! is asked instead, when somebody is signed in and the user wants to see the list.

use serde::{Deserialize, Serialize};
#[cfg(test)]
use ts_rs::TS;

use crate::chat::ModelRates;
use crate::chatgpt_tokens::ChatGptTrouble;

/// Parameters of `models.list`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
#[cfg_attr(test, derive(TS), ts(export, export_to = "models.ts"))]
pub struct ListModels {
    /// `anthropic`, `openai`, `fireworks`, `claude_plan` or `chatgpt`. The list of
    /// `litellm` is empty: what a proxy calls its models is up to whoever runs it.
    pub provider: String,
    /// Only for `chatgpt`: OpenAI may be asked, with the user's sign-in. For when the
    /// user has opened the list or wants to look again, and never for a start or for a
    /// page that is only looked at. Left out, the answer is what Goober knows by then.
    #[serde(default)]
    #[cfg_attr(test, ts(optional))]
    pub ask: Option<bool>,
}

/// The answer of `models.list`, in the order in which people see it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(test, derive(TS), ts(export, export_to = "models.ts"))]
pub struct ModelList {
    pub models: Vec<ListedModel>,
    /// Only for `chatgpt`, and only when there is no list: why.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(test, ts(optional))]
    pub missing: Option<ModelsMissing>,
}

/// Why there is no list of the models on a ChatGPT plan. What an agent is held back
/// with too has the same code there.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
#[cfg_attr(test, derive(TS), ts(export, export_to = "models.ts"))]
pub enum ModelsMissing {
    /// Nobody has asked OpenAI since the sign-in or since Goober has started. `ask` does.
    ChatgptNotAsked,
    /// The user hasn't chosen the limits for plans, and nothing is sent before that.
    PlanLimitsNotSet,
    /// As in [`ChatGptTrouble`].
    ChatgptOff,
    ChatgptSignedOut,
    ChatgptSignInAgain,
    /// OpenAI could not be reached, to renew the sign-in or for the list.
    ChatgptUnreachable,
    ChatgptKeychain,
    ChatgptSettingUnread,
    ChatgptNotEligible,
    ChatgptNotAllowed,
    ChatgptUnavailable,
    /// None came for another reason, and it can come the next time: OpenAI had an error
    /// of its own or too much to do, the connection broke, or it wasn't a list.
    ChatgptFailed,
}

impl From<ChatGptTrouble> for ModelsMissing {
    fn from(why: ChatGptTrouble) -> Self {
        match why {
            ChatGptTrouble::ChatgptOff => Self::ChatgptOff,
            ChatGptTrouble::ChatgptSignedOut => Self::ChatgptSignedOut,
            ChatGptTrouble::ChatgptSignInAgain => Self::ChatgptSignInAgain,
            ChatGptTrouble::ChatgptUnreachable => Self::ChatgptUnreachable,
            ChatGptTrouble::ChatgptKeychain => Self::ChatgptKeychain,
            ChatGptTrouble::ChatgptSettingUnread => Self::ChatgptSettingUnread,
            ChatGptTrouble::ChatgptNotEligible => Self::ChatgptNotEligible,
            ChatGptTrouble::ChatgptNotAllowed => Self::ChatgptNotAllowed,
            // A list has no model and no text, so there is nothing else to change.
            ChatGptTrouble::ChatgptUnsupported | ChatGptTrouble::ChatgptUnavailable => {
                Self::ChatgptUnavailable
            }
            // That is about usage, which a list takes none of, or about a reply.
            ChatGptTrouble::ChatgptUsageUnknown
            | ChatGptTrouble::ChatgptFailed
            | ChatGptTrouble::ChatgptIncomplete => Self::ChatgptFailed,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(test, derive(TS), ts(export, export_to = "models.ts"))]
pub struct ListedModel {
    /// The provider's own id. This is what an agent stores.
    pub id: String,
    /// What the provider calls it, in at most 40 characters. With `chatgpt` it is the
    /// id where OpenAI gives no name that can be shown.
    pub name: String,
    /// True for one model of each provider: the one to start with. For none of
    /// `chatgpt`, because OpenAI doesn't say which that would be.
    pub usual: bool,
    /// The day on which this was read, such as `2026-12-15`.
    pub as_of: String,
    /// What it costs now. A price that the user entered goes before the one that
    /// came with Goober. Null for a plan, which has no price for a model.
    pub rates: Option<ModelRates>,
}
