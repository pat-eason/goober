//! What happens to tasks when the conversation they came from is let go or
//! deleted. All of it is done in the transaction of the command that does that.
//!
//! A suggestion goes with its conversation, because nobody wanted it yet. A task
//! that the user accepted is the user's, so it stays. It can repeat what was
//! deleted, and then the answer says so, as for everything else that was made
//! from a conversation.

use std::collections::BTreeSet;

use goober_protocol::tasks::TaskCounts;
use goober_store::{Actor, ContentId, Id, StoreError, Value, WriteTx};

use super::TaskError;
use super::edit::{change, event, moved};
use crate::services::review::briefs;
use crate::services::workspace::Rows;

/// Where tasks came from.
pub(in crate::services) enum Origin {
    Message(Id),
    Session(Id),
    Thread(Id),
}

impl Origin {
    /// The tasks `t` that came from message, session or thread `?1`, as a
    /// condition. A suggestion that the user has changed since is one of them.
    ///
    /// Of a thread it is those that came up there first. What was made from a
    /// session is what any of its messages said, and what an agent wrote that
    /// compared the list with it.
    fn filter(&self) -> &'static str {
        match self {
            Self::Message(_) => {
                "t.id IN (SELECT task_id FROM task_version WHERE source_message_id = ?1)"
            }
            Self::Session(_) => {
                "t.id IN (SELECT task_id FROM task_version
                   WHERE session_id = ?1 AND source_kind <> 'user')"
            }
            Self::Thread(_) => "t.thread_id = ?1",
        }
    }

    fn id(&self) -> &str {
        match self {
            Self::Message(id) | Self::Session(id) | Self::Thread(id) => id.as_str(),
        }
    }
}

pub(in crate::services) fn counts_of(
    db: &impl Rows,
    of: &Origin,
) -> Result<TaskCounts, StoreError> {
    let sql = format!(
        "SELECT count(*) FILTER (WHERE t.state = 'suggested'),
           count(*) FILTER (WHERE t.state IN ('open', 'asked', 'done')),
           count(*) FILTER (WHERE t.state = 'open'),
           count(*) FILTER (WHERE t.state = 'open' AND t.plan_session_id IS NOT t.session_id)
         FROM task AS t WHERE {}",
        of.filter()
    );
    let counts = db.one(&sql, [of.id()], |row| {
        Ok(TaskCounts {
            waiting: row.get(0)?,
            accepted: row.get(1)?,
            open: row.get(2)?,
            open_elsewhere: row.get(3)?,
            in_plan: 0,
        })
    })?;
    let in_plan = match of {
        Origin::Session(session) => in_plan(db, session)?,
        Origin::Message(_) | Origin::Thread(_) => 0,
    };
    Ok(TaskCounts {
        in_plan,
        ..counts.unwrap_or_default()
    })
}

/// How many tasks the plan of a session has, wherever they came from.
fn in_plan(db: &impl Rows, session: &Id) -> Result<u32, StoreError> {
    let count = db.one(
        "SELECT count(*) FROM task
         WHERE plan_session_id = ?1 AND state IN ('open', 'asked', 'done')",
        [session.as_str()],
        |row| row.get(0),
    )?;
    Ok(count.unwrap_or(0))
}

/// What was said in a session is deleted. Its plan is over too: whatever is still
/// in it is in no plan then, so nothing is lost and nothing is built of it before
/// the user has put it somewhere. Returns how many tasks stay in that way.
pub(in crate::services) fn plan_is_gone(
    tx: &mut WriteTx<'_>,
    actor: Actor,
    session: &Id,
) -> Result<u32, TaskError> {
    let stay = in_plan(tx, session)?;
    let tasks = tx.rows(
        "SELECT project_id, id FROM task WHERE plan_session_id = ?1 ORDER BY number",
        [session.as_str()],
        |row| Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?)),
    )?;
    for (project, task) in tasks {
        let task = Id::parse(&task)?;
        let from = Some(session.to_string());
        tx.append(moved(actor, &project, &task, from, None)?)?;
    }
    Ok(stay)
}

/// A thread was let go: its suggestions are skipped, and its open tasks are set
/// aside until the user wants them or the thread back. Also those that are in
/// another plan by now, because what they say is still what was let go.
pub(in crate::services) fn thread_let_go(
    tx: &mut WriteTx<'_>,
    actor: Actor,
    thread: &Id,
) -> Result<(), TaskError> {
    for (project, task, waits) in of_thread(tx, thread, "t.state IN ('suggested', 'open')")? {
        let (kind, set) = match waits {
            true => ("task.dropped", ("state", "dropped".into())),
            false => ("task.set_aside", ("set_aside_seq", Value::SEQ)),
        };
        let event = event(actor, kind, &project, &task)?
            .data("thread_id", thread)
            .data("skipped", waits);
        tx.append(event.row(change(&task, [set])))?;
    }
    Ok(())
}

/// The thread is open again. What was skipped with it stays skipped. Returns how
/// many tasks are back, and how many of them in another plan than that of the
/// thread's session.
pub(in crate::services) fn thread_back(
    tx: &mut WriteTx<'_>,
    actor: Actor,
    thread: &Id,
) -> Result<(u32, u32), TaskError> {
    let tasks = of_thread(tx, thread, "t.set_aside_seq IS NOT NULL")?;
    let count = |tasks: usize| u32::try_from(tasks).unwrap_or(u32::MAX);
    let elsewhere = "t.set_aside_seq IS NOT NULL AND t.plan_session_id IS NOT t.session_id";
    let elsewhere = of_thread(tx, thread, elsewhere)?.len();
    let back = (count(tasks.len()), count(elsewhere));
    for (project, task, _) in tasks {
        let event = event(actor, "task.restored", &project, &task)?.data("thread_id", thread);
        tx.append(event.row(change(&task, [("set_aside_seq", Value::NULL)])))?;
    }
    Ok(back)
}

/// The project, the task, and whether it is a suggestion that waits.
fn of_thread(
    db: &impl Rows,
    thread: &Id,
    and: &str,
) -> Result<Vec<(String, Id, bool)>, StoreError> {
    let sql = format!(
        "SELECT t.project_id, t.id, t.state = 'suggested' FROM task AS t
         WHERE t.thread_id = ?1 AND {and} ORDER BY t.number"
    );
    let rows = db.rows(&sql, [thread.as_str()], |row| {
        Ok((row.get(0)?, row.get::<_, String>(1)?, row.get(2)?))
    })?;
    let rows = rows.into_iter();
    rows.map(|(project, id, waits)| Ok((project, Id::parse(&id)?, waits)))
        .collect()
}

/// The suggestions that were made from what is being deleted and that the user
/// never accepted.
pub(in crate::services) fn never_accepted(
    db: &impl Rows,
    of: &Origin,
) -> Result<Vec<Id>, StoreError> {
    let sql = format!(
        "SELECT t.id FROM task AS t WHERE t.accepted_seq IS NULL AND {} ORDER BY t.number",
        of.filter()
    );
    let ids = db.rows(&sql, [of.id()], |row| row.get::<_, String>(0))?;
    ids.iter().map(|id| Id::parse(id)).collect()
}

/// Everything that these tasks say and ever said, to be deleted. They are taken
/// off the list, because nobody could tell what is to be done. What a coding
/// tool was asked for and what is done stays what it is.
pub(in crate::services) fn forget(
    tx: &mut WriteTx<'_>,
    actor: Actor,
    tasks: &[Id],
) -> Result<BTreeSet<ContentId>, TaskError> {
    let mut texts = BTreeSet::new();
    for task in tasks {
        let own = tx.rows(
            "SELECT c.id FROM task_version AS v JOIN content AS c
               ON c.id IN (v.title_content_id, v.details_content_id, v.acceptance_content_id)
             WHERE v.task_id = ?1",
            [task.as_str()],
            |row| row.get::<_, String>(0),
        )?;
        if own.is_empty() {
            continue;
        }
        for text in own {
            texts.insert(ContentId::parse(&text)?);
        }
        let now = tx.one(
            "SELECT project_id, state IN ('suggested', 'open') FROM task WHERE id = ?1",
            [task.as_str()],
            |row| Ok((row.get::<_, String>(0)?, row.get::<_, bool>(1)?)),
        )?;
        let Some((project, waits)) = now else {
            continue;
        };
        let mut set = Vec::new();
        if waits {
            set.push(("state", "dropped".into()));
            set.push(("set_aside_seq", Value::NULL));
        }
        tx.append(event(actor, "task.purged", &project, task)?.row(change(task, set)))?;
    }
    Ok(texts)
}

/// After `reach`, the tasks that can repeat what is gone, as `repeats`:
///
/// 1. One with a version from a message that says it.
/// 2. One that an agent wrote that compared the list with a conversation that
///    showed it by then.
/// 3. One that was replaced by one of those.
macro_rules! repeats {
    () => {
        "
    , found AS (
      SELECT v.task_id AS id FROM task_version AS v
        LEFT JOIN message AS m ON m.id = v.source_message_id
        WHERE m.id = ?1 OR m.session_id = ?1
          OR m.id IN (SELECT id FROM reach WHERE what = 'text')
      UNION
      SELECT v.task_id FROM reach AS r JOIN task_version AS v
          ON v.session_id = r.session_id AND v.thread_id IS r.thread_id
            AND v.created_seq > r.place
        WHERE r.what = 'line' AND v.source_kind = 'draft'
    ),
    repeats AS (
      SELECT id FROM found
      UNION
      SELECT t.replaces_task_id FROM found JOIN task AS t ON t.id = found.id
        WHERE t.suggestion_kind = 'replace' AND t.accepted_seq IS NOT NULL
    )"
    };
}

/// Those that still say something, after `reach`.
pub(in crate::services) const TASK_COPIES: &str = concat!(
    repeats!(),
    "
    SELECT 'task', t.id, t.session_id FROM repeats JOIN task AS t ON t.id = repeats.id
    WHERE EXISTS (SELECT 1 FROM task_version AS v JOIN content AS c
      ON c.id IN (v.title_content_id, v.details_content_id, v.acceptance_content_id)
      WHERE v.task_id = t.id)
    ORDER BY t.created_seq"
);

/// The instructions of the coding runs that were asked for one of those, or may
/// have been, in whatever session they began. Also what waits for a run: the last column
/// is the send that a run gets it with, and null for what it was started with.
pub(in crate::services) const TASK_BRIEFS: &str = concat!(
    repeats!(),
    "
    , given AS (
      SELECT task_id, coding_run_id, send_id FROM task_asked
      UNION
      SELECT i.task_id, k.coding_run_id, k.send_id FROM task_kickoff AS k
        JOIN task_confirmation_item AS i ON i.confirmation_id = k.confirmation_id
    )
    SELECT DISTINCT 'brief', b.run_id, b.session_id, b.send_id FROM repeats
      JOIN given AS a ON a.task_id = repeats.id
      JOIN ",
    briefs!(),
    " AS b ON b.run_id = a.coding_run_id AND b.send_id IS a.send_id
      JOIN content AS c ON c.id = b.brief_content_id
    ORDER BY b.created_seq"
);
