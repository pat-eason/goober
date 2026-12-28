//! What waits for the user.
//!
//! [`items`] is the only code that decides it. The mark on a tab, the marks of
//! the sidebar, the decision inbox and any count of what waits are made from what
//! it returns, so they cannot say different things.
//!
//! It says that something waits when a coding tool has reported a question, when
//! Goober itself has stopped the agents of a chat to ask, or when a decision is
//! open. Where a tool has not reported, that is told apart as `unsure`: calling
//! the user for nothing costs their trust in every later call. A plain terminal
//! is never in here, not even when it rings its bell. What is asked is not in
//! here either.
//!
//! What the user has put off is in here too, with [`Item::later`], because the
//! inbox lists it. It doesn't wait while it is put off, so nothing that marks or
//! counts may take it. [`still_put_off`] is the only code that decides whether it
//! is, by the version that the user saw and by one [`Clock`].

use std::collections::HashMap;
use std::sync::{Arc, Mutex, PoisonError};

use goober_protocol::inbox::{InboxKind, InboxLater};
use goober_protocol::work_layout::{TabKind, Unsure, UnsureWhy, Waiting, WaitingMark, WaitingWhy};
use goober_protocol::workspace::SessionState;
use goober_store::{Id, InboxVersion, StoreError};

use super::agents::{Agents, Asks, GOES_ON, began};
use super::chat::{Place, now_ms};
use super::decisions::{goes_on_in, version_of};
use super::workspace::Rows;

/// What time it is for everything that can be put off. Copies are the same clock.
#[derive(Debug, Clone, Default)]
pub(super) struct Clock(Arc<Mutex<Option<i64>>>);

impl Clock {
    pub(super) fn now(&self) -> i64 {
        let time = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        time.unwrap_or_else(now_ms)
    }

    /// Let it be another time, or the real one again.
    #[cfg(feature = "test-providers")]
    pub(super) fn set(&self, time: Option<i64>) {
        *self.0.lock().unwrap_or_else(PoisonError::into_inner) = time;
    }
}

/// Everything that the user has put off, as it is stored: a version of an item,
/// by what kind of thing it is and which one of them.
pub(super) struct PutOff(HashMap<(String, String), (String, InboxLater)>);

impl PutOff {
    pub(super) fn read(db: &impl Rows) -> Result<Self, StoreError> {
        let rows = db.rows(
            "SELECT kind, about, version, put_off_ts, until_ts FROM inbox_later",
            [],
            |row| {
                let later = InboxLater {
                    since: row.get(3)?,
                    until: row.get(4)?,
                };
                Ok(((row.get(0)?, row.get(1)?), (row.get(2)?, later)))
            },
        )?;
        Ok(Self(rows.into_iter().collect()))
    }

    /// Until when an item is put off, if it is.
    pub(super) fn of(
        &self,
        kind: InboxKind,
        about: Option<&Id>,
        version: &InboxVersion,
        now: i64,
    ) -> Option<InboxLater> {
        let about = about.map_or("", Id::as_str).to_owned();
        let (put_off, later) = self.0.get(&(kind.as_str().to_owned(), about))?;
        still_put_off(version, put_off, *later, now)
    }
}

/// Until when an item is put off, if it is. What was put off is one version of
/// it, so any other one is back at once.
pub(super) fn still_put_off(
    version: &InboxVersion,
    put_off: &str,
    later: InboxLater,
    now: i64,
) -> Option<InboxLater> {
    (version.as_str() == put_off && hides(later, now)).then_some(later)
}

/// What the question of a coding run is in the inbox. The number begins again
/// with each program, and each has a terminal of its own.
pub(super) fn version_of_asks(asks: &Asks) -> InboxVersion {
    InboxVersion::default()
        .id(&asks.terminal)
        .number(asks.number)
}

/// What agents that are held are in the inbox, by the code and the number of the
/// question. Each has a number of its own, and none is ever changed.
pub(super) fn held_as(burst: &Id, code: Option<&str>, question: u64) -> (InboxKind, InboxVersion) {
    let kind = match code {
        // The yes to usage credits is given in the chat only, but it is a yes.
        Some("ask_to_continue" | "plan_ask_to_continue" | "plan_usage_credits") => {
            InboxKind::BurstAsks
        }
        Some("daily_stop" | "plan_daily_stop") => InboxKind::BurstDayLimit,
        Some("plan_used_up") => InboxKind::PlanUsedUp,
        _ => InboxKind::BurstHeld,
    };
    (kind, InboxVersion::default().number(question).id(burst))
}

/// Something that waits, or of which nobody can say whether it does.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct Item {
    /// The tab that it belongs to, whether there is one or not. None for a
    /// decision that was asked in no conversation.
    pub(super) tab: Option<(TabKind, String)>,
    /// The session of a chat or thread. None for a coding run: its tab can be in
    /// any session of its project.
    pub(super) session: Option<String>,
    /// The burst that is held.
    pub(super) burst: Option<String>,
    pub(super) mark: WaitingMark,
    /// The user has put it off. It has no mark then, and no count has it.
    pub(super) later: Option<InboxLater>,
}

impl Item {
    /// Whether it counts as one that waits. One that nobody can tell of does
    /// not.
    pub(super) fn waits(&self) -> bool {
        self.later.is_none() && matches!(self.mark, WaitingMark::Waiting(_))
    }
}

/// All there is in a project, or in all of them, also what is put off.
///
/// This has to be the first thing that is asked of `db`: what is in memory has
/// to be read before the database, or a run that ends in between looks like one
/// that was left alone.
///
/// Where agents are held and a decision is open too, the agents come first.
pub(super) fn items(
    db: &impl Rows,
    agents: &Agents,
    project: Option<&str>,
    now: i64,
) -> Result<Vec<Item>, StoreError> {
    let mut reasons = agents.reasons();
    let of = |column| match project {
        Some(_) => format!("{column} = ?1"),
        None => "?1 IS NULL".to_owned(),
    };
    let runs = db.rows(
        &format!(
            "SELECT r.id, r.state, e.ts FROM coding_run AS r
               JOIN events AS e ON e.seq = {}
             WHERE {} AND {GOES_ON}",
            began(),
            of("r.project_id"),
        ),
        [project],
        |row| {
            let state: String = row.get(1)?;
            Ok((row.get::<_, String>(0)?, state, row.get::<_, i64>(2)?))
        },
    )?;
    if runs.iter().any(|(id, ..)| !reasons.contains_key(id)) {
        // One that has started since is there by now.
        for (id, reason) in agents.reasons() {
            reasons.entry(id).or_insert(reason);
        }
    }
    let put_off = PutOff::read(db)?;
    let mut items = Vec::new();
    for (id, state, since) in runs {
        let Some(mark) = run(&state, reasons.get(&id).map(Option::as_deref), since) else {
            continue;
        };
        let later = match (&mark, agents.asks(&id)) {
            (WaitingMark::Waiting(_), Some(asks)) => {
                let (kind, version) = (InboxKind::RunAsks, version_of_asks(&asks));
                put_off.of(kind, Some(&Id::parse(&id)?), &version, now)
            }
            _ => None,
        };
        items.push(Item {
            mark,
            tab: Some((TabKind::CodingRun, id)),
            session: None,
            burst: None,
            later,
        });
    }

    let held = db.rows(
        &format!(
            "SELECT b.session_id, b.thread_id, e.ts, b.id, b.question_code, b.question_seq
             FROM session AS s
               JOIN burst AS b ON b.session_id = s.id AND b.state = 'waiting'
               JOIN events AS e ON e.seq = b.question_seq
             WHERE s.kind = 'chat' AND {}",
            of("s.project_id"),
        ),
        [project],
        |row| {
            let place = (row.get::<_, String>(0)?, row.get::<_, Option<String>>(1)?);
            let question = (row.get::<_, Option<String>>(4)?, row.get::<_, i64>(5)?);
            let burst: String = row.get(3)?;
            Ok((place, burst, question, row.get(2)?))
        },
    )?;
    for ((session, thread), burst, (code, question), since) in held {
        let id = Id::parse(&burst)?;
        let (kind, version) = held_as(&id, code.as_deref(), question.unsigned_abs());
        items.push(Item {
            tab: Some(tab(&session, thread)),
            session: Some(session),
            burst: Some(burst),
            mark: WaitingMark::Waiting(Waiting {
                why: WaitingWhy::BurstAsks,
                since,
            }),
            later: put_off.of(kind, Some(&id), &version, now),
        });
    }

    items.extend(
        open_decisions(db, project, &put_off, now)?
            .into_iter()
            .map(|it| {
                let session = it.place.as_ref().map(|it| it.session.to_string());
                let thread = it.place.and_then(|it| it.thread);
                Item {
                    tab: session
                        .as_ref()
                        .map(|session| tab(session, thread.map(|it| it.to_string()))),
                    session,
                    burst: None,
                    mark: WaitingMark::Waiting(Waiting {
                        why: WaitingWhy::DecisionOpen,
                        since: it.since,
                    }),
                    later: it.later,
                }
            }),
    );
    Ok(items)
}

/// The tab of a conversation.
fn tab(session: &str, thread: Option<String>) -> (TabKind, String) {
    match thread {
        Some(thread) => (TabKind::Thread, thread),
        None => (TabKind::Session, session.to_owned()),
    }
}

/// A decision that the user has not made.
pub(super) struct OpenDecision {
    pub(super) id: Id,
    pub(super) revision: u32,
    pub(super) project: String,
    /// When it was asked, or when the user opened it again.
    pub(super) since: i64,
    /// Where it was asked, or where that conversation goes on by now. None for
    /// one that was asked in no conversation.
    pub(super) place: Option<Place>,
    /// It does not wait while the user has put it off.
    pub(super) later: Option<InboxLater>,
}

/// The open decisions of all projects, also what is put off.
///
/// One that was asked in a closed session waits there until that is opened
/// again, as suggested tasks do. One whose question was deleted asks nothing.
pub(super) fn decisions(db: &impl Rows, now: i64) -> Result<Vec<OpenDecision>, StoreError> {
    open_decisions(db, None, &PutOff::read(db)?, now)
}

fn open_decisions(
    db: &impl Rows,
    project: Option<&str>,
    put_off: &PutOff,
    now: i64,
) -> Result<Vec<OpenDecision>, StoreError> {
    let open = db.rows(
        // One that was opened again has waited since then.
        "SELECT d.id, d.current_revision, d.project_id, asked.ts, d.session_id, d.thread_id
         FROM decision AS d
           JOIN project AS p ON p.id = d.project_id AND p.state = 'open'
           JOIN decision_version AS v ON v.decision_id = d.id AND v.revision = d.current_revision
           JOIN content AS q ON q.id = v.question_content_id
           JOIN events AS asked ON asked.seq = coalesce((SELECT max(e.seq) FROM events AS e
             WHERE e.entity_type = 'decision' AND e.entity_id = d.id
               AND e.kind = 'decision.reopened'), d.created_seq)
         WHERE d.state = 'open' AND (?1 IS NULL OR d.project_id = ?1)
         ORDER BY asked.seq",
        [project],
        |row| {
            let asked_in: (Option<String>, Option<String>) = (row.get(4)?, row.get(5)?);
            let (id, project): (String, String) = (row.get(0)?, row.get(2)?);
            Ok((id, row.get(1)?, project, row.get(3)?, asked_in))
        },
    )?;
    let mut found = Vec::new();
    for (id, revision, project, since, (session, thread)) in open {
        let place = match session {
            Some(session) => goes_on_in(db, &session, thread.as_deref())?,
            None => None,
        };
        if let Some(place) = &place
            && !is_open(db, &place.session)?
        {
            continue;
        }
        let id = Id::parse(&id)?;
        let version = version_of(&id, revision);
        found.push(OpenDecision {
            later: put_off.of(InboxKind::DecisionOpen, Some(&id), &version, now),
            id,
            revision,
            project,
            since,
            place,
        });
    }
    Ok(found)
}

fn is_open(db: &impl Rows, session: &Id) -> Result<bool, StoreError> {
    let state = "SELECT state FROM session WHERE id = ?1";
    let state = db.one(state, [session.as_str()], |row| row.get::<_, String>(0))?;
    Ok(state.as_deref() == Some(SessionState::Open.as_str()))
}

/// Whether the time has not come yet until which something is put off. A clock
/// that was set back, to before that was done, hides nothing: it could take years
/// until it is there again.
fn hides(later: InboxLater, now: i64) -> bool {
    later
        .until
        .is_none_or(|until| (later.since..until).contains(&now))
}

/// What to say about a coding run that has not ended. `live` is why it is in its
/// state, as [`Agents::reasons`] has it, and None when the engine has no program
/// for it.
fn run(state: &str, live: Option<Option<&str>>, since: i64) -> Option<WaitingMark> {
    let why = match live {
        // It is in the database a moment before its program is there.
        None if state == "starting" => return None,
        None => UnsureWhy::NotLive,
        Some(None) => return None,
        // Its question is in memory a moment before its state is stored, and
        // only then is it known since when it asks. An event tells of that.
        Some(Some("question")) if state != "needs_you" => return None,
        Some(Some("question")) => {
            let why = WaitingWhy::RunAsks;
            return Some(WaitingMark::Waiting(Waiting { why, since }));
        }
        Some(Some("not_reported")) => UnsureWhy::NotReported,
        Some(Some("silent")) => UnsureWhy::Silent,
        Some(Some("stopped")) => UnsureWhy::Stopped,
        Some(Some(_)) => UnsureWhy::Untracked,
    };
    Some(WaitingMark::Unsure(Unsure { why }))
}

#[cfg(test)]
mod tests {
    use goober_agents::status::Reason;

    use super::*;

    #[test]
    fn put_off_until_its_time() {
        let since = 1_000;
        let until = |until| InboxLater { since, until };
        for (now, hidden) in [(999, false), (1_000, true), (1_999, true), (2_000, false)] {
            assert_eq!(hides(until(Some(2_000)), now), hidden, "{now}");
        }
        assert!(hides(until(None), 5_000_000) && hides(until(None), 0));
    }

    #[test]
    fn only_a_question_waits() {
        for (reason, says) in [
            (Reason::NotReported, UnsureWhy::NotReported),
            (Reason::Silent, UnsureWhy::Silent),
            (Reason::Stopped, UnsureWhy::Stopped),
            (Reason::Untracked, UnsureWhy::Untracked),
        ] {
            for state in ["starting", "working", "needs_you", "unknown"] {
                let mark = run(state, Some(Some(reason.as_str())), 7);
                assert_eq!(mark, Some(WaitingMark::Unsure(Unsure { why: says })));
            }
        }
        let question = Some(Some(Reason::Question.as_str()));
        let why = WaitingWhy::RunAsks;
        let waiting = WaitingMark::Waiting(Waiting { why, since: 7 });
        assert_eq!(run("needs_you", question, 7), Some(waiting));
        assert_eq!(run("working", question, 7), None);
    }

    #[test]
    fn one_that_says_nothing_has_no_mark() {
        for state in ["idle", "working", "done", "errored", "working_background"] {
            assert_eq!(run(state, Some(None), 7), None);
        }
        assert_eq!(run("starting", None, 7), None, "its program is on its way");
        let why = UnsureWhy::NotLive;
        assert_eq!(
            run("working", None, 7),
            Some(WaitingMark::Unsure(Unsure { why }))
        );
    }
}
