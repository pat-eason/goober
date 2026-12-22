//! What waits at this moment, and in which order.
//!
//! [`all`] makes the list from what the engine has anyway, each time that
//! somebody asks. Nothing keeps a copy of it, so an item ends when its reason
//! ends, whoever ended it and wherever. The order is a sum of fixed rules: no
//! model has a say in it, and nothing is sent anywhere for it.
//!
//! That a coding run asks something, that agents of a chat are held or that a
//! decision is open is not looked up here. [`waiting`] says it, as it does for
//! the tabs.

use std::collections::HashMap;

use goober_protocol::chat::Burst;
use goober_protocol::inbox::{InboxKind, InboxLater};
use goober_protocol::work_layout::{TabKind, WaitingMark};
use goober_store::{Id, InboxKey, InboxVersion, StoreError};

use crate::services::agents::{self, Agents, Asks, Left};
use crate::services::chat::{self, Today};
use crate::services::decisions::version_of;
use crate::services::project_workspace::{self, Known};
use crate::services::waiting::{self, hides};
use crate::services::workspace::{Rows, WorkspaceError};

use super::words;

/// Something that waits.
pub(super) struct Found {
    pub(super) kind: InboxKind,
    /// None for something that is about all of Goober.
    pub(super) about: Option<Id>,
    /// What the user decides on, and nothing else: no age, no count and nothing
    /// that stands beside the question.
    pub(super) version: InboxVersion,
    pub(super) since: i64,
    pub(super) project: Option<String>,
    pub(super) matter: Matter,
    pub(super) later: Option<InboxLater>,
}

/// What there is to say about it.
pub(super) enum Matter {
    Asks(Asks),
    Burst(Burst),
    Setup {
        workspace: Id,
        repository: Box<Known>,
    },
    Folder {
        workspace: Id,
    },
    Day {
        day: Today,
        limit: u64,
    },
    Decision {
        id: Id,
        revision: u32,
        /// Where the agents are who are told the answer.
        place: Option<chat::Place>,
    },
    Tasks {
        session: Option<String>,
        count: u32,
    },
    /// A run that nobody has looked at. Whether it was asking when it ended.
    Run {
        question_lost: bool,
    },
    Request {
        session: Option<String>,
        /// As it calls itself. None for the assistant.
        from: Option<String>,
        expires_at: i64,
    },
}

impl Found {
    pub(super) fn key(&self) -> InboxKey {
        InboxKey {
            kind: self.kind.as_str(),
            about: self.about.clone(),
        }
    }

    /// How the app names it.
    pub(super) fn id(&self) -> String {
        let about = self.about.as_ref().map_or("", Id::as_str);
        format!("{}:{about}", self.kind.as_str())
    }
}

/// When it is, and what the day has cost. Both have to be known before the
/// database is read.
#[derive(Debug, Clone, Copy)]
pub(super) struct Now {
    pub(super) at: i64,
    pub(super) day: Option<Today>,
}

/// Everything that waits, in its order, also what is put off.
///
/// Nothing may be asked of `db` before this. See [`waiting::items`].
pub(super) fn all(db: &impl Rows, agents: &Agents, now: Now) -> Result<Vec<Found>, WorkspaceError> {
    let mut found = Vec::new();
    for item in waiting::items(db, agents, None, now.at)? {
        let WaitingMark::Waiting(mark) = item.mark else {
            continue;
        };
        found.extend(match (&item.burst, item.tab) {
            (Some(burst), _) => Some(held(db, burst, mark.since)?),
            (None, Some((TabKind::CodingRun, run))) => asks(db, agents, &run, mark.since)?,
            // A decision, which comes below with those that are put off.
            (None, _) => None,
        });
    }
    setups(db, &mut found)?;
    folders(db, &mut found)?;
    if !found.iter().any(|it| it.kind == InboxKind::BurstDayLimit) {
        found.extend(day_limit(db, now.day)?);
    }
    decisions(db, now.at, &mut found)?;
    tasks(db, &mut found)?;
    runs(db, &mut found)?;
    requests(db, now.at, &mut found)?;
    put_off(db, now.at, &mut found)?;
    found.sort_by(|a, b| {
        let place = |it: &Found| (words::of(it.kind).class, it.since, it.kind);
        place(a).cmp(&place(b)).then_with(|| a.about.cmp(&b.about))
    });
    Ok(found)
}

/// The question of a run. None when it is over by now: its state in the database
/// follows in a moment, and an event tells of it.
fn asks(
    db: &impl Rows,
    agents: &Agents,
    run: &str,
    since: i64,
) -> Result<Option<Found>, WorkspaceError> {
    let Some(asks) = agents.asks(run) else {
        return Ok(None);
    };
    let run = Id::parse(run)?;
    Ok(Some(Found {
        kind: InboxKind::RunAsks,
        // The number begins again with each program, and each has a terminal of
        // its own.
        version: InboxVersion::default()
            .id(&asks.terminal)
            .number(asks.number),
        since,
        project: project_of(db, "coding_run", &run)?,
        about: Some(run),
        matter: Matter::Asks(asks),
        later: None,
    }))
}

fn project_of(db: &impl Rows, table: &'static str, id: &Id) -> Result<Option<String>, StoreError> {
    let sql = format!("SELECT project_id FROM {table} WHERE id = ?1");
    let project = db.one(&sql, [id.as_str()], |row| row.get::<_, Option<String>>(0))?;
    Ok(project.flatten())
}

/// Agents that are held, for a yes or because something is missing.
fn held(db: &impl Rows, burst: &str, since: i64) -> Result<Found, WorkspaceError> {
    let id = Id::parse(burst)?;
    let burst = chat::stored_burst(db, &id)?.value;
    let question = burst.question.as_ref();
    let kind = match question.map(|it| it.code.as_str()) {
        Some("ask_to_continue") => InboxKind::BurstAsks,
        Some("daily_stop") => InboxKind::BurstDayLimit,
        _ => InboxKind::BurstHeld,
    };
    // Each question has a number of its own, and none is ever changed.
    let version = InboxVersion::default().number(question.map_or(0, |it| it.id));
    let session = Id::parse(&burst.session_id)?;
    Ok(Found {
        kind,
        version: version.id(&id),
        about: Some(id),
        since,
        project: project_of(db, "session", &session)?,
        matter: Matter::Burst(burst),
        later: None,
    })
}

/// The state of a workspace, with the event that brought it there. For a
/// workspace that got its state back that is the one from before.
const WORKSPACES: &str = "
    SELECT w.id, w.project_id, w.repository_id, e.seq, e.ts
    FROM workspace AS w
      JOIN project AS p ON p.id = w.project_id AND p.state = 'open'
      JOIN events AS e ON e.seq = coalesce(
        (SELECT max(seq) FROM events WHERE entity_type = 'workspace' AND entity_id = w.id
           AND kind IN (?2, ?3)), w.updated_seq)
    WHERE w.state = ?1";

/// A workspace with its project, its repository, and the event.
type Place = (String, String, Option<String>, i64, i64);

fn setups(db: &impl Rows, found: &mut Vec<Found>) -> Result<(), WorkspaceError> {
    for place in db.rows(WORKSPACES, SETUP_FAILED, |row| Place::try_from(row))? {
        found.extend(setup(db, place)?);
    }
    Ok(())
}

const SETUP_FAILED: [&str; 3] = [
    "setup_failed",
    "workspace.setup_failed",
    "workspace.create_failed",
];

/// The same for one workspace, for whoever is about to run it.
pub(super) fn one_setup(db: &impl Rows, id: &Id) -> Result<Option<Found>, WorkspaceError> {
    let [state, failed, or] = SETUP_FAILED;
    let sql = format!("{WORKSPACES} AND w.id = ?4");
    let place = db.one(&sql, [state, failed, or, id.as_str()], |row| {
        Place::try_from(row)
    })?;
    place.map_or(Ok(None), |place| setup(db, place))
}

fn setup(
    db: &impl Rows,
    (id, project, repository, seq, since): Place,
) -> Result<Option<Found>, WorkspaceError> {
    let Some(repository) = repository else {
        return Ok(None);
    };
    let repository = project_workspace::repository(db, &repository)?;
    let workspace = Id::parse(&id)?;
    let mut version = InboxVersion::default()
        .number(seq.unsigned_abs())
        .number(repository.wire.removed.into());
    // The command and the files, or a zero for each that is not there.
    for text in [&repository.setup_id, &repository.copy_id] {
        version = match text {
            Some(text) => version.id(&Id::parse(text)?),
            None => version.number(0),
        };
    }
    Ok(Some(Found {
        kind: InboxKind::SetupFailed,
        about: Some(workspace.clone()),
        version,
        since,
        project: Some(project),
        matter: Matter::Setup {
            workspace,
            repository: Box::new(repository),
        },
        later: None,
    }))
}

fn folders(db: &impl Rows, found: &mut Vec<Found>) -> Result<(), WorkspaceError> {
    let gone = "workspace.missing";
    for (id, project, _, seq, since) in db.rows(WORKSPACES, ["missing", gone, gone], |row| {
        Place::try_from(row)
    })? {
        let workspace = Id::parse(&id)?;
        found.push(Found {
            kind: InboxKind::FolderMissing,
            about: Some(workspace.clone()),
            version: InboxVersion::default().number(seq.unsigned_abs()),
            since,
            project: Some(project),
            matter: Matter::Folder { workspace },
            later: None,
        });
    }
    Ok(())
}

/// The limit of the day, when it is used up and no agent waits because of it.
fn day_limit(db: &impl Rows, day: Option<Today>) -> Result<Option<Found>, WorkspaceError> {
    let (Some(day), Some(limit)) = (day, chat::day_limit(db)?) else {
        return Ok(None);
    };
    // Tools read the version, and no tool may know the amount.
    let chosen = chat::day_limit_since(db)?.unwrap_or(0);
    // With a limit of nothing it is reached before anybody has asked for
    // anything, and that is what the user wants.
    if day.spent == 0 || day.spent < limit {
        return Ok(None);
    }
    Ok(chat::reached(db, day, limit)?.map(|since| Found {
        kind: InboxKind::DayLimit,
        about: None,
        version: InboxVersion::default()
            .number(day.start.unsigned_abs())
            .number(chosen.unsigned_abs()),
        since,
        project: None,
        matter: Matter::Day { day, limit },
        later: None,
    }))
}

/// The decisions that the user has not made, each for itself.
fn decisions(db: &impl Rows, now: i64, found: &mut Vec<Found>) -> Result<(), WorkspaceError> {
    for open in waiting::decisions(db, None, now)? {
        found.push(Found {
            kind: InboxKind::DecisionOpen,
            version: version_of(&open.id, open.revision),
            since: open.since,
            project: Some(open.project),
            matter: Matter::Decision {
                id: open.id.clone(),
                revision: open.revision,
                place: open.place,
            },
            about: Some(open.id),
            later: None,
        });
    }
    Ok(())
}

/// Suggested tasks, all of a plan together. Those of a session that is closed
/// wait there until it is opened again.
fn tasks(db: &impl Rows, found: &mut Vec<Found>) -> Result<(), WorkspaceError> {
    // The version is the last thing that an agent wrote for this plan. So it
    // changes with each new suggestion, and not when the user accepts one.
    let plans = db.rows(
        "SELECT t.project_id, t.plan_session_id, count(*), min(made.ts),
           (SELECT max(v.created_seq) FROM task AS its
              JOIN task_version AS v ON v.task_id = its.id AND v.source_kind <> 'user'
            WHERE its.project_id = t.project_id AND its.plan_session_id IS t.plan_session_id)
         FROM task AS t
           JOIN project AS p ON p.id = t.project_id AND p.state = 'open'
           JOIN events AS made ON made.seq = t.created_seq
           LEFT JOIN session AS s ON s.id = t.plan_session_id
         WHERE t.state = 'suggested' AND coalesce(s.state, 'open') = 'open'
         GROUP BY t.project_id, t.plan_session_id",
        [],
        |row| {
            Ok((
                row.get::<_, String>(0)?,
                row.get::<_, Option<String>>(1)?,
                row.get::<_, u32>(2)?,
                row.get::<_, i64>(3)?,
                row.get::<_, Option<i64>>(4)?,
            ))
        },
    )?;
    for (project, session, count, since, last) in plans {
        let about = Id::parse(session.as_ref().unwrap_or(&project))?;
        found.push(Found {
            kind: InboxKind::TasksSuggested,
            about: Some(about),
            version: InboxVersion::default().number(last.unwrap_or(0).unsigned_abs()),
            since,
            project: Some(project),
            matter: Matter::Tasks { session, count },
            later: None,
        });
    }
    Ok(())
}

/// Runs that nobody has looked at since something became of them.
fn runs(db: &impl Rows, found: &mut Vec<Found>) -> Result<(), WorkspaceError> {
    // Those that were over before there was an inbox are left alone.
    let start = db.one("SELECT seq FROM inbox_start", [], |row| row.get(0))?;
    for unseen in agents::unseen(db, start.unwrap_or(0))? {
        let (kind, question_lost) = match unseen.left {
            Left::Done => (InboxKind::RunFinished, false),
            Left::Failed => (InboxKind::RunFailed, false),
            Left::CutOff { asked } => (InboxKind::RunCutOff, asked),
        };
        let run = Id::parse(&unseen.run)?;
        found.push(Found {
            kind,
            version: InboxVersion::default().number(unseen.began.unsigned_abs()),
            since: unseen.since,
            project: project_of(db, "coding_run", &run)?,
            about: Some(run),
            matter: Matter::Run { question_lost },
            later: None,
        });
    }
    Ok(())
}

/// Who asked for something: the name of the pairing or of the connection.
pub(super) const REQUESTS: &str = "
    SELECT v.id, a.session_id, s.project_id, made.ts, v.expires_at, coalesce(n.body, l.body)
    FROM assistant_approval AS v
      JOIN assistant_action AS a ON a.id = v.action_id
      JOIN events AS made ON made.seq = a.created_seq
      LEFT JOIN session AS s ON s.id = a.session_id
      LEFT JOIN mcp_pairing AS m ON m.id = a.pairing_id
      LEFT JOIN content AS n ON n.id = m.name_content_id
      LEFT JOIN content AS l ON l.id = a.connection_label_content_id";

/// What the assistant and outside tools ask for, while it can be answered.
fn requests(db: &impl Rows, now: i64, found: &mut Vec<Found>) -> Result<(), WorkspaceError> {
    let sql =
        format!("{REQUESTS} WHERE v.state = 'open' AND a.state = 'proposed' AND v.expires_at > ?1");
    let open = db.rows(&sql, [now], |row| {
        let matter = Matter::Request {
            session: row.get(1)?,
            from: row.get(5)?,
            expires_at: row.get(4)?,
        };
        let project = row.get::<_, Option<String>>(2)?;
        Ok((row.get::<_, String>(0)?, project, row.get(3)?, matter))
    })?;
    for (id, project, since, matter) in open {
        let id = Id::parse(&id)?;
        found.push(Found {
            kind: InboxKind::Request,
            version: InboxVersion::default().id(&id),
            about: Some(id),
            since,
            project,
            matter,
            later: None,
        });
    }
    Ok(())
}

/// Mark what the user has put off. What was put off is one version of an item,
/// so any other one is back at once.
fn put_off(db: &impl Rows, now: i64, found: &mut [Found]) -> Result<(), StoreError> {
    let rows = db.rows(
        "SELECT kind, about, version, put_off_ts, until_ts FROM inbox_later",
        [],
        |row| {
            let key = (row.get::<_, String>(0)?, row.get::<_, String>(1)?);
            let later = InboxLater {
                since: row.get(3)?,
                until: row.get(4)?,
            };
            Ok((key, (row.get::<_, String>(2)?, later)))
        },
    )?;
    let rows: HashMap<_, _> = rows.into_iter().collect();
    for item in found {
        let about = item.about.as_ref().map_or("", Id::as_str);
        let row = rows.get(&(item.kind.as_str().to_owned(), about.to_owned()));
        item.later = row
            .filter(|(version, later)| version == item.version.as_str() && hides(*later, now))
            .map(|(_, later)| *later);
    }
    Ok(())
}
