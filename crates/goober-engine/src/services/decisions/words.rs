//! What Goober says below a message that asked something at its end. It is the
//! only place where that is said, so a question that was not added bothers nobody
//! anywhere else.

use goober_protocol::decisions::{DecisionOutcome, DecisionRef, DecisionState};
use goober_tasks::limits;

/// What people call a decision. `#3` is a task.
pub(super) fn name(number: u32) -> String {
    format!("Decision {number}")
}

/// The line below the message. `of` is the decision that it asked, or that the
/// project had already.
pub(super) fn below(outcome: DecisionOutcome, of: Option<&DecisionRef>) -> String {
    let not_added = "A question here was not added";
    match (outcome, of) {
        (DecisionOutcome::Raised, Some(it)) => {
            let name = name(it.number);
            match it.state {
                DecisionState::Open => format!("{name} waits for your answer"),
                DecisionState::Decided => format!("You made {name}"),
                DecisionState::Dropped => format!("{name} needs no answer any more"),
            }
        }
        (DecisionOutcome::Repeated, Some(it)) => format!("Same question as {}", name(it.number)),
        (DecisionOutcome::TwoKinds, _) => {
            "A question and tasks in one message can't be read, so neither was added".to_owned()
        }
        (DecisionOutcome::ProjectFull, _) => format!(
            "{not_added}: {} decisions already wait in this project",
            limits::OPEN
        ),
        (DecisionOutcome::AgentFull, _) => format!(
            "{not_added}: {} decisions from this agent already wait",
            limits::OPEN_PER_AGENT
        ),
        (DecisionOutcome::AgentWaits, _) => format!(
            "{not_added}: this agent has asked {} since your last message",
            limits::RAISED_IN_A_ROW
        ),
        // The schema has a decision for each of the first two.
        (DecisionOutcome::Unreadable | DecisionOutcome::Raised | DecisionOutcome::Repeated, _) => {
            "A question here could not be read".to_owned()
        }
    }
}

/// The same for the assistant or a connected tool that asked something.
pub(super) fn to_caller(outcome: DecisionOutcome, of: Option<&DecisionRef>) -> String {
    match (outcome, of) {
        (DecisionOutcome::Raised, Some(it)) => format!(
            "This is {} now. It waits for the user, and nothing happens until they choose.",
            name(it.number)
        ),
        (DecisionOutcome::Repeated, Some(it)) => format!(
            "Not added: the project has this question already. It is {}.",
            name(it.number)
        ),
        (DecisionOutcome::ProjectFull, _) => format!(
            "Not added: {} decisions already wait in this project.",
            limits::OPEN
        ),
        (DecisionOutcome::AgentFull, _) => format!(
            "Not added: {} decisions from you already wait.",
            limits::OPEN_PER_AGENT
        ),
        (DecisionOutcome::AgentWaits, _) => format!(
            "Not added: you have asked {} since the user's last message.",
            limits::RAISED_IN_A_ROW
        ),
        // It comes in parts, so there are no two kinds in it.
        (
            DecisionOutcome::Unreadable
            | DecisionOutcome::TwoKinds
            | DecisionOutcome::Raised
            | DecisionOutcome::Repeated,
            _,
        ) => format!(
            "Not added: a decision is a question with 2 to {} different answers, each on one line \
             with at most {} characters and without a \"|\". A reason has at most {}.",
            limits::ANSWERS,
            limits::ANSWER,
            limits::WHY
        ),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn whoever_asked_is_told_in_words_too() {
        for outcome in DecisionOutcome::ALL {
            let (id, number, state) = (String::new(), 3, DecisionState::Open);
            for of in [None, Some(&DecisionRef { id, number, state })] {
                let says = to_caller(outcome, of);
                assert!(says.ends_with('.') && !says.contains('#'), "{says}");
            }
        }
    }

    #[test]
    fn every_line_is_a_sentence_and_names_a_decision_in_words() {
        let mut lines = Vec::new();
        for outcome in DecisionOutcome::ALL {
            for state in [
                DecisionState::Open,
                DecisionState::Decided,
                DecisionState::Dropped,
            ] {
                let id = String::new();
                let number = 3;
                lines.push(below(outcome, Some(&DecisionRef { id, number, state })));
            }
            lines.push(below(outcome, None));
        }
        lines.sort();
        lines.dedup();
        assert_eq!(
            lines,
            [
                "A question and tasks in one message can't be read, so neither was added",
                "A question here could not be read",
                "A question here was not added: 2 decisions from this agent already wait",
                "A question here was not added: 5 decisions already wait in this project",
                "A question here was not added: this agent has asked 5 since your last message",
                "Decision 3 needs no answer any more",
                "Decision 3 waits for your answer",
                "Same question as Decision 3",
                "You made Decision 3",
            ]
        );
    }
}
