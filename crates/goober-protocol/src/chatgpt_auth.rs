//! Signing in with ChatGPT, for chat agents on a ChatGPT plan.
//!
//! A sign-in begins with the notice: `chatgpt.sign_in_notice` gives its text and
//! a ticket, and `chatgpt.sign_in_start` takes the ticket once. So no sign-in can
//! begin without the notice having been asked for, by the app's own connection,
//! within the half hour before.
//!
//! `chatgpt.sign_in_start` answers with the address that the browser opens. It
//! holds the attempt's `state` and `nonce`, so only the app's main process may
//! call it, and it is never in an event or a log. Every other answer says no
//! more than whether there is an account, its name, and why the last sign-in
//! ended.

use serde::{Deserialize, Serialize};
#[cfg(test)]
use ts_rs::TS;
use zeroize::Zeroizing;

use crate::chatgpt_tokens::{SignInAgain, SignedOut};

/// What the user reads before signing in. The same sentences are in
/// `docs/SECURITY.md`, and a test compares them.
pub struct ChatGptNotice;

impl ChatGptNotice {
    pub const TRAINING: &'static str = "With a ChatGPT plan, OpenAI's settings for your ChatGPT account apply. Unless you opted out there, OpenAI may train on what your agents read, unlike with an API key.";
    pub const CREDITS: &'static str = "Usage comes from your ChatGPT plan or credits. Credits can be used if your account has some.";
    /// Where the user manages what apps may use of the plan.
    pub const USAGE_PAGE: &'static str = "https://chatgpt.com/settings/usage";
}

/// The answer of `chatgpt.sign_in_notice`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(test, derive(TS), ts(export, export_to = "chatgpt_auth.ts"))]
pub struct SignInNotice {
    /// Pass it to `chatgpt.sign_in_start`. Good once, for 30 minutes.
    pub ticket: String,
    pub training: String,
    pub credits: String,
    pub usage_page: String,
}

/// Parameters of `chatgpt.sign_in_start`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
#[cfg_attr(test, derive(TS), ts(export, export_to = "chatgpt_auth.ts"))]
pub struct SignInStart {
    pub ticket: String,
}

/// The answer of `chatgpt.sign_in_start`: the address for the browser. For the
/// app's main process only; it holds `state` and `nonce`. Overwritten when it
/// is dropped.
#[derive(Clone, PartialEq, Eq)]
#[cfg_attr(test, derive(TS), ts(export, export_to = "chatgpt_auth.ts"))]
pub struct SignInAddress {
    #[cfg_attr(test, ts(type = "string"))]
    pub address: Zeroizing<String>,
}

impl Serialize for SignInAddress {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        use serde::ser::SerializeStruct;
        let mut out = serializer.serialize_struct("SignInAddress", 1)?;
        out.serialize_field("address", self.address.as_str())?;
        out.end()
    }
}

impl std::fmt::Debug for SignInAddress {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("SignInAddress { .. }")
    }
}

/// Where the sign-in is.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
#[cfg_attr(test, derive(TS), ts(export, export_to = "chatgpt_auth.ts"))]
pub enum SignInPhase {
    SignedOut,
    /// The browser is open, and the engine waits for it.
    Waiting,
    SignedIn,
}

/// The answer of `chatgpt.sign_in_state`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(test, derive(TS), ts(export, export_to = "chatgpt_auth.ts"))]
pub struct SignInState {
    pub phase: SignInPhase,
    /// The account's name, or its email when it has none: text to show as it
    /// is, never markup, with hidden characters written out, at most 64
    /// characters. The one thing about the account that leaves the engine. Also
    /// there with `again`, when it says whose sign-in is over.
    pub account: Option<String>,
    /// With `signed_out`: somebody was signed in, and has to sign in again.
    pub again: Option<SignInAgain>,
    /// A sentence to show beside the account: something needs the user, and
    /// everything works for now.
    pub notice: Option<String>,
    /// How the last sign-out went, until somebody signs in or Goober restarts.
    pub signed_out: Option<SignedOut>,
    /// Why the last sign-in ended without an account, as a code of Goober's.
    pub error: Option<String>,
    /// A code of OpenAI's with it: 1 to 64 of `a-z 0-9 _ . -`, or `unknown`.
    pub provider_code: Option<String>,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn chatgpt_training_and_credits_notice_is_in_the_security_document() {
        let security = include_str!("../../../docs/SECURITY.md");
        for sentence in [ChatGptNotice::TRAINING, ChatGptNotice::CREDITS] {
            assert!(security.contains(sentence), "{sentence}");
        }
        assert!(security.contains(ChatGptNotice::USAGE_PAGE));
        for words in [ChatGptNotice::TRAINING, ChatGptNotice::CREDITS] {
            let lower = words.to_ascii_lowercase();
            assert!(
                !lower.contains("free") && !lower.contains("no extra"),
                "{words}"
            );
        }
    }
}

/// The answer of `chatgpt.sign_in_cancel`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(test, derive(TS), ts(export, export_to = "chatgpt_auth.ts"))]
pub struct SignInCancelled {
    /// False when no sign-in was open.
    pub cancelled: bool,
}
