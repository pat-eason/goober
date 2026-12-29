//! What the user does with a decision beside choosing an answer.
//!
//! Each command says what the user was shown, and does nothing when that is not
//! what there is now: then it is refused with `decision_stale`.

use serde::{Deserialize, Serialize};
#[cfg(test)]
use ts_rs::TS;

use crate::decisions::DecisionState;

/// Parameters of `decisions.change`: another answer than the one that counts now.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
#[cfg_attr(test, derive(TS), ts(export, export_to = "decisions_change.ts"))]
pub struct ChangeDecision {
    pub decision_id: String,
    /// The one that the user was shown.
    pub revision: u32,
    /// The position of the answer that was shown as the one that counts.
    pub from: u32,
    /// Which answer counts from now on. Either this or `own_text`, and never
    /// both. The same as `from` changes nothing, and is only good for somebody to
    /// go on with it.
    #[serde(default)]
    #[cfg_attr(test, ts(optional))]
    pub position: Option<u32>,
    /// What the user has written instead, as for `decisions.answer`.
    #[serde(default)]
    #[cfg_attr(test, ts(optional))]
    pub own_text: Option<String>,
    /// The agent that is to reply to it, as for `decisions.answer`.
    #[serde(default)]
    #[cfg_attr(test, ts(optional))]
    pub go_on_with: Option<String>,
}

/// Parameters of `decisions.reopen` and `decisions.drop`: a decision as it is on
/// the screen.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
#[cfg_attr(test, derive(TS), ts(export, export_to = "decisions_change.ts"))]
pub struct ShownDecision {
    pub decision_id: String,
    pub revision: u32,
    pub state: DecisionState,
    /// The position in its `decided`. Null when it has none.
    #[serde(deserialize_with = "Option::deserialize")]
    pub position: Option<u32>,
}

/// Parameters of `decisions.edit`: all of the new question. Only an open one can
/// be edited.
///
/// Send a text that the user has kept as it was shown. The engine finds out who
/// wrote it, and everything that it doesn't know is the user's.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
#[cfg_attr(test, derive(TS), ts(export, export_to = "decisions_change.ts"))]
pub struct EditDecision {
    pub decision_id: String,
    /// The one that the user was shown.
    pub revision: u32,
    /// One line of at most 200 characters, as each of the answers.
    pub question: String,
    /// Two to four in their new order. If there are five, the last one can stay
    /// as long as the user has written it.
    pub answers: Vec<String>,
}

/// Parameters of `decisions.add`: a question that the user writes themselves.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
#[cfg_attr(test, derive(TS), ts(export, export_to = "decisions_change.ts"))]
pub struct AddDecision {
    pub project_id: String,
    /// The open session whose plan it goes into, and whose agents are told the
    /// answer. Null for none: then no agent is told.
    #[serde(default)]
    #[cfg_attr(test, ts(optional))]
    pub session_id: Option<String>,
    /// One line of at most 200 characters, as each of the answers.
    pub question: String,
    /// Two to four.
    pub answers: Vec<String>,
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    /// All of what was shown has to be said, also that there was no answer.
    #[test]
    fn a_decision_is_named_as_it_was_shown() {
        let read = |value| serde_json::from_value::<ShownDecision>(value);
        let whole = json!({"decision_id": "d", "revision": 1, "state": "open", "position": null});
        assert!(read(whole.clone()).is_ok());
        for part in ["decision_id", "revision", "state", "position"] {
            let mut without = whole.clone();
            without.as_object_mut().expect("an object").remove(part);
            assert!(read(without).is_err(), "{part}");
        }
        for more in ["why", "actor", "own_text"] {
            let mut with = whole.clone();
            with[more] = json!("x");
            assert!(read(with).is_err(), "{more}");
        }
    }

    /// The answer that is to count no longer has to be said, and neither has who goes on
    /// with it.
    #[test]
    fn a_change_says_what_it_changes() {
        let read = |value| serde_json::from_value::<ChangeDecision>(value);
        let whole = json!({"decision_id": "d", "revision": 1, "from": 1, "position": 2});
        let plain = read(whole.clone()).expect("reads");
        assert_eq!((plain.own_text, plain.go_on_with), (None, None));
        let mut with = whole.clone();
        with["go_on_with"] = json!("a");
        assert_eq!(read(with).expect("reads").go_on_with.as_deref(), Some("a"));
        for part in ["decision_id", "revision", "from"] {
            let mut without = whole.clone();
            without.as_object_mut().expect("an object").remove(part);
            assert!(read(without).is_err(), "{part}");
        }
        for more in ["written_by", "actor"] {
            let mut with = whole.clone();
            with[more] = json!("x");
            assert!(read(with).is_err(), "{more}");
        }
    }

    /// Nobody can say whose words something is, or what somebody would take.
    #[test]
    fn what_is_written_is_only_text() {
        let edit = json!({"decision_id": "d", "revision": 1, "question": "q", "answers": ["a"]});
        assert!(serde_json::from_value::<EditDecision>(edit.clone()).is_ok());
        let add = json!({"project_id": "p", "question": "q", "answers": ["a"]});
        let added = serde_json::from_value::<AddDecision>(add.clone()).expect("reads");
        assert_eq!(added.session_id, None);
        for more in ["written_by", "agent_id", "opinion", "why", "actor"] {
            let (mut edit, mut add) = (edit.clone(), add.clone());
            edit[more] = json!("x");
            add[more] = json!("x");
            assert!(serde_json::from_value::<EditDecision>(edit).is_err());
            assert!(serde_json::from_value::<AddDecision>(add).is_err());
        }
    }
}
