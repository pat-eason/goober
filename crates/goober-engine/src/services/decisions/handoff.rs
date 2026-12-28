//! What a build is told of the decisions of a session, and how those are now that
//! a build was told.
//!
//! [`given`] is the only way from a decision to a coding tool. It leaves out what
//! the user did not choose, the reason and the opinion by never reading them.
//!
//! Whoever starts a build puts [`for_envelope`] into the text for the tool and
//! [`record`] into the event with the run, both of the same [`given`] and in one
//! transaction. When the program does not start they call [`not_started`].
//!
//! If the user has agreed to a preview it is the [`given`] of that preview, and in
//! the same transaction [`since_preview`] says whether that still holds.
//!
//! These rows are there before the program runs, so by themselves they do not say
//! that anybody was told. Whoever shows them says too what is known of the start.
//! [`sent`] reads them back for whoever puts the text together again.

use std::collections::BTreeSet;

use goober_protocol::decisions::{
    DecisionSince, DecisionState, DecisionThen, HandoffDecided, HandoffDecisions, HandoffOpen,
    RunDecision, RunDecisions, SentDecisions,
};
use goober_protocol::workspace::{StoredText, Versioned};
use goober_store::{Actor, Id, NewEvent, RowChange, StoreError, Value, WriteTx};
use goober_tasks::envelope::{self, Part};
use goober_tasks::limits;
use goober_text::visible;

use super::rows::{shown, writer};
use super::{DecisionError, Decisions};
use crate::bound::{Kind, same};
use crate::services::tasks::start_of;
use crate::services::threads::session_state;
use crate::services::workspace::{Rows, some_text, text, versioned};

/// What a build from the plan of this session is told, as it is now. A decision
/// without its text is none, and neither is one whose thread was let go.
pub fn given(db: &impl Rows, session: &Id) -> Result<HandoffDecisions, StoreError> {
    Ok(within_limit(all(db, session)?))
}

fn within_limit(mut all: HandoffDecisions) -> HandoffDecisions {
    let left_out = all.decided.len().saturating_sub(limits::DECIDED_FOR_BUILD);
    all.decided.truncate(limits::DECIDED_FOR_BUILD);
    all.left_out = u32::try_from(left_out).unwrap_or(u32::MAX);
    all
}

/// However many there are.
fn all(db: &impl Rows, session: &Id) -> Result<HandoffDecisions, StoreError> {
    let seen = |text: String| visible(&text, "").into_owned();
    let decided = db.rows(
        "SELECT d.id, d.number, d.current_revision, q.body, v.written_by, v.agent_id,
           v.pairing_id, a.body, o.written_by, o.agent_id, o.pairing_id, o.position,
           d.after_reading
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
                after_reading: row.get(12)?,
            })
        },
    )?;
    let open = db.rows(
        "SELECT d.id, d.number, d.current_revision, q.body, v.written_by, v.agent_id, v.pairing_id,
           d.after_reading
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
                after_reading: row.get(7)?,
            })
        },
    )?;
    Ok(HandoffDecisions {
        decided,
        open,
        left_out: 0,
    })
}

/// Whether what a preview held of the decisions of a session is how they are now.
/// To be asked in the transaction that starts the build. That one is told what the
/// preview held, and nothing else.
///
/// If the user has answered, changed, edited, opened again, dropped, moved or
/// deleted one of those, or let go of its thread, they agreed to something that is
/// over: that is `preview_stale`. What was asked after the preview, or came into
/// the plan, takes nothing back. The answer is what a new preview would have of
/// that, so that a screen can name it.
pub fn since_preview(
    db: &impl Rows,
    session: &Id,
    held: &HandoffDecisions,
) -> Result<HandoffDecisions, DecisionError> {
    let now = all(db, session)?;
    let is_now = versions(&now);
    for shown in versions(held) {
        same(Kind::Handoff, &Some(&shown), &is_now.get(&shown))?;
    }
    let held: BTreeSet<_> = versions(held).into_iter().map(|it| it.0).collect();
    let mut new = within_limit(now);
    new.decided.retain(|it| !held.contains(&*it.id));
    new.open.retain(|it| !held.contains(&*it.id));
    new.left_out = 0;
    Ok(new)
}

/// Each with its revision, and with the place of its answer if it is decided. A
/// revision never says anything else than it did.
fn versions(of: &HandoffDecisions) -> BTreeSet<(&str, u32, Option<u32>)> {
    let decided = of.decided.iter();
    let decided = decided.map(|it| (&*it.id, it.revision, Some(it.position)));
    let open = of.open.iter().map(|it| (&*it.id, it.revision, None));
    decided.chain(open).collect()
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

/// The rows that say that a run was given these, for the event that starts it or that
/// sends it this. They also say in which order: another answer changes that for the
/// next build.
pub fn record(
    run: &Id,
    send: Option<&Id>,
    given: &HandoffDecisions,
) -> Result<Vec<RowChange>, StoreError> {
    let decided = given.decided.iter().map(|it| {
        let decided = DecisionState::Decided.as_str();
        (&it.id, it.revision, decided, Some(it.position))
    });
    let open = given
        .open
        .iter()
        .map(|it| (&it.id, it.revision, DecisionState::Open.as_str(), None));
    let all = (1i64..).zip(decided.chain(open));
    all.map(|(place, (id, revision, then, position))| {
        Ok(RowChange::insert(
            "decision_asked",
            [
                ("coding_run_id", run.into()),
                ("decision_id", (&Id::parse(id)?).into()),
                ("send_id", send.into()),
            ],
            [
                ("revision", i64::from(revision).into()),
                ("state_then", then.into()),
                ("position", position.map(i64::from).into()),
                ("place", place.into()),
                ("created_seq", Value::SEQ),
            ],
        ))
    })
    .collect()
}

/// A decision as it stood in the text for a run.
struct Said {
    id: String,
    question: StoredText,
    /// None for one that was open.
    answer: Option<StoredText>,
}

/// What a run was given of the decisions, in the order of its text.
pub struct Sent(Vec<Said>);

impl Sent {
    /// The same as it was, for the text. What was deleted since is a placeholder.
    pub fn for_envelope(&self) -> Vec<envelope::Decision<'_>> {
        let all = self.0.iter().map(|it| envelope::Decision {
            id: &it.id,
            question: as_part(&it.question),
            answer: match &it.answer {
                Some(answer) => envelope::Answer::Decided(as_part(answer)),
                None => envelope::Answer::Open(Vec::new()),
            },
        });
        all.collect()
    }

    pub fn is_purged(&self) -> bool {
        self.0
            .iter()
            .any(|it| it.question == StoredText::Purged || it.answer == Some(StoredText::Purged))
    }
}

/// A text that was sent, for putting it together again.
pub fn as_part(text: &StoredText) -> Part<'_> {
    match text {
        StoredText::Text(text) => Part::Text(text),
        StoredText::Purged => Part::Purged,
    }
}

/// Read back what [`record`] has written down. None when that is not all of these
/// `count`, or when an earlier Goober did not say in which order they stood and
/// nobody can tell.
pub fn sent(
    db: &impl Rows,
    run: &str,
    send: Option<&str>,
    count: u32,
) -> Result<Option<Sent>, StoreError> {
    let found = db.rows(
        "SELECT g.place IS NOT NULL OR g.state_then <> 'decided', g.decision_id,
           v.question_content_id, q.body, g.state_then = 'decided', o.text_content_id, a.body
         FROM decision_asked AS g JOIN decision AS d ON d.id = g.decision_id
           JOIN decision_version AS v ON v.decision_id = g.decision_id AND v.revision = g.revision
           LEFT JOIN content AS q ON q.id = v.question_content_id
           LEFT JOIN decision_option AS o ON o.decision_id = g.decision_id
             AND o.revision = g.revision AND o.position = g.position
           LEFT JOIN content AS a ON a.id = o.text_content_id
         WHERE g.coding_run_id = ?1 AND g.send_id IS ?2
         ORDER BY g.place, g.state_then <> 'decided', d.number",
        (run, send),
        |row| {
            // As in `all`, or the text would say more often that something is hidden.
            let said = Said {
                id: row.get(1)?,
                question: shown(some_text(row, 2, 3)?),
                answer: match row.get(4)? {
                    true => Some(shown(some_text(row, 5, 6)?)),
                    false => None,
                },
            };
            Ok((row.get::<_, bool>(0)?, said))
        },
    )?;
    // The open ones have always been in the order of their numbers, after the others.
    let unknown = found.iter().filter(|(is_known, _)| !is_known).count();
    let is_whole = u32::try_from(found.len()) == Ok(count) && unknown < 2;
    let all = found.into_iter().map(|(_, said)| said).collect();
    Ok(is_whole.then_some(Sent(all)))
}

/// The program of this run did not start, or this send does not go, so it was given
/// nothing. To be called before the run is taken out of the database, which cannot be
/// done while something says what it was given.
pub fn not_started(tx: &mut WriteTx<'_>, run: &Id, send: Option<&Id>) -> Result<(), StoreError> {
    let given = tx.query(
        "SELECT decision_id FROM decision_asked WHERE coding_run_id = ?1 AND send_id IS ?2
         ORDER BY decision_id",
        (run.as_str(), send.map(Id::as_str)),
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
            ("send_id", send.into()),
        ];
        event = event.row(RowChange::delete("decision_asked", key));
    }
    tx.append(event)?;
    Ok(())
}

/// How a decision is now for a build that was given it, and in words. It goes by
/// what the build was told: the question, and the answer if there was one. Those
/// can be the same in a later revision, and at another place.
fn since(
    then: DecisionThen,
    now: DecisionState,
    is_same_question: bool,
    is_same_answer: bool,
) -> (DecisionSince, Option<&'static str>) {
    match (then, now) {
        (DecisionThen::Open, DecisionState::Open) if is_same_question => {
            (DecisionSince::Same, None)
        }
        (DecisionThen::Decided, DecisionState::Decided) if is_same_question && is_same_answer => {
            (DecisionSince::Same, None)
        }
        (DecisionThen::Open, DecisionState::Decided) if is_same_question => (
            DecisionSince::Decided,
            Some("It was open then and is decided now"),
        ),
        _ => (DecisionSince::Changed, Some("It has changed since")),
    }
}

/// A run's record of each decision, as it was started or as this send had it.
fn of_run(db: &impl Rows, run: &str, send: Option<&str>) -> Result<Vec<RunDecision>, StoreError> {
    db.rows(
        "SELECT d.id, d.number, v.question_content_id, q.body, g.state_then, d.state,
           o.text_content_id, a.body, n.text_content_id, b.body,
           coalesce(p.body = q.body, c.question_content_id = v.question_content_id),
           coalesce(b.body = a.body, n.text_content_id IS o.text_content_id)
         FROM decision_asked AS g JOIN decision AS d ON d.id = g.decision_id
           JOIN decision_version AS v ON v.decision_id = g.decision_id AND v.revision = g.revision
           JOIN decision_version AS c ON c.decision_id = d.id AND c.revision = d.current_revision
           LEFT JOIN content AS q ON q.id = v.question_content_id
           LEFT JOIN content AS p ON p.id = c.question_content_id
           LEFT JOIN decision_option AS o ON o.decision_id = g.decision_id
             AND o.revision = g.revision AND o.position = g.position
           LEFT JOIN content AS a ON a.id = o.text_content_id
           LEFT JOIN decision_option AS n ON d.state = 'decided' AND n.decision_id = d.id
             AND n.revision = d.current_revision AND n.position = d.decided_position
           LEFT JOIN content AS b ON b.id = n.text_content_id
         WHERE g.coding_run_id = ?1 AND g.send_id IS ?2
         ORDER BY d.number",
        (run, send),
        |row| {
            let then = match row.get::<_, String>(4)?.as_str() {
                "decided" => DecisionThen::Decided,
                _ => DecisionThen::Open,
            };
            let state: String = row.get(5)?;
            let state = DecisionState::from_name(&state).unwrap_or(DecisionState::Dropped);
            let (since, says) = since(then, state, row.get(10)?, row.get(11)?);
            Ok(RunDecision {
                id: row.get(0)?,
                number: row.get(1)?,
                question: shown(some_text(row, 2, 3)?),
                answer: text(row, 6, 7)?.map(shown),
                then,
                answer_now: text(row, 8, 9)?.map(shown),
                since,
                says: says.map(str::to_owned),
            })
        },
    )
}

/// Those of the plans that a run has got since it was started, the last one first.
fn sent_later(db: &impl Rows, run: &str) -> Result<Vec<SentDecisions>, StoreError> {
    let sends = db.rows(
        "SELECT s.id, k.started_seq IS NOT NULL, r.state FROM review_send AS s
           JOIN coding_run AS r ON r.id = s.run_id
           JOIN task_kickoff AS k ON k.send_id = s.id
         WHERE s.run_id = ?1 AND s.source = 'handoff' AND s.state = 'sent' AND k.decisions > 0
         ORDER BY s.sent_seq DESC",
        [run],
        |row| {
            let start = start_of(row.get(1)?, &row.get::<_, String>(2)?);
            Ok((row.get::<_, String>(0)?, start))
        },
    )?;
    let all = sends.into_iter().map(|(send_id, start)| {
        let decisions = of_run(db, run, Some(&send_id))?;
        Ok(SentDecisions {
            send_id,
            start,
            decisions,
        })
    });
    all.collect()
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
            let found = r.one(
                "SELECT k.started_seq IS NOT NULL, r.state FROM coding_run AS r
                   LEFT JOIN task_kickoff AS k ON k.coding_run_id = r.id AND k.send_id IS NULL
                 WHERE r.id = ?1",
                [&run],
                |row| Ok(start_of(row.get(0)?, &row.get::<_, String>(1)?)),
            )?;
            let start = found.ok_or_else(|| {
                DecisionError::refused("coding_run_not_found", "there is no such coding run")
            })?;
            let decisions = of_run(r, &run, None)?;
            let start = (!decisions.is_empty()).then_some(start);
            let value = RunDecisions {
                start,
                decisions,
                sent: sent_later(r, &run)?,
            };
            versioned(r, value)
        })
        .await
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn how_a_build_sees_a_decision_later() {
        use DecisionSince::{Changed, Same};
        use DecisionState::{Decided, Dropped, Open};
        let (open, decided) = (DecisionThen::Open, DecisionThen::Decided);
        // An open one has no answer, so that is the same as long as there is none.
        for (then, now, question, answer, expected) in [
            (open, Open, true, true, Same),
            (open, Open, false, true, Changed),
            (open, Decided, true, false, DecisionSince::Decided),
            (open, Decided, false, false, Changed),
            (open, Dropped, true, true, Changed),
            (decided, Decided, true, true, Same),
            (decided, Decided, true, false, Changed),
            (decided, Decided, false, true, Changed),
            (decided, Open, true, false, Changed),
            (decided, Dropped, true, false, Changed),
        ] {
            let (since, says) = since(then, now, question, answer);
            assert_eq!(since, expected, "{then:?} {now:?} {question} {answer}");
            assert_eq!(says.is_none(), since == DecisionSince::Same);
        }
    }
}
