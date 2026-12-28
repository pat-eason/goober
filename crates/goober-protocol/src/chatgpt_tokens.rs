//! Staying signed in with ChatGPT, and signing out.
//!
//! The engine renews the sign-in by itself. When it can't, or when the user
//! signs out, `chatgpt.sign_in_state` and `chatgpt.sign_out` say what happened as
//! one of the types here, each with the sentence that a screen shows for it. A
//! sentence says what happened, what still works and what to do next. The same
//! sentences are in `docs/CHATGPT.md`, and a test compares them.
//!
//! No answer has a token, a client id or a code of OpenAI's.

use serde::{Deserialize, Serialize};
#[cfg(test)]
use ts_rs::TS;

/// What the user reads about a sign-in with ChatGPT that is there or is over.
pub struct ChatGptWords;

impl ChatGptWords {
    pub const LAPSED: &'static str = "Your sign-in with ChatGPT has run out because it wasn't used for 30 days. Your chats are still here. Sign in with ChatGPT again to go on with agents on your ChatGPT plan.";
    pub const UNFINISHED: &'static str = "Goober was renewing your sign-in with ChatGPT when it broke off, and can't tell whether OpenAI finished it. Your chats are still here. Sign in with ChatGPT again to go on with agents on your ChatGPT plan.";
    pub const REUSED: &'static str = "OpenAI ended your sign-in with ChatGPT because an older copy of it was used. That can happen after a Mac is restored from a backup or moved to another one. Your chats are still here. Sign in with ChatGPT again to go on with agents on your ChatGPT plan.";
    pub const DISCONNECTED: &'static str = "OpenAI no longer accepts your sign-in with ChatGPT. That happens, for example, when Goober is removed in ChatGPT's settings. Your chats are still here. Sign in with ChatGPT again to go on with agents on your ChatGPT plan.";

    /// While somebody is signed in and the Keychain did not take the new tokens.
    pub const NOT_SAVED: &'static str = "You may have to sign in again after a restart. The Mac Keychain didn't let Goober save your renewed sign-in with ChatGPT. Until then everything works, and Goober tries to save it again the next time an agent uses it.";

    pub const REVOKED: &'static str =
        "You are signed out, and OpenAI confirmed that it ended the connection.";
    pub const NOT_REVOKED: &'static str = "Signed out here. Goober could not confirm that OpenAI revoked the connection; you can also remove it in ChatGPT's settings.";
    pub const NOBODY: &'static str = "Nobody was signed in with ChatGPT.";
    /// Goes after one of the three above.
    pub const NOT_CLEARED: &'static str = "The Mac Keychain didn't let Goober delete the sign-in, so it could be back after a restart. Unlock the Keychain, or allow Goober when macOS asks, and sign out once more.";

    /// Why an agent on a ChatGPT plan can't go on, beside the four above.
    pub const OFF: &'static str = "Agents on a ChatGPT plan are switched off in Goober's settings. Switch them on there to use them.";
    pub const SIGNED_OUT: &'static str =
        "You aren't signed in with ChatGPT. Sign in to use agents on your ChatGPT plan.";
    pub const UNREACHABLE: &'static str = "Goober couldn't reach OpenAI to renew your sign-in with ChatGPT. You are still signed in. Check your internet connection and try again.";
    pub const KEYCHAIN: &'static str = "The Mac Keychain didn't let Goober use your sign-in with ChatGPT. Unlock it, or allow Goober when macOS asks, and try again.";
    pub const TROUBLE: &'static str = "Goober couldn't read its own settings, so it didn't use your sign-in with ChatGPT. You are still signed in. Try again, and restart Goober if that doesn't help.";
}

/// Why an agent on a ChatGPT plan can't answer, or why its reply isn't whole. Each is
/// the `code` at the end of a reply, and each but the last two of a question as well.
/// The other codes that a reply can end with are the same for every provider. Those
/// that such an agent can also be held back with are `plan_used_up` and what `chat.rs`
/// has about limits.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
#[cfg_attr(test, derive(TS), ts(export, export_to = "chatgpt_tokens.ts"))]
pub enum ChatGptTrouble {
    /// The user has switched agents on this plan off.
    ChatgptOff,
    ChatgptSignedOut,
    /// Somebody was signed in, and that is over. See [`SignInOver`].
    ChatgptSignInAgain,
    /// The sign-in could not be renewed, because OpenAI could not be reached. When the
    /// request itself could not be sent, a reply ends with `unreachable`.
    ChatgptUnreachable,
    /// The Keychain did not give or take the sign-in.
    ChatgptKeychain,
    /// Goober could not read whether agents may use the plan.
    ChatgptSettingUnread,

    /// From here on it is OpenAI that says no. It can't say just now whether there is
    /// usage left.
    ChatgptUsageUnknown,
    /// Not with this account.
    ChatgptNotEligible,
    /// Not in this app, or not with what the user has allowed at the sign-in.
    ChatgptNotAllowed,
    /// Not with this model, or not with something else in the request.
    ChatgptUnsupported,
    /// For a reason that Goober doesn't know.
    ChatgptUnavailable,

    /// It broke off with an error of its own.
    ChatgptFailed,
    /// It stopped before the reply was whole.
    ChatgptIncomplete,
}

impl ChatGptTrouble {
    pub const ALL: [Self; 13] = [
        Self::ChatgptOff,
        Self::ChatgptSignedOut,
        Self::ChatgptSignInAgain,
        Self::ChatgptUnreachable,
        Self::ChatgptKeychain,
        Self::ChatgptSettingUnread,
        Self::ChatgptUsageUnknown,
        Self::ChatgptNotEligible,
        Self::ChatgptNotAllowed,
        Self::ChatgptUnsupported,
        Self::ChatgptUnavailable,
        Self::ChatgptFailed,
        Self::ChatgptIncomplete,
    ];

    /// The code, as it is stored.
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::ChatgptOff => "chatgpt_off",
            Self::ChatgptSignedOut => "chatgpt_signed_out",
            Self::ChatgptSignInAgain => "chatgpt_sign_in_again",
            Self::ChatgptUnreachable => "chatgpt_unreachable",
            Self::ChatgptKeychain => "chatgpt_keychain",
            Self::ChatgptSettingUnread => "chatgpt_setting_unread",
            Self::ChatgptUsageUnknown => "chatgpt_usage_unknown",
            Self::ChatgptNotEligible => "chatgpt_not_eligible",
            Self::ChatgptNotAllowed => "chatgpt_not_allowed",
            Self::ChatgptUnsupported => "chatgpt_unsupported",
            Self::ChatgptUnavailable => "chatgpt_unavailable",
            Self::ChatgptFailed => "chatgpt_failed",
            Self::ChatgptIncomplete => "chatgpt_incomplete",
        }
    }

    /// The one with this code. None for a code that every provider can have.
    pub fn of(code: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|it| it.as_str() == code)
    }
}

/// Why somebody who was signed in has to sign in again.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
#[cfg_attr(test, derive(TS), ts(export, export_to = "chatgpt_tokens.ts"))]
pub enum SignInOver {
    /// It was not used for 30 days.
    Lapsed,
    /// A renewal was begun, and nobody can say how it ended: Goober stopped in
    /// the middle, or OpenAI's answer did not come.
    Unfinished,
    /// OpenAI says that this renewal had been used before.
    Reused,
    /// OpenAI does not accept it any more.
    Disconnected,
}

impl SignInOver {
    pub fn text(self) -> &'static str {
        match self {
            Self::Lapsed => ChatGptWords::LAPSED,
            Self::Unfinished => ChatGptWords::UNFINISHED,
            Self::Reused => ChatGptWords::REUSED,
            Self::Disconnected => ChatGptWords::DISCONNECTED,
        }
    }
}

/// Somebody was signed in, and has to sign in again.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(test, derive(TS), ts(export, export_to = "chatgpt_tokens.ts"))]
pub struct SignInAgain {
    pub reason: SignInOver,
    /// What to show for it.
    pub text: String,
}

impl From<SignInOver> for SignInAgain {
    fn from(reason: SignInOver) -> Self {
        Self {
            reason,
            text: reason.text().to_owned(),
        }
    }
}

/// Parameters of `chatgpt.set_enabled`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
#[cfg_attr(test, derive(TS), ts(export, export_to = "chatgpt_tokens.ts"))]
pub struct SetChatGptPlan {
    pub enabled: bool,
}

/// The answer of `chatgpt.set_enabled`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(test, derive(TS), ts(export, export_to = "chatgpt_tokens.ts"))]
pub struct ChatGptPlanEnabled {
    pub enabled: bool,
}

/// What OpenAI said to a sign-out.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
#[cfg_attr(test, derive(TS), ts(export, export_to = "chatgpt_tokens.ts"))]
pub enum Revocation {
    /// It ended the connection.
    Confirmed,
    /// Nothing that Goober could take for a yes, or nothing yet.
    Unconfirmed,
    /// It was not asked, because nobody was signed in.
    Nobody,
}

/// The answer of `chatgpt.sign_out`. Whatever it says, Goober does not use the
/// sign-in any more.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(test, derive(TS), ts(export, export_to = "chatgpt_tokens.ts"))]
pub struct SignedOut {
    pub revocation: Revocation,
    /// False when the Keychain did not let Goober delete the sign-in, or has
    /// not answered yet.
    pub cleared: bool,
    /// What to show for it.
    pub text: String,
}

impl SignedOut {
    pub fn new(revocation: Revocation, cleared: bool) -> Self {
        let said = match revocation {
            Revocation::Confirmed => ChatGptWords::REVOKED,
            Revocation::Unconfirmed => ChatGptWords::NOT_REVOKED,
            Revocation::Nobody => ChatGptWords::NOBODY,
        };
        let text = match cleared {
            true => said.to_owned(),
            false => format!("{said} {}", ChatGptWords::NOT_CLEARED),
        };
        Self {
            revocation,
            cleared,
            text,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const ALL: [&str; 14] = [
        ChatGptWords::LAPSED,
        ChatGptWords::UNFINISHED,
        ChatGptWords::REUSED,
        ChatGptWords::DISCONNECTED,
        ChatGptWords::NOT_SAVED,
        ChatGptWords::REVOKED,
        ChatGptWords::NOT_REVOKED,
        ChatGptWords::NOBODY,
        ChatGptWords::NOT_CLEARED,
        ChatGptWords::OFF,
        ChatGptWords::SIGNED_OUT,
        ChatGptWords::UNREACHABLE,
        ChatGptWords::KEYCHAIN,
        ChatGptWords::TROUBLE,
    ];

    #[test]
    fn chatgpt_sentences_are_in_the_document_and_have_no_codes() {
        let document = include_str!("../../../docs/CHATGPT.md");
        for sentence in ALL {
            assert!(document.contains(sentence), "{sentence}");
            assert!(sentence.ends_with('.'), "{sentence}");
            for code in ["_", "401", "token", "error", "OAuth", "revocation"] {
                assert!(!sentence.contains(code), "{code} in {sentence}");
            }
        }
    }

    #[test]
    fn whoever_has_to_sign_in_again_reads_why_and_what_to_do() {
        for over in [
            SignInOver::Lapsed,
            SignInOver::Unfinished,
            SignInOver::Reused,
            SignInOver::Disconnected,
        ] {
            let text = SignInAgain::from(over).text;
            assert!(text.contains("Sign in with ChatGPT again"), "{text}");
            assert!(text.contains("Your chats are still here"), "{text}");
        }
        assert!(ChatGptWords::NOT_SAVED.contains("You may have to sign in again after a restart"));
    }

    #[test]
    fn a_sign_out_says_what_it_could_not_do() {
        let done = SignedOut::new(Revocation::Confirmed, true);
        assert_eq!(done.text, ChatGptWords::REVOKED);
        let neither = SignedOut::new(Revocation::Unconfirmed, false);
        assert!(neither.text.contains("could not confirm"));
        assert!(neither.text.contains("Keychain didn't let Goober delete"));
    }
}
