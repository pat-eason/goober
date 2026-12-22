//! What a build is told of the decisions of a session, and how those are now that
//! a build was told.
//!
//! [`given`] is the only way from a decision to a coding tool. It leaves out what
//! the user did not choose, the reason and the opinion by never reading them.
//!
//! Whoever starts a build puts [`for_envelope`] into the text for the tool and
//! [`record`] into the event with the run, both of the same [`given`] and in one
//! transaction. When the program does not start they call [`not_started`].

use goober_protocol::decisions::{
    DecisionSince, DecisionState, DecisionThen, HandoffDecided, HandoffDecisions, HandoffOpen,
    RunDecision, RunDecisions,
};
use goober_protocol::workspace::Versioned;
use goober_store::{Actor, Id, NewEvent, RowChange, StoreError, Value, WriteTx};
use goober_tasks::envelope::{self, Part};
use goober_tasks::limits;
use goober_text::visible;

use super::rows::{shown, writer};
use super::{DecisionError, Decisions};
use crate::services::threads::session_state;
use crate::services::workspace::{Rows, some_text, text, versioned};

/// What a build from the plan of this session is told, as it is now. A decision
/// without its text is none, and neither is one whose thread was let go.
pub fn given(db: &impl Rows, session: &Id) -> Result<HandoffDecisions, StoreError> {
    let seen = |text: String| visible(&text, "").into_owned();
    let decided = db.rows(
        "SELECT d.id, d.number, d.current_revision, q.body, v.written_by, v.agent_id,
           v.pairing_id, a.body, o.written_by, o.agent_id, o.pairing_id, o.position
         FROM decision AS d
           JOIN decision_version AS v ON v.decision_id = d.id AND v.revision = d.current_revision
           JOIN decision_option AS o ON o.decision_id = d.id AND o.revision = d.current_revision
             AND o.position = d.decided_position
           JOIN content AS q ON q.id = v.question_content_id
           JOIN content AS a ON a.id = o.text_content_id
         WHERE d.plan_session_id = ?1 AND d.state = 'decided' AND d.set_aside_seq IS NULL
         ORDER BY d.decided_seq DESC",
        [session.as_str()],
        |row| {
            Ok(HandoffDecided {
                id: row.get(0)?,
                number: row.get(1)?,
                revision: row.get(2)?,
                question: seen(row.get(3)?),
                asked_by: writer(row, 4)?,
                answer: seen(row.get(7)?),
                answer_by: writer(row, 8)?,
                position: row.get(11)?,
            })
        },
    )?;
    let open = db.rows(
        "SELECT d.id, d.number, d.current_revision, q.body, v.written_by, v.agent_id, v.pairing_id
         FROM decision AS d
           JOIN decision_version AS v ON v.decision_id = d.id AND v.revision = d.current_revision
           JOIN content AS q ON q.id = v.question_content_id
         WHERE d.plan_session_id = ?1 AND d.state = 'open' ORDER BY d.number",
        [session.as_str()],
        |row| {
            Ok(HandoffOpen {
                id: row.get(0)?,
                number: row.get(1)?,
                revision: row.get(2)?,
                question: seen(row.get(3)?),
                asked_by: writer(row, 4)?,
            })
        },
    )?;
    let left_out = decided.len().saturating_sub(limits::DECIDED_FOR_BUILD);
    let mut decided = decided;
    decided.truncate(limits::DECIDED_FOR_BUILD);
    Ok(HandoffDecisions {
        decided,
        open,
        left_out: u32::try_from(left_out).unwrap_or(u32::MAX),
    })
}

/// The same for the text that is sent. An open question has no answers there.
pub fn for_envelope(given: &HandoffDecisions) -> Vec<envelope::Decision<'_>> {
    let decided = given.decided.iter().map(|it| envelope::Decision {
        id: &it.id,
        question: Part::Text(&it.question),
        answer: envelope::Answer::Decided(Part::Text(&it.answer)),
    });
    let open = given.open.iter().map(|it| envelope::Decision {
        id: &it.id,
        question: Part::Text(&it.question),
        answer: envelope::Answer::Open(Vec::new()),
    });
    decided.chain(open).collect()
}

/// The rows that say that a run was given these, for the event that starts it.
pub fn record(run: &Id, given: &HandoffDecisions) -> Result<Vec<RowChange>, StoreError> {
    let row = |id: &str, revision: u32, then: &'static str, position: Option<u32>| {
        Ok(RowChange::insert(
            "decision_asked",
            [
                ("coding_run_id", run.into()),
                ("decision_id", (&Id::parse(id)?).into()),
            ],
            [
                ("revision", i64::from(revision).into()),
                ("state_then", then.into()),
                ("position", position.map(i64::from).into()),
                ("created_seq", Value::SEQ),
            ],
        ))
    };
    let decided = given.decided.iter().map(|it| {
        let decided = DecisionState::Decided.as_str();
        row(&it.id, it.revision, decided, Some(it.position))
    });
    let open = given
        .open
        .iter()
        .map(|it| row(&it.id, it.revision, DecisionState::Open.as_str(), None));
    decided.chain(open).collect()
}

/// The program of this run did not start, so it was given nothing. To be called
/// before the run is taken out of the database, which cannot be done while
/// something says what it was given.
pub fn not_started(tx: &mut WriteTx<'_>, run: &Id) -> Result<(), StoreError> {
    let given = tx.query(
        "SELECT decision_id FROM decision_asked WHERE coding_run_id = ?1 ORDER BY decision_id",
        [run.as_str()],
        |row| row.get::<_, String>(0),
    )?;
    if given.is_empty() {
        return Ok(());
    }
    let mut event = NewEvent::new(Actor::System, "decisions.not_given", "coding_run", run);
    for decision in given {
        let key = [
            ("coding_run_id", run.into()),
            ("decision_id", (&Id::parse(&decision)?).into()),
        ];
        event = event.row(RowChange::delete("decision_asked", key));
    }
    tx.append(event)?;
    Ok(())
}

/// How a decision is now for a build that was given it, and in words.
fn since(
    (then, revision, position): (DecisionThen, u32, Option<u32>),
    (state, now_revision, now_position): (DecisionState, u32, Option<u32>),
) -> (DecisionSince, Option<&'static str>) {
    let is_same = revision == now_revision;
    match (then, state) {
        (DecisionThen::Open, DecisionState::Open) if is_same => (DecisionSince::Same, None),
        (DecisionThen::Decided, DecisionState::Decided) if is_same && position == now_position => {
            (DecisionSince::Same, None)
        }
        (DecisionThen::Open, DecisionState::Decided) if is_same => (
            DecisionSince::Decided,
            Some("It was open then and is decided now"),
        ),
        _ => (DecisionSince::Changed, Some("It has changed since")),
    }
}

/// A run's record of one decision.
fn of_run(db: &impl Rows, run: &str) -> Result<Vec<RunDecision>, StoreError> {
    db.rows(
        "SELECT d.id, d.number, v.question_content_id, q.body, g.state_then, g.revision,
           g.position, o.text_content_id, a.body, d.state, d.current_revision,
           d.decided_position, n.text_content_id, b.body
         FROM decision_asked AS g JOIN decision AS d ON d.id = g.decision_id
           JOIN decision_version AS v ON v.decision_id = g.decision_id AND v.revision = g.revision
           LEFT JOIN content AS q ON q.id = v.question_content_id
           LEFT JOIN decision_option AS o ON o.decision_id = g.decision_id
             AND o.revision = g.revision AND o.position = g.position
           LEFT JOIN content AS a ON a.id = o.text_content_id
           LEFT JOIN decision_option AS n ON d.state = 'decided' AND n.decision_id = d.id
             AND n.revision = d.current_revision AND n.position = d.decided_position
           LEFT JOIN content AS b ON b.id = n.text_content_id
         WHERE g.coding_run_id = ?1
         ORDER BY d.number",
        [run],
        |row| {
            let then = match row.get::<_, String>(4)?.as_str() {
                "decided" => DecisionThen::Decided,
                _ => DecisionThen::Open,
            };
            let state: String = row.get(9)?;
            let state = DecisionState::from_name(&state).unwrap_or(DecisionState::Dropped);
            let (since, says) = since(
                (then, row.get(5)?, row.get(6)?),
                (state, row.get(10)?, row.get(11)?),
            );
            Ok(RunDecision {
                id: row.get(0)?,
                number: row.get(1)?,
                question: shown(some_text(row, 2, 3)?),
                answer: text(row, 7, 8)?.map(shown),
                then,
                answer_now: text(row, 12, 13)?.map(shown),
                since,
                says: says.map(str::to_owned),
            })
        },
    )
}

impl Decisions {
    /// What a build from the plan of this session would be told now. Asks no
    /// model.
    pub async fn for_handoff(
        &self,
        session: String,
    ) -> Result<Versioned<HandoffDecisions>, DecisionError> {
        let id = Id::parse(&session)
            .map_err(|_| DecisionError::refused("session_not_found", "there is no such session"))?;
        self.read(move |r| {
            session_state(r, &id)?;
            versioned(r, given(r, &id)?)
        })
        .await
    }

    /// What a build was given, and how it is now.
    pub async fn of_run(&self, run: String) -> Result<Versioned<RunDecisions>, DecisionError> {
        self.read(move |r| {
            let there = "SELECT 1 FROM coding_run WHERE id = ?1";
            if r.one(there, [&run], |_| Ok(()))?.is_none() {
                return Err(DecisionError::refused(
                    "coding_run_not_found",
                    "there is no such coding run",
                ));
            }
            let decisions = of_run(r, &run)?;
            versioned(r, RunDecisions { decisions })
        })
        .await
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn how_a_build_sees_a_decision_later() {
        use DecisionState::{Decided, Dropped, Open};
        let open = (DecisionThen::Open, 1, None);
        let decided = (DecisionThen::Decided, 1, Some(2));
        for (then, now, expected) in [
            (open, (Open, 1, None), DecisionSince::Same),
            (open, (Decided, 1, Some(1)), DecisionSince::Decided),
            (open, (Dropped, 1, None), DecisionSince::Changed),
            (open, (Open, 2, None), DecisionSince::Changed),
            (open, (Decided, 2, Some(1)), DecisionSince::Changed),
            (decided, (Decided, 1, Some(2)), DecisionSince::Same),
            (decided, (Decided, 1, Some(1)), DecisionSince::Changed),
            (decided, (Decided, 2, Some(2)), DecisionSince::Changed),
            (decided, (Open, 1, None), DecisionSince::Changed),
            (decided, (Dropped, 1, Some(2)), DecisionSince::Changed),
        ] {
            let (since, says) = since(then, now);
            assert_eq!(since, expected, "{then:?} {now:?}");
            assert_eq!(says.is_none(), since == DecisionSince::Same);
        }
    }
}
