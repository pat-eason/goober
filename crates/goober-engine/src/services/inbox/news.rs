//! What is good to know and needs no answer. It is made from what is stored each
//! time, like the list of what waits, and is counted nowhere.

use goober_protocol::inbox::{
    InboxAbout, InboxKind, InboxLimits, InboxNames, InboxNews, InboxNewsKind, InboxNewsList,
};
use goober_store::StoreError;

use crate::services::workspace::Rows;

use super::found::REQUESTS;
use super::shown::{line, names, run_about};
use super::words;

/// Something that has happened, with the words for it.
struct Happened {
    id: String,
    kind: InboxNewsKind,
    title: String,
    at: i64,
    project: Option<String>,
    about: InboxAbout,
}

pub(super) fn news(db: &impl Rows, now: i64) -> Result<InboxNewsList, StoreError> {
    let mut all = runs(db)?;
    all.extend(threads(db)?);
    all.extend(requests(db, now)?);
    all.sort_by(|a, b| b.at.cmp(&a.at).then_with(|| b.id.cmp(&a.id)));
    all.truncate(InboxLimits::NEWS as usize);
    let news = all.into_iter().map(|it| {
        let mut called = InboxNames::default();
        names(db, it.project.as_deref(), &it.about, &mut called)?;
        Ok(InboxNews {
            id: it.id,
            kind: it.kind,
            title: it.title,
            at: it.at,
            project_id: it.project,
            about: it.about,
            names: called,
        })
    });
    let news: Result<_, StoreError> = news.collect();
    Ok(InboxNewsList { news: news? })
}

/// Runs that were done when the user looked at them. Before that they wait in
/// the list. The time is that of the end of the turn.
fn runs(db: &impl Rows) -> Result<Vec<Happened>, StoreError> {
    let done = db.rows(
        "SELECT r.id, r.project_id, done.ts, done.seq
         FROM coding_run AS r
           JOIN project AS p ON p.id = r.project_id AND p.state = 'open'
           JOIN events AS seen ON seen.seq =
             (SELECT max(seq) FROM events WHERE entity_type = 'coding_run' AND entity_id = r.id
                AND kind = 'coding_run.seen' AND json_extract(payload, '$.data.left') = 'done')
           JOIN events AS done ON done.seq =
             (SELECT max(seq) FROM events WHERE entity_type = 'coding_run' AND entity_id = r.id
                AND kind = 'coding_run.done' AND seq < seen.seq)
         ORDER BY done.seq DESC LIMIT ?1",
        [InboxLimits::NEWS],
        |row| {
            Ok((
                row.get::<_, String>(0)?,
                row.get::<_, String>(1)?,
                row.get::<_, i64>(2)?,
                row.get::<_, i64>(3)?,
            ))
        },
    )?;
    let done = done.into_iter().map(|(run, project, at, seq)| {
        Ok(Happened {
            id: format!("run_finished:{run}.{seq}"),
            kind: InboxNewsKind::RunFinished,
            title: words::of(InboxKind::RunFinished).title.to_owned(),
            at,
            project: Some(project),
            about: run_about(db, Some(&run))?,
        })
    });
    done.collect()
}

fn threads(db: &impl Rows) -> Result<Vec<Happened>, StoreError> {
    db.rows(
        "SELECT t.id, t.session_id, s.project_id, e.ts
         FROM thread AS t
           JOIN session AS s ON s.id = t.session_id
           JOIN project AS p ON p.id = s.project_id AND p.state = 'open'
           JOIN events AS e ON e.seq =
             (SELECT max(seq) FROM events WHERE entity_type = 'thread' AND entity_id = t.id
                AND kind = 'thread.merged')
         WHERE t.status = 'merged' ORDER BY e.seq DESC LIMIT ?1",
        [InboxLimits::NEWS],
        |row| {
            let thread: String = row.get(0)?;
            Ok(Happened {
                id: format!("thread_merged:{thread}"),
                kind: InboxNewsKind::ThreadMerged,
                title: "A thread was merged".to_owned(),
                at: row.get(3)?,
                project: row.get(2)?,
                about: InboxAbout {
                    session_id: row.get(1)?,
                    thread_id: Some(thread),
                    ..InboxAbout::default()
                },
            })
        },
    )
}

/// Requests that nobody has answered in time, so that none is gone without a
/// trace.
fn requests(db: &impl Rows, now: i64) -> Result<Vec<Happened>, StoreError> {
    let sql = format!(
        "{REQUESTS} WHERE v.state = 'expired' OR (v.state = 'open' AND v.expires_at <= ?1
           AND a.state IN ('proposed', 'expired'))
         ORDER BY v.expires_at DESC LIMIT ?2"
    );
    db.rows(&sql, (now, InboxLimits::NEWS), |row| {
        let id: String = row.get(0)?;
        let from: Option<String> = row.get(5)?;
        // In quotes, because a tool chooses its name: it could be "the assistant".
        let from = from.map_or_else(
            || "the assistant".to_owned(),
            |from| format!("“{}”", line(&from)),
        );
        Ok(Happened {
            id: format!("request_ended:{id}"),
            kind: InboxNewsKind::RequestEnded,
            title: format!("The request from {from} ended unanswered"),
            at: row.get(4)?,
            project: row.get(2)?,
            about: InboxAbout {
                session_id: row.get(1)?,
                ..InboxAbout::default()
            },
        })
    })
}
