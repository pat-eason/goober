//! Reading decisions.

use std::collections::HashSet;

use goober_protocol::decisions::{
    Decided, Decision, DecisionAnswer, DecisionBlock, DecisionBuild, DecisionList, DecisionOpinion,
    DecisionOutcome, DecisionRef, DecisionState, DecisionTold, DecisionWriter, DecisionWriterKind,
    ListDecisionBlocks, ListDecisions, ListPastDecisions, PastDecisionState,
};
use goober_protocol::inbox::{InboxKind, InboxLater};
use goober_protocol::tasks::{OutsideScope, PlanScope};
use goober_protocol::threads::ThreadStatus;
use goober_protocol::workspace::{Limits, Page, StoredText, Versioned};
use goober_store::{Id, InboxVersion, Row, StoreError};
use goober_tasks::decisions::{self, Found, key};
use goober_text::{has_hidden, visible};

use super::tell::STILL_TRUE;
use super::words::below;
use super::{DecisionError, Decisions, no_decision};
use crate::services::chat::now_ms;
use crate::services::tasks::{check_scope, start_of};
use crate::services::threads::session_state;
use crate::services::waiting::still_put_off;
use crate::services::workspace::{Rows, Window, some_text, text, versioned};

/// Who wrote something, from three columns: the kind, the agent, the pairing.
pub(in crate::services) fn writer(row: &Row<'_>, at: usize) -> rusqlite::Result<DecisionWriter> {
    let kind: String = row.get(at)?;
    Ok(written_by(&kind, row.get(at + 1)?, row.get(at + 2)?))
}

fn written_by(kind: &str, agent_id: Option<String>, pairing_id: Option<String>) -> DecisionWriter {
    DecisionWriter {
        // The schema allows no other. A later one was not the user.
        kind: DecisionWriterKind::from_name(kind).unwrap_or(DecisionWriterKind::Outside),
        agent_id,
        pairing_id,
    }
}

/// Text as somebody gets to read it: each character that nobody would see is
/// written out.
pub(in crate::services) fn shown(text: StoredText) -> StoredText {
    match text {
        StoredText::Text(text) => StoredText::Text(visible(&text, "").into_owned()),
        StoredText::Purged => StoredText::Purged,
    }
}

/// An answer as the query below has it: its position, its text, who wrote it by
/// kind, agent and pairing, and whose idea they say it is.
type Answer = (
    u32,
    Option<String>,
    String,
    Option<String>,
    Option<String>,
    Option<String>,
);

/// The last message that told the agents, if they are told how it is now: its id,
/// its session and thread, whether it waits, and the agents there.
type Told = (String, String, Option<String>, u32, Vec<String>);

/// A build that was given a decision: the run and its session, when its program is
/// known to have begun, and the state of the run.
type Build = (String, Option<String>, Option<i64>, String);

/// How many builds a decision is shown with.
const BUILDS: u32 = 20;

fn decision_sql(rest: &str) -> String {
    format!(
        "SELECT d.id, d.project_id, d.number, d.state, d.current_revision,
           v.question_content_id, q.body, v.written_by, v.agent_id, v.pairing_id,
           v.recommended_position, v.why_content_id, w.body,
           (SELECT json_group_array(json_array(o.position, a.body, o.written_by, o.agent_id,
              o.pairing_id, o.named_agent_id) ORDER BY o.position)
            FROM decision_option AS o LEFT JOIN content AS a ON a.id = o.text_content_id
            WHERE o.decision_id = d.id AND o.revision = d.current_revision),
           d.decided_position, chosen.ts, d.plan_session_id, d.session_id, d.thread_id,
           thread.status, d.source_message_id, d.set_aside_seq IS NOT NULL,
           (SELECT iif({STILL_TRUE},
              json_array(t.message_id, m.session_id, m.thread_id, m.state = 'queued',
              json((SELECT json_group_array(h.agent_id ORDER BY h.position)
               FROM session_agent AS h JOIN agent AS a ON a.id = h.agent_id AND a.archived = 0
               WHERE h.session_id = m.session_id))), NULL)
            FROM decision_told AS t JOIN message AS m ON m.id = t.message_id AND m.purged = 0
            WHERE t.decision_id = d.id ORDER BY t.created_seq DESC LIMIT 1),
           l.version, l.put_off_ts, l.until_ts,
           (SELECT json_group_array(json_array(b.coding_run_id, b.session_id, b.started_seq,
                b.state) ORDER BY b.created_seq DESC, b.coding_run_id)
            FROM (SELECT g.coding_run_id, iif(s.id IS NULL, r.session_id, s.plan_session_id)
                AS session_id, g.created_seq, k.started_seq, r.state
              FROM decision_asked AS g JOIN coding_run AS r ON r.id = g.coding_run_id
                LEFT JOIN task_kickoff AS k ON k.coding_run_id = r.id AND k.send_id IS g.send_id
                LEFT JOIN review_send AS s ON s.id = g.send_id
              WHERE g.decision_id = d.id AND s.state IS NOT 'queued'
              ORDER BY g.created_seq DESC, g.coding_run_id LIMIT {BUILDS}) AS b),
           made.ts, d.updated_seq, d.after_reading
         FROM decision AS d
           JOIN decision_version AS v ON v.decision_id = d.id AND v.revision = d.current_revision
           LEFT JOIN content AS q ON q.id = v.question_content_id
           LEFT JOIN content AS w ON w.id = v.why_content_id
           LEFT JOIN thread ON thread.id = d.thread_id
           LEFT JOIN inbox_later AS l ON l.kind = '{later}' AND l.about = d.id
           JOIN events AS made ON made.seq = d.created_seq
           LEFT JOIN events AS chosen ON chosen.seq = d.decided_seq
         {rest}",
        later = InboxKind::DecisionOpen.as_str(),
    )
}

/// With the number of the event that changed it last.
fn decision(row: &Row<'_>) -> rusqlite::Result<(i64, Decision)> {
    let id: String = row.get(0)?;
    let revision: u32 = row.get(4)?;
    let state: String = row.get(3)?;
    // The schema allows no other, and a later one does not wait.
    let state = DecisionState::from_name(&state).unwrap_or(DecisionState::Dropped);

    let mut hidden = false;
    let mut show = |text: StoredText| {
        hidden |= matches!(&text, StoredText::Text(text) if has_hidden(text));
        shown(text)
    };
    let question = show(some_text(row, 5, 6)?);
    let why = text(row, 11, 12)?.map(&mut show);
    let answers: String = row.get(13)?;
    // Without answers there is nothing that could be chosen by mistake.
    let answers: Vec<Answer> = serde_json::from_str(&answers).unwrap_or_default();
    let answers = answers
        .into_iter()
        .map(
            |(position, body, kind, agent, pairing, named)| DecisionAnswer {
                position,
                text: show(body.map_or(StoredText::Purged, StoredText::Text)),
                written_by: written_by(&kind, agent, pairing),
                named_agent_id: named,
            },
        )
        .collect();

    let decided = row.get::<_, Option<u32>>(14)?.zip(row.get(15)?);
    let status: Option<String> = row.get(19)?;
    let told: Option<String> = row.get(22)?;
    let told = told.and_then(|it| serde_json::from_str::<Told>(&it).ok());
    let version = row.get::<_, Option<String>>(23)?;
    let builds: String = row.get(26)?;
    let builds: Vec<Build> = serde_json::from_str(&builds).unwrap_or_default();
    let decision = Decision {
        project_id: row.get(1)?,
        number: row.get(2)?,
        state,
        revision,
        question,
        asked_by: writer(row, 7)?,
        answers,
        opinion: row
            .get::<_, Option<u32>>(10)?
            .map(|take| DecisionOpinion { take, why }),
        has_hidden: hidden,
        decided: decided.map(|(position, at)| Decided { position, at }),
        plan_session_id: row.get(16)?,
        session_id: row.get(17)?,
        thread_id: row.get(18)?,
        thread_status: status.as_deref().and_then(ThreadStatus::from_name),
        message_id: row.get(20)?,
        set_aside: row.get(21)?,
        told: told.map(
            |(message_id, session_id, thread_id, waits, agent_ids)| DecisionTold {
                message_id,
                session_id,
                thread_id,
                agent_ids,
                waits: waits != 0,
            },
        ),
        later: match version {
            Some(version) if state == DecisionState::Open => {
                let later = InboxLater {
                    since: row.get(24)?,
                    until: row.get(25)?,
                };
                let is = Id::parse(&id).ok().map(|id| version_of(&id, revision));
                is.and_then(|is| still_put_off(&is, &version, later, now_ms()))
            }
            _ => None,
        },
        builds: builds
            .into_iter()
            .map(|(run_id, session_id, started, state)| DecisionBuild {
                run_id,
                session_id,
                start: start_of(started.is_some(), &state),
            })
            .collect(),
        created_at: row.get(27)?,
        after_reading: row.get(29)?,
        id,
    };
    Ok((row.get(28)?, decision))
}

/// What the user decides on, for the inbox: the decision, and the revision,
/// which never says anything else than it did.
pub(in crate::services) fn version_of(id: &Id, revision: u32) -> InboxVersion {
    InboxVersion::default().id(id).number(revision.into())
}

pub(super) fn parse(id: &str) -> Result<Id, DecisionError> {
    Id::parse(id).map_err(|_| no_decision())
}

pub(in crate::services) fn find(db: &impl Rows, id: &Id) -> Result<Decision, DecisionError> {
    let sql = decision_sql("WHERE d.id = ?1");
    let found = db.one(&sql, [id.as_str()], |row| Ok(decision(row)?.1))?;
    found.ok_or_else(no_decision)
}

/// The decisions `d` in a scope, as a condition that is true or false and uses
/// `?1`, and what that is. One without a plan is in none, wherever it was asked.
fn within(scope: &PlanScope) -> (&'static str, Option<&str>) {
    match scope {
        PlanScope::Session(id) => ("d.plan_session_id IS ?1", Some(id)),
        PlanScope::None => ("d.plan_session_id IS ?1", None),
        PlanScope::All => ("?1 IS NULL", None),
    }
}

fn list(db: &impl Rows, project: &str, scope: &PlanScope) -> Result<DecisionList, DecisionError> {
    let (within, plan) = within(scope);
    let sql = decision_sql(&format!(
        "WHERE {within} AND d.project_id = ?2 AND d.state = 'open' ORDER BY d.number LIMIT ?3"
    ));
    let open = db.rows(&sql, (plan, project, Limits::PAGE), |row| {
        Ok(decision(row)?.1)
    })?;
    let counts = db.one(
        &format!(
            "SELECT count(*) FILTER (WHERE {within} AND d.state = 'decided'),
               count(*) FILTER (WHERE {within} AND d.state = 'dropped'),
               count(d.plan_session_id) FILTER (WHERE NOT ({within}) AND d.state = 'open'),
               count(*) FILTER (WHERE NOT ({within}) AND d.state = 'open'
                 AND d.plan_session_id IS NULL)
             FROM decision AS d WHERE d.project_id = ?2"
        ),
        (plan, project),
        |row| {
            let outside = OutsideScope {
                other_sessions: row.get(2)?,
                no_session: row.get(3)?,
            };
            Ok((row.get(0)?, row.get(1)?, outside))
        },
    )?;
    let (decided, dropped, outside_scope) = counts.unwrap_or_default();
    Ok(DecisionList {
        open,
        decided,
        dropped,
        outside_scope,
    })
}

impl Decisions {
    /// What waits for the user in a plan, or in all of a project.
    pub async fn list(
        &self,
        params: ListDecisions,
    ) -> Result<Versioned<DecisionList>, DecisionError> {
        self.read(move |r| {
            check_scope(r, &params.project_id, &params.scope)?;
            versioned(r, list(r, &params.project_id, &params.scope)?)
        })
        .await
    }

    /// What is decided or dropped, the latest first.
    pub async fn past(&self, params: ListPastDecisions) -> Result<Page<Decision>, DecisionError> {
        let window = Window::new(params.after, params.limit);
        let state = match params.state {
            PastDecisionState::Decided => DecisionState::Decided,
            PastDecisionState::Dropped => DecisionState::Dropped,
        };
        self.read(move |r| {
            check_scope(r, &params.project_id, &params.scope)?;
            let (within, plan) = within(&params.scope);
            // No event changes two decisions, so there are no two with the same
            // number here. A move changes no `updated_seq`: what is decided was
            // not decided later because of it.
            let sql = decision_sql(&format!(
                "WHERE {within} AND d.project_id = ?2 AND d.state = ?3 AND d.updated_seq < ?4
                 ORDER BY d.updated_seq DESC LIMIT ?5"
            ));
            let (project, state) = (&params.project_id, state.as_str());
            let of = (plan, project, state, window.before(), window.rows());
            let found = r.rows(&sql, of, decision)?;
            window.page(r, found)
        })
        .await
    }

    pub async fn decision(&self, id: String) -> Result<Versioned<Decision>, DecisionError> {
        let id = parse(&id)?;
        self.read(move |r| versioned(r, find(r, &id)?)).await
    }

    /// The messages of a session that asked something at their end.
    pub async fn blocks(
        &self,
        params: ListDecisionBlocks,
    ) -> Result<Page<DecisionBlock>, DecisionError> {
        let window = Window::new(params.after, params.limit);
        let session = Id::parse(&params.session_id)
            .map_err(|_| DecisionError::refused("session_not_found", "there is no such session"))?;
        self.read(move |r| {
            session_state(r, &session)?;
            let found = r.rows(
                "SELECT b.created_seq, b.message_id, m.thread_id, b.outcome, d.id, d.number,
                   d.state, iif(b.outcome = 'repeated', c.body, NULL)
                 FROM decision_block AS b JOIN message AS m ON m.id = b.message_id
                   LEFT JOIN decision AS d ON d.id = b.decision_id
                   LEFT JOIN content AS c ON c.id = m.body_content_id
                 WHERE m.session_id = ?1 AND b.created_seq > ?2
                 ORDER BY b.created_seq LIMIT ?3",
                (session.as_str(), window.after(), window.rows()),
                |row| {
                    let outcome: String = row.get(3)?;
                    let state: Option<String> = row.get(6)?;
                    let of = row.get::<_, Option<String>>(4)?.zip(row.get(5)?);
                    let of = of.map(|(id, number)| DecisionRef {
                        id,
                        number,
                        state: state
                            .as_deref()
                            .and_then(DecisionState::from_name)
                            .unwrap_or(DecisionState::Dropped),
                    });
                    // The schema allows no other.
                    let outcome =
                        DecisionOutcome::from_name(&outcome).unwrap_or(DecisionOutcome::Unreadable);
                    let block = DecisionBlock {
                        message_id: row.get(1)?,
                        thread_id: row.get(2)?,
                        outcome,
                        says: below(outcome, of.as_ref()),
                        decision: of,
                        other_answers: Vec::new(),
                    };
                    let body = row.get::<_, Option<String>>(7)?;
                    Ok((row.get::<_, i64>(0)?, block, body))
                },
            )?;
            let found = found.into_iter().map(|(seq, mut block, body)| {
                if let (Some(of), Some(body)) = (&block.decision, body) {
                    block.other_answers = other_answers(r, &of.id, &body)?;
                }
                Ok((seq, block))
            });
            window.page(r, found.collect::<Result<_, StoreError>>()?)
        })
        .await
    }
}

/// The answers in a message that asked again what the project had been asked,
/// without those that the decision has now. None when the decision says nothing
/// any more: it was deleted, and so is what repeats it here.
fn other_answers(db: &impl Rows, decision: &str, body: &str) -> Result<Vec<String>, StoreError> {
    let has = db.rows(
        "SELECT c.body FROM decision AS d
           JOIN decision_option AS o ON o.decision_id = d.id AND o.revision = d.current_revision
           JOIN content AS c ON c.id = o.text_content_id
         WHERE d.id = ?1",
        [decision],
        |row| Ok(key(&row.get::<_, String>(0)?)),
    )?;
    let has: HashSet<String> = has.into_iter().collect();
    let Some(Found::Block(block)) = decisions::read(body) else {
        return Ok(Vec::new());
    };
    if has.is_empty() {
        return Ok(Vec::new());
    }
    let answers = block.answers.into_iter().map(|it| it.text);
    Ok(answers
        .filter(|text| !has.contains(&key(text)))
        .map(|text| visible(&text, "").into_owned())
        .collect())
}
