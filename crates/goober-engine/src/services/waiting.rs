//! What waits for the user.
//!
//! [`items`] is the only code that decides it. The mark on a tab, the marks of
//! the sidebar, the decision inbox and any count of what waits are made from what
//! it returns, so they cannot say different things.
//!
//! It says that something waits when a coding tool has reported a question, or
//! when Goober itself has stopped the agents of a chat to ask. Where a tool has
//! not reported, that is told apart as `unsure`: calling the user for nothing
//! costs their trust in every later call. A plain terminal is never in here, not
//! even when it rings its bell. What is asked is not in here either.

use goober_protocol::work_layout::{TabKind, Unsure, UnsureWhy, Waiting, WaitingMark, WaitingWhy};
use goober_store::StoreError;

use super::agents::{Agents, GOES_ON, began};
use super::workspace::Rows;

/// Something that waits, or of which nobody can say whether it does.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct Item {
    /// The tab that it belongs to, whether there is one or not.
    pub(super) kind: TabKind,
    pub(super) id: String,
    /// The session of a chat or thread. None for a coding run: its tab can be in
    /// any session of its project.
    pub(super) session: Option<String>,
    /// The burst that is held. None for a coding run.
    pub(super) burst: Option<String>,
    pub(super) mark: WaitingMark,
}

impl Item {
    /// Whether it counts as one that waits. One that nobody can tell of does
    /// not.
    pub(super) fn waits(&self) -> bool {
        matches!(self.mark, WaitingMark::Waiting(_))
    }
}

/// All there is in a project, or in all of them.
///
/// This has to be the first thing that is asked of `db`: what is in memory has
/// to be read before the database, or a run that ends in between looks like one
/// that was left alone.
pub(super) fn items(
    db: &impl Rows,
    agents: &Agents,
    project: Option<&str>,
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
    let runs = runs.into_iter().filter_map(|(id, state, since)| {
        Some(Item {
            mark: run(&state, reasons.get(&id).map(Option::as_deref), since)?,
            kind: TabKind::CodingRun,
            id,
            session: None,
            burst: None,
        })
    });
    let mut items: Vec<_> = runs.collect();

    items.extend(db.rows(
        &format!(
            "SELECT b.session_id, b.thread_id, e.ts, b.id FROM session AS s
               JOIN burst AS b ON b.session_id = s.id AND b.state = 'waiting'
               JOIN events AS e ON e.seq = b.question_seq
             WHERE s.kind = 'chat' AND {}",
            of("s.project_id"),
        ),
        [project],
        |row| {
            let session: String = row.get(0)?;
            let thread: Option<String> = row.get(1)?;
            let (kind, id) = match thread {
                Some(thread) => (TabKind::Thread, thread),
                None => (TabKind::Session, session.clone()),
            };
            Ok(Item {
                kind,
                id,
                session: Some(session),
                burst: Some(row.get(3)?),
                mark: WaitingMark::Waiting(Waiting {
                    why: WaitingWhy::BurstAsks,
                    since: row.get(2)?,
                }),
            })
        },
    )?);
    Ok(items)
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
