//! Runs that nobody has looked at since something became of them: a turn that is
//! over, an error, or the end of the program in the middle of its work.
//!
//! All of it is read from the log. An event says that the user has looked, and it
//! counts from the moment at which the state began. For a run that has ended that
//! is the state from before: who has seen that it was done does not have to look
//! again because its terminal was closed.

use goober_store::{Actor, Id, NewEvent, StoreError, ToSql, WriteTx};

use crate::services::workspace::{Rows, WorkspaceError};

use super::rows::{self, OVER, TURNS};

/// How a run was left.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(in crate::services) enum Left {
    /// Its turn was over.
    Done,
    /// Its turn ended with an error.
    Failed,
    /// Its program ended in the middle of something. Whether it was asking then.
    CutOff { asked: bool },
}

impl Left {
    /// As an event has it.
    fn as_str(self) -> &'static str {
        match self {
            Self::Done => "done",
            Self::Failed => "failed",
            Self::CutOff { .. } => "cut_off",
        }
    }
}

/// A run that nobody has looked at.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(in crate::services) struct Unseen {
    pub(in crate::services) run: String,
    pub(in crate::services) left: Left,
    /// The number of the event with which this began, and when that was.
    pub(in crate::services) began: i64,
    pub(in crate::services) since: i64,
}

/// All of them in projects that are open. Those that were left before the event
/// `after` do not count.
pub(in crate::services) fn unseen(db: &impl Rows, after: i64) -> Result<Vec<Unseen>, StoreError> {
    let mut found = some(db, "p.state = 'open' AND began.seq > ?1", after)?;
    found.retain(|it| it.began > after);
    Ok(found)
}

fn some(db: &impl Rows, which: &str, value: impl ToSql) -> Result<Vec<Unseen>, StoreError> {
    let sql = format!(
        "SELECT r.id, r.state, json_extract(began.payload, '$.data.by_user'), last.kind,
           json_extract(last.payload, '$.data.reason'),
           began.seq, began.ts, last.seq, last.ts
         FROM coding_run AS r
           JOIN project AS p ON p.id = r.project_id
           JOIN events AS began ON began.seq = {began}
           LEFT JOIN events AS last ON last.seq =
             (SELECT max(e.seq) FROM events AS e WHERE {TURNS} AND e.seq < began.seq)
         WHERE r.state IN ('done', 'errored', 'ended', 'lost') AND {which}
           AND NOT EXISTS (SELECT 1 FROM events AS seen
             WHERE seen.entity_type = 'coding_run' AND seen.entity_id = r.id
               AND seen.kind = 'coding_run.seen'
               AND seen.seq > CASE WHEN r.state IN ('ended', 'lost')
                 THEN coalesce(last.seq, began.seq) ELSE began.seq END)
         ORDER BY began.seq",
        began = rows::began(),
    );
    let found = db.rows(&sql, [value], |row| {
        let state: String = row.get(1)?;
        let by_user: Option<bool> = row.get(2)?;
        let last: Option<String> = row.get(3)?;
        let reason: Option<String> = row.get(4)?;
        let Some(left) = left(&state, by_user == Some(true), last.as_deref(), reason) else {
            return Ok(None);
        };
        // A run that was done does not become another one with its end.
        let over = OVER.contains(&state.as_str()) && matches!(left, Left::Done | Left::Failed);
        let (seq, ts) = if over { (7, 8) } else { (5, 6) };
        Ok(Some(Unseen {
            run: row.get(0)?,
            left,
            began: row.get(seq)?,
            since: row.get(ts)?,
        }))
    })?;
    Ok(found.into_iter().flatten().collect())
}

/// `last` is the event of the state before, and `reason` why that was so.
fn left(state: &str, by_user: bool, last: Option<&str>, reason: Option<String>) -> Option<Left> {
    match state {
        "done" => return Some(Left::Done),
        "errored" => return Some(Left::Failed),
        // They were there, and it was what they wanted.
        _ if by_user => return None,
        _ => {}
    }
    match last?.strip_prefix("coding_run.")? {
        "done" => Some(Left::Done),
        "errored" => Some(Left::Failed),
        "idle" | "parked" | "ended" | "lost" => None,
        "needs_you" => Some(Left::CutOff {
            asked: reason.as_deref() == Some("question"),
        }),
        _ => Some(Left::CutOff { asked: false }),
    }
}

/// The user has looked at a run. An event says so, but only if there was
/// something to see.
pub(super) fn seen(tx: &mut WriteTx<'_>, id: &str) -> Result<(), WorkspaceError> {
    let run = Id::parse(rows::find(tx, id)?.run.id.as_str())?;
    if let Some(unseen) = some(tx, "r.id = ?1", id)?.pop() {
        let seen = NewEvent::new(Actor::User, "coding_run.seen", "coding_run", &run);
        tx.append(seen.data("left", unseen.left.as_str()))?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_becomes_of_a_run() {
        let after = |last: &str, reason: Option<&str>| {
            let last = format!("coding_run.{last}");
            left("ended", false, Some(&last), reason.map(str::to_owned))
        };
        assert_eq!(after("done", None), Some(Left::Done));
        assert_eq!(after("errored", None), Some(Left::Failed));
        assert_eq!(after("idle", None), None, "it had nothing to do");
        for (state, reason, asked) in [
            ("working", None, false),
            ("working_background", None, false),
            ("starting", None, false),
            ("unknown", Some("silent"), false),
            ("needs_you", Some("not_reported"), false),
            ("needs_you", Some("question"), true),
        ] {
            assert_eq!(
                after(state, reason),
                Some(Left::CutOff { asked }),
                "{state}"
            );
        }
        let ended = |by_user| left("ended", by_user, Some("coding_run.working"), None);
        assert_eq!(ended(true), None, "the user has ended it");
        assert!(ended(false).is_some());
        assert_eq!(left("lost", false, None, None), None);
    }
}
