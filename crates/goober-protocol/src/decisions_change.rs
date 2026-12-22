//! What the user does with a decision beside choosing an answer.
//!
//! Each command says what the user was shown, and does nothing when that is not
//! what there is now: then it is refused with `decision_stale`.

use serde::{Deserialize, Serialize};
#[cfg(test)]
use ts_rs::TS;

use crate::decisions::DecisionState;

/// Parameters of `decisions.drop`: a decision as it is on the screen.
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
}
