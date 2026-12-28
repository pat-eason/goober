//! The work area: how the tabs of a session are arranged, and where every
//! program is.
//!
//! - **Whose it is.** Every session has its own layout. So has the session that
//!   a project does not have yet, and so do the terminals of no project. It is
//!   the same in every window and after every restart.
//! - **What is in it.** Ids, kinds, sizes and switches. The tab of a file has
//!   the id of a text that holds the path, and that text can be purged.
//! - **Who changes it.** Only somebody with an [`AppOrigin`], with the methods
//!   that are registered here. What a program prints, a file says or an agent
//!   answers leads to none of them, so it cannot make a tab or change its kind.
//! - **One program, one tab.** Which place a program is in stands in a table
//!   that allows one. A program that runs in no place, or in one that the user
//!   does not come by any more, is listed by [`WorkLayouts::elsewhere`].
//! - **Reading repairs, and stores nothing.** Whatever is stored, a session
//!   opens. See [`tree`].
//!
//! The service is in parts: [`tree`] knows what a layout can be, [`drawer`] what
//! is beside it, [`folders`] which folders a project has, and [`marks`] what
//! goes on.

use std::collections::{BTreeSet, HashMap};
use std::sync::Arc;

use goober_protocol::changes::{CompareWith, GetDiff};
use goober_protocol::message::{Empty, ErrorBody};
use goober_protocol::work_layout::{
    AdoptWorkLayout, Drawer, FindProgram, InPlace, LastSession, LayoutFile, LayoutLimits,
    LayoutNode, ListElsewhere, OfProject, OpenFileRef, Place, PlaceMarks, ProgramElsewhere,
    ProgramKind, ProgramPlace, ProjectFolder, SetWorkLayout, TabKind, TakeProgram, WorkLayout,
    WorkLayoutChanged,
};
use goober_protocol::workspace::{SessionState, StoredText};
use goober_store::{
    Actor, ContentId, ContentKind, Id, LayoutPlace, LayoutProgram, NewEvent, RowChange, StoreError,
    Value, WriteTx,
};
use serde_json::json;

use crate::connection::AppOrigin;
use crate::database::Database;
use crate::registry::Registry;
use crate::subscriptions::Subscriptions;

use super::Context;
use super::agents::{Agents, GOES_ON};
use super::changes::Changes;
use super::files::Files;
use super::waiting::Clock;
use super::workspace::{Rows, WorkspaceError, find_session, text};
pub(super) use folders::list as folders_of;
use tree::Things;

mod drawer;
mod folders;
mod marks;
mod tree;

/// The commands and queries of this service. Copies are the same service.
#[derive(Clone)]
pub struct WorkLayouts {
    inner: Arc<Inner>,
}

struct Inner {
    database: Database,
    /// Only for `work_layout.changed`, which names a place and nothing else.
    subscriptions: Subscriptions,
    agents: Agents,
    files: Files,
    changes: Changes,
    /// The one of the inbox, for what was put off there.
    clock: Clock,
}

fn refused(code: &'static str, message: impl Into<String>) -> WorkspaceError {
    WorkspaceError::refused(code, message)
}

fn stale() -> WorkspaceError {
    refused(
        "layout_stale",
        "the tabs were changed in another window in the meantime; they are shown as they are \
         now, so do it again if you still want to",
    )
}

fn no_program() -> WorkspaceError {
    refused(
        "program_not_found",
        "this terminal or coding agent is not there any more",
    )
}

/// There is no field in an error for where it is. `work_layout.find` says that.
fn has_a_tab_elsewhere() -> WorkspaceError {
    refused(
        "tab_elsewhere",
        "this terminal or coding agent is open in another session; go there, or close its tab \
         there first",
    )
}

fn is_a_run() -> WorkspaceError {
    refused(
        "tab_is_coding_run",
        "this terminal belongs to a coding agent and has no tab of its own; open the agent's tab",
    )
}

fn no_folder() -> WorkspaceError {
    refused(
        "folder_not_found",
        "this folder does not belong to the project of the session",
    )
}

/// A place that is there, and the project that its things belong to.
struct Here {
    place: LayoutPlace,
    project: Option<Id>,
}

impl Here {
    fn find(db: &impl Rows, place: &Place) -> Result<Self, WorkspaceError> {
        Ok(match place {
            Place::Session(id) => {
                let (id, session) = find_session(db, id)?;
                Self {
                    place: LayoutPlace::Session(id),
                    project: Some(Id::parse(&session.project_id)?),
                }
            }
            Place::New(id) => {
                let id = check_project(db, id)?;
                Self {
                    place: LayoutPlace::New(id.clone()),
                    project: Some(id),
                }
            }
            Place::Home => Self {
                place: LayoutPlace::Home,
                project: None,
            },
        })
    }
}

fn wire(place: &LayoutPlace) -> Place {
    match place {
        LayoutPlace::Session(id) => Place::Session(id.to_string()),
        LayoutPlace::New(id) => Place::New(id.to_string()),
        LayoutPlace::Home => Place::Home,
    }
}

/// Without asking for its folders: a project can have none, one or several.
fn check_project(db: &impl Rows, id: &str) -> Result<Id, WorkspaceError> {
    let found = db.rows("SELECT id FROM project WHERE id = ?1", [id], |_| Ok(()))?;
    if found.is_empty() {
        return Err(refused("project_not_found", "there is no such project"));
    }
    Ok(Id::parse(id)?)
}

fn program_of(kind: ProgramKind, id: &str) -> Result<LayoutProgram, WorkspaceError> {
    let id = Id::parse(id).map_err(|_| no_program())?;
    Ok(match kind {
        ProgramKind::Terminal => LayoutProgram::Terminal(id),
        ProgramKind::CodingRun => LayoutProgram::CodingRun(id),
    })
}

// Reading

/// The layout of a place as it is now: what is stored, without what is gone and
/// with what has to be there. Stores nothing.
fn read(db: &impl Rows, here: &Here) -> Result<WorkLayout, WorkspaceError> {
    let place = &here.place;
    let stored = db.one(
        "SELECT version, layout, drawer FROM work_layout WHERE place_kind = ?1 AND place_id = ?2",
        [place.kind(), place.id()],
        |row| {
            let layout: Option<String> = row.get(1)?;
            Ok((
                row.get::<_, i64>(0)?,
                layout,
                row.get::<_, Option<String>>(2)?,
            ))
        },
    )?;
    let (version, layout, drawer) = stored.unwrap_or_default();
    let layout = tree::salvage(layout.as_deref(), place);
    let drawer = match place {
        LayoutPlace::Session(_) => Some(drawer::salvage(drawer.as_deref())),
        LayoutPlace::New(_) | LayoutPlace::Home => None,
    };
    let things = things(db, place, &layout, drawer.as_ref())?;
    let layout = tree::settle(layout, place, &things);
    let drawer = match (drawer, &here.project) {
        (Some(drawer), Some(project)) => {
            Some(drawer::settle(db, project.as_str(), drawer, &things)?)
        }
        _ => None,
    };
    let selected = drawer.as_ref().and_then(|it| it.selection.clone());
    let shown = tree::tabs(&layout).into_iter();
    let shown = shown.filter(|tab| tab.kind == TabKind::File);
    let used: BTreeSet<_> = shown.filter_map(|it| it.r#ref.clone()).collect();
    let mut files = things.files;
    files.retain(|id, _| used.contains(id) || selected.as_ref() == Some(id));
    Ok(WorkLayout {
        place: wire(place),
        version,
        layout,
        drawer,
        files: files.into_values().collect(),
    })
}

fn refs(layout: &LayoutNode, kind: TabKind) -> Vec<&str> {
    let tabs = tree::tabs(layout).into_iter();
    tabs.filter(|tab| tab.kind == kind)
        .filter_map(|tab| tab.r#ref.as_deref())
        .collect()
}

/// Look up what a layout and a drawer refer to. As many queries for many tabs as
/// for one.
fn things(
    db: &impl Rows,
    place: &LayoutPlace,
    layout: &LayoutNode,
    drawer: Option<&Drawer>,
) -> Result<Things, StoreError> {
    let mut things = Things::default();
    let threads = refs(layout, TabKind::Thread);
    if !threads.is_empty() {
        things.threads = db
            .rows(
                "SELECT id FROM thread
                 WHERE session_id = ?1 AND id IN (SELECT value FROM json_each(?2))",
                [place.id(), &json!(threads).to_string()],
                |row| row.get(0),
            )?
            .into_iter()
            .collect();
    }
    let mut files = refs(layout, TabKind::File);
    files.extend(drawer.and_then(|it| it.selection.as_deref()));
    if !files.is_empty() {
        // Without its text there is no file to show.
        let found = db.rows(
            "SELECT f.path_content_id, f.folder_id, c.body FROM work_layout_file AS f
               JOIN content AS c ON c.id = f.path_content_id
             WHERE f.session_id = ?1 AND f.path_content_id IN (SELECT value FROM json_each(?2))",
            [place.id(), &json!(files).to_string()],
            |row| {
                Ok(LayoutFile {
                    r#ref: row.get(0)?,
                    folder_id: row.get(1)?,
                    path: StoredText::Text(row.get(2)?),
                })
            },
        )?;
        things.files = found.into_iter().map(|it| (it.r#ref.clone(), it)).collect();
    }
    // A terminal of a run is shown as the run, unless that has a tab already.
    let here = db.rows(
        "SELECT w.kind, w.ref, t.coding_run_id FROM work_layout_ref AS w
           LEFT JOIN terminal AS t ON w.kind = 'terminal' AND t.id = w.ref
           LEFT JOIN coding_run AS r ON w.kind = 'coding_run' AND r.id = w.ref
           LEFT JOIN work_layout_ref AS other
             ON other.kind = 'coding_run' AND other.ref = t.coding_run_id
         WHERE w.place_kind = ?1 AND w.place_id = ?2
           AND (t.id IS NOT NULL OR r.id IS NOT NULL) AND other.ref IS NULL",
        [place.kind(), place.id()],
        |row| {
            let (kind, id): (String, String) = (row.get(0)?, row.get(1)?);
            Ok((kind, id, row.get::<_, Option<String>>(2)?))
        },
    )?;
    for (kind, id, run) in here {
        let id = Id::parse(&id)?;
        let program = match kind.as_str() {
            "terminal" => LayoutProgram::Terminal(id),
            _ => LayoutProgram::CodingRun(id),
        };
        let shows = match run {
            Some(run) => LayoutProgram::CodingRun(Id::parse(&run)?),
            None => program.clone(),
        };
        things.here.insert(program, shows);
    }
    Ok(things)
}

// Changing

fn set(tx: &mut WriteTx<'_>, params: SetWorkLayout) -> Result<WorkLayout, WorkspaceError> {
    let here = Here::find(tx, &params.place)?;
    let now = read(tx, &here)?;
    if now.version != params.base_version {
        return Err(stale());
    }
    let layout = tree::check(params.layout, &here.place)?;
    let drawer = match (&now.drawer, params.drawer) {
        (None, Some(_)) => return Err(drawer::has_none()),
        (now, new) => new.or_else(|| now.clone()),
    };
    let things = things(tx, &here.place, &layout, drawer.as_ref())?;
    check_things(tx, &here, &layout, &things)?;
    if let (Some(drawer), Some(project)) = (&drawer, &here.project) {
        drawer::check(tx, project.as_str(), drawer, &things)?;
    }
    if layout == now.layout && drawer == now.drawer {
        return Ok(now);
    }
    keep(tx, &here, &layout, drawer.as_ref())
}

/// Store a layout that was checked, and read it again.
fn keep(
    tx: &mut WriteTx<'_>,
    here: &Here,
    layout: &LayoutNode,
    drawer: Option<&Drawer>,
) -> Result<WorkLayout, WorkspaceError> {
    // Writing these types into memory cannot fail.
    let text = json!(layout).to_string();
    let drawer = drawer.map(|it| json!(it).to_string());
    let programs = tree::programs(layout);
    tx.set_work_layout(&here.place, &text, drawer.as_deref(), &programs)?;
    read(tx, here)
}

/// Whether everything in a layout is there and may be in it.
fn check_things(
    db: &impl Rows,
    here: &Here,
    layout: &LayoutNode,
    things: &Things,
) -> Result<(), WorkspaceError> {
    let is_known = |id: &&str| things.threads.contains(*id);
    if !refs(layout, TabKind::Thread).iter().all(is_known) {
        return Err(tree::not_found());
    }
    for tab in tree::tabs(layout) {
        if let Some(flags) = &tab.flags {
            let file = tab.r#ref.as_ref().and_then(|it| things.files.get(it));
            if file.is_none_or(|it| it.folder_id != flags.folder) {
                return Err(tree::not_found());
            }
        }
    }
    check_programs(db, here, &tree::programs(layout))
}

fn check_programs(
    db: &impl Rows,
    here: &Here,
    programs: &BTreeSet<LayoutProgram>,
) -> Result<(), WorkspaceError> {
    if programs.is_empty() {
        return Ok(());
    }
    let ids: Vec<_> = programs.iter().map(|it| it.id().as_str()).collect();
    let ids = json!(ids).to_string();
    let found = db.rows(
        "SELECT 'terminal', id, project_id, coding_run_id FROM terminal
         WHERE id IN (SELECT value FROM json_each(?1))
         UNION ALL
         SELECT 'coding_run', id, project_id, NULL FROM coding_run
         WHERE id IN (SELECT value FROM json_each(?1))",
        [&ids],
        |row| {
            let key: (String, String) = (row.get(0)?, row.get(1)?);
            let project: Option<String> = row.get(2)?;
            Ok((key, (project, row.get::<_, Option<String>>(3)?)))
        },
    )?;
    let found: HashMap<_, _> = found.into_iter().collect();
    let of = |it: &LayoutProgram| (it.kind().to_owned(), it.id().to_string());
    for program in programs {
        let (project, run) = found.get(&of(program)).ok_or_else(tree::not_found)?;
        if run.is_some() {
            return Err(is_a_run());
        }
        if project.as_deref() != here.project.as_ref().map(Id::as_str) {
            return Err(tree::not_found());
        }
    }
    // Each is looked up by its key, however many programs have a tab somewhere.
    let elsewhere = db.rows(
        "SELECT w.kind, w.ref FROM json_each(?1) AS wanted
           CROSS JOIN work_layout_ref AS w
             ON w.kind IN ('terminal', 'coding_run') AND w.ref = wanted.value
         WHERE w.place_kind <> ?2 OR w.place_id <> ?3",
        [&ids, here.place.kind(), here.place.id()],
        |row| Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?)),
    )?;
    if programs.iter().any(|it| elsewhere.contains(&of(it))) {
        return Err(has_a_tab_elsewhere());
    }
    Ok(())
}

/// Move a program that has no tab, or one that the user does not come by, into
/// a stack. Also returns the layout that it was in, if that changed.
fn take(
    tx: &mut WriteTx<'_>,
    params: &TakeProgram,
) -> Result<(WorkLayout, Option<WorkLayout>), WorkspaceError> {
    let here = Here::find(tx, &params.place)?;
    let now = read(tx, &here)?;
    if now.version != params.base_version {
        return Err(stale());
    }
    let program = program_of(params.kind, &params.r#ref)?;
    let mut left = None;
    match place_of(tx, &program)? {
        None => {}
        // Somebody was faster, and it is where it should go.
        Some((place, _)) if place == here.place => return Ok((now, None)),
        Some((_, true)) => return Err(has_a_tab_elsewhere()),
        Some((place, false)) => {
            let there = Here::find(tx, &wire(&place))?;
            let was = read(tx, &there)?;
            let layout = tree::remove(was.layout, &there.place, &program);
            left = Some(keep(tx, &there, &layout, was.drawer.as_ref())?);
        }
    }
    let mut layout = now.layout;
    if !tree::add(&mut layout, &params.stack, &program) {
        return Err(refused(
            "pane_not_found",
            "the pane that it should go to is not there any more; choose another one",
        ));
    }
    let layout = tree::check(layout, &here.place)?;
    check_programs(tx, &here, &BTreeSet::from([program])).map_err(|err| match err.code() {
        "tab_not_found" => no_program(),
        _ => err,
    })?;
    Ok((keep(tx, &here, &layout, now.drawer.as_ref())?, left))
}

/// Where a program has its tab, and whether the user comes by there.
fn place_of(
    db: &impl Rows,
    program: &LayoutProgram,
) -> Result<Option<(LayoutPlace, bool)>, StoreError> {
    let found = db.one(
        "SELECT w.place_kind, w.place_id, s.state FROM work_layout_ref AS w
           LEFT JOIN session AS s ON w.place_kind = 'session' AND s.id = w.place_id
         WHERE w.kind = ?1 AND w.ref = ?2",
        [program.kind(), program.id().as_str()],
        |row| {
            let (kind, id): (String, String) = (row.get(0)?, row.get(1)?);
            Ok((kind, id, row.get::<_, Option<String>>(2)?))
        },
    )?;
    let place = |(kind, id, state): (String, String, Option<String>)| {
        let is_open = state.is_none_or(|it| it == SessionState::Open.as_str());
        Ok((LayoutPlace::from_columns(&kind, &id)?, is_open))
    };
    found.map(place).transpose()
}

/// Give the session what was arranged before there was one. Returns its layout,
/// and whether anything changed.
fn adopt(
    tx: &mut WriteTx<'_>,
    params: &AdoptWorkLayout,
) -> Result<(WorkLayout, bool), WorkspaceError> {
    let from = Here::find(tx, &Place::New(params.project_id.clone()))?;
    let here = Here::find(tx, &Place::Session(params.session_id.clone()))?;
    if here.project != from.project {
        return Err(refused(
            "session_not_found",
            "this session is not one of the project",
        ));
    }
    let now = read(tx, &here)?;
    let was = read(tx, &from)?;
    // Asked twice, or by two windows: the first time counts. What has been
    // arranged since stays.
    if now.version != 0 || was.version == 0 {
        return Ok((now, false));
    }
    let LayoutPlace::Session(session) = &here.place else {
        return Ok((now, false));
    };
    let layout = tree::adopt(was.layout, session);
    tx.forget_work_layout(&from.place)?;
    Ok((keep(tx, &here, &layout, now.drawer.as_ref())?, true))
}

/// Take away what a session has had open, when what was said in it is purged.
/// Returns the paths, for the purge. Its programs go on and have no tab then.
pub(super) fn forget_session(
    tx: &mut WriteTx<'_>,
    actor: Actor,
    session: &Id,
) -> Result<BTreeSet<ContentId>, StoreError> {
    tx.forget_work_layout(&LayoutPlace::Session(session.clone()))?;
    let files = tx.rows(
        "SELECT id, path_content_id FROM work_layout_file WHERE session_id = ?1",
        [session.as_str()],
        |row| Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?)),
    )?;
    if files.is_empty() {
        return Ok(BTreeSet::new());
    }
    let mut event = NewEvent::new(actor, "work_layout.files_forgotten", "session", session);
    let mut paths = BTreeSet::new();
    for (id, path) in files {
        let id = Id::parse(&id)?;
        event = event.row(RowChange::delete(
            "work_layout_file",
            [("id", (&id).into())],
        ));
        paths.insert(ContentId::parse(&path)?);
    }
    tx.append(event)?;
    Ok(paths)
}

/// The text that holds the path of a file, for tabs and the drawer of a session.
/// The same file gets the same one.
fn enter_file(tx: &mut WriteTx<'_>, params: &OpenFileRef) -> Result<LayoutFile, WorkspaceError> {
    let (session, folder) = check_folder(tx, params)?;
    let there = tx.one(
        "SELECT f.path_content_id FROM work_layout_file AS f
           JOIN content AS c ON c.id = f.path_content_id
         WHERE f.session_id = ?1 AND f.folder_id = ?2 AND c.body = ?3",
        [session.as_str(), folder.as_str(), &params.path],
        |row| row.get::<_, String>(0),
    )?;
    let r#ref = match there {
        Some(there) => there,
        None => {
            let id = Id::new();
            let path = tx.text(ContentKind::PATH, params.path.clone());
            tx.append(
                NewEvent::new(Actor::User, "work_layout.file_opened", "session", &session).row(
                    RowChange::insert(
                        "work_layout_file",
                        [("id", (&id).into())],
                        [
                            ("session_id", (&session).into()),
                            ("folder_id", (&folder).into()),
                            ("path_content_id", (&path).into()),
                            ("created_seq", Value::SEQ),
                        ],
                    ),
                ),
            )?;
            path.to_string()
        }
    };
    Ok(LayoutFile {
        r#ref,
        folder_id: folder.to_string(),
        path: StoredText::Text(params.path.clone()),
    })
}

fn check_folder(db: &impl Rows, params: &OpenFileRef) -> Result<(Id, Id), WorkspaceError> {
    let (session, found) = find_session(db, &params.session_id)?;
    let folder = Id::parse(&params.folder_id).map_err(|_| no_folder())?;
    if !folders::has(db, &found.project_id, folder.as_str())? {
        return Err(no_folder());
    }
    Ok((session, folder))
}

// Programs without a tab

/// The programs that run and have no tab, or have it in a session that is not
/// open any more. Those of another open session are left out: they are where the
/// user put them.
fn elsewhere(db: &impl Rows, project: Option<&str>) -> Result<Vec<ProgramElsewhere>, StoreError> {
    // `s.state` is NULL for a place that is no session, and then this is too.
    let found = db.rows(
        &format!(
            "SELECT p.kind, p.id, p.state, p.tool, p.name, n.body, w.place_kind, w.place_id, e.ts
             FROM (
                 SELECT 'terminal' AS kind, id, state, NULL AS tool, name_content_id AS name,
                   created_seq
                 FROM terminal
                 WHERE state = 'running' AND coding_run_id IS NULL AND project_id IS ?1
                 UNION ALL
                 SELECT 'coding_run', r.id, r.state, r.tool, t.name_content_id, r.created_seq
                 FROM coding_run AS r
                   LEFT JOIN terminal AS t ON t.coding_run_id = r.id AND t.created_seq =
                     (SELECT max(created_seq) FROM terminal WHERE coding_run_id = r.id)
                 WHERE r.project_id = ?1 AND ({GOES_ON} OR t.state = 'running')
               ) AS p
               JOIN events AS e ON e.seq = p.created_seq
               LEFT JOIN content AS n ON n.id = p.name
               LEFT JOIN work_layout_ref AS w ON w.kind = p.kind AND w.ref = p.id
               LEFT JOIN session AS s ON w.place_kind = 'session' AND s.id = w.place_id
             WHERE w.ref IS NULL OR s.state <> 'open'
             ORDER BY p.created_seq"
        ),
        [project],
        |row| {
            let place: (Option<String>, Option<String>) = (row.get(6)?, row.get(7)?);
            let program = ProgramElsewhere {
                kind: match row.get::<_, String>(0)?.as_str() {
                    "terminal" => ProgramKind::Terminal,
                    _ => ProgramKind::CodingRun,
                },
                r#ref: row.get(1)?,
                state: row.get(2)?,
                tool: row.get(3)?,
                name: text(row, 4, 5)?,
                was: None,
                created_at: row.get(8)?,
            };
            Ok((program, place.0.zip(place.1)))
        },
    )?;
    let with_place = found.into_iter().map(|(mut program, place)| {
        if let Some((kind, id)) = place {
            program.was = Some(wire(&LayoutPlace::from_columns(&kind, &id)?));
        }
        Ok(program)
    });
    with_place.collect()
}

/// The session of a project that was shown last, of those that are still open.
fn last(db: &impl Rows, project: &str) -> Result<LastSession, WorkspaceError> {
    let project = check_project(db, project)?;
    let session_id = db.one(
        "SELECT s.id FROM session AS s
           JOIN work_layout AS w ON w.place_kind = 'session' AND w.place_id = s.id
         WHERE s.project_id = ?1 AND s.kind = 'chat' AND s.state = 'open' AND w.shown IS NOT NULL
         ORDER BY w.shown DESC",
        [project.as_str()],
        |row| row.get(0),
    )?;
    Ok(LastSession { session_id })
}

impl WorkLayouts {
    pub(super) fn new(
        database: Database,
        subscriptions: Subscriptions,
        agents: Agents,
        files: Files,
        changes: Changes,
        clock: Clock,
    ) -> Self {
        Self {
            inner: Arc::new(Inner {
                database,
                subscriptions,
                agents,
                files,
                changes,
                clock,
            }),
        }
    }

    async fn read<T: Send + 'static>(
        &self,
        job: impl FnOnce(&goober_store::Reader<'_>) -> Result<T, WorkspaceError> + Send + 'static,
    ) -> Result<T, WorkspaceError> {
        self.inner.database.run(move |store| store.read(job)).await
    }

    async fn write<T: Send + 'static>(
        &self,
        job: impl FnOnce(&mut WriteTx<'_>) -> Result<T, WorkspaceError> + Send + 'static,
    ) -> Result<T, WorkspaceError> {
        let done = self.inner.database.run(move |store| store.write(job));
        Ok(done.await?.value)
    }

    pub async fn get(&self, place: Place) -> Result<WorkLayout, WorkspaceError> {
        self.read(move |r| read(r, &Here::find(r, &place)?)).await
    }

    /// Arrange a place. Nothing changes when somebody else has done so since
    /// `base_version`.
    async fn set(
        &self,
        _: &AppOrigin,
        params: SetWorkLayout,
    ) -> Result<WorkLayout, WorkspaceError> {
        let base = params.base_version;
        let kept = self.write(move |tx| set(tx, params)).await?;
        if kept.version != base {
            self.changed(&kept.place, kept.version);
        }
        Ok(kept)
    }

    async fn take(&self, _: &AppOrigin, params: TakeProgram) -> Result<WorkLayout, WorkspaceError> {
        let base = params.base_version;
        let (kept, left) = self.write(move |tx| take(tx, &params)).await?;
        if let Some(left) = left {
            self.changed(&left.place, left.version);
        }
        if kept.version != base {
            self.changed(&kept.place, kept.version);
        }
        Ok(kept)
    }

    async fn adopt(
        &self,
        _: &AppOrigin,
        params: AdoptWorkLayout,
    ) -> Result<WorkLayout, WorkspaceError> {
        let project = Place::New(params.project_id.clone());
        let (kept, is_new) = self.write(move |tx| adopt(tx, &params)).await?;
        if is_new {
            self.changed(&project, 0);
            self.changed(&kept.place, kept.version);
        }
        Ok(kept)
    }

    async fn touch(&self, _: &AppOrigin, place: Place) -> Result<Empty, WorkspaceError> {
        let shown = self.write(move |tx| {
            let here = Here::find(tx, &place)?;
            tx.show_work_layout(&here.place)?;
            Ok(Empty {})
        });
        shown.await
    }

    async fn file_ref(
        &self,
        _: &AppOrigin,
        params: OpenFileRef,
    ) -> Result<LayoutFile, WorkspaceError> {
        if params.path.len() > LayoutLimits::PATH_BYTES {
            return Err(refused(
                "file_path_too_long",
                format!(
                    "the path of this file is longer than the {} bytes that fit; it can be \
                     opened in another app",
                    LayoutLimits::PATH_BYTES
                ),
            ));
        }
        let asked = params.clone();
        self.read(move |r| check_folder(r, &asked)).await?;
        let OpenFileRef {
            folder_id, path, ..
        } = &params;
        if let Err(err) = self.inner.files.look_for(folder_id, path.clone()).await {
            // A file that was deleted has no text of its own any more, and a diff
            // that somebody wants to see.
            let is_gone = matches!(err.code(), "file_not_found" | "file_not_a_folder");
            if !is_gone || !self.was_there(folder_id, path).await {
                return Err(err);
            }
        }
        self.write(move |tx| enter_file(tx, &params)).await
    }

    /// Whether a file is in the commit that the folder is compared with.
    async fn was_there(&self, folder: &str, path: &str) -> bool {
        for compare in [CompareWith::Uncommitted, CompareWith::SinceBase] {
            let diff = self.inner.changes.diff(GetDiff {
                workspace_id: folder.to_owned(),
                path: path.to_owned(),
                old_path: None,
                compare,
                as_text: false,
                show_anyway: false,
                all_lines: false,
            });
            if diff.await.is_ok_and(|diff| diff.old.is_some()) {
                return true;
            }
        }
        false
    }

    pub async fn last(&self, project: String) -> Result<LastSession, WorkspaceError> {
        self.read(move |r| last(r, &project)).await
    }

    pub async fn find(&self, params: FindProgram) -> Result<ProgramPlace, WorkspaceError> {
        let program = program_of(params.kind, &params.r#ref)?;
        let place = self.read(move |r| Ok(place_of(r, &program)?)).await?;
        Ok(ProgramPlace {
            place: place.map(|(place, _)| wire(&place)),
        })
    }

    /// The programs that run where the user does not come by.
    pub async fn elsewhere(
        &self,
        project: Option<String>,
    ) -> Result<Vec<ProgramElsewhere>, WorkspaceError> {
        let list = self.read(move |r| {
            if let Some(project) = &project {
                check_project(r, project)?;
            }
            Ok(elsewhere(r, project.as_deref())?)
        });
        list.await
    }

    pub async fn marks(&self, project: String) -> Result<Vec<PlaceMarks>, WorkspaceError> {
        let agents = self.inner.agents.clone();
        let now = self.inner.clock.now();
        let marks = self.read(move |r| {
            let marks = marks::of(r, &agents, &project, now)?;
            check_project(r, &project)?;
            Ok(marks)
        });
        marks.await
    }

    pub async fn folders(&self, project: String) -> Result<Vec<ProjectFolder>, WorkspaceError> {
        let list = self.read(move |r| {
            let project = check_project(r, &project)?;
            Ok(folders::list(r, project.as_str())?)
        });
        list.await
    }

    /// Tell every window that a place is arranged in another way.
    fn changed(&self, place: &Place, version: i64) {
        let changed = json!(WorkLayoutChanged {
            place: place.clone(),
            version,
        });
        let sent = self
            .inner
            .subscriptions
            .live("work_layout.changed", changed);
        if let Err(err) = sent {
            tracing::warn!(%err, "could not say that tabs were arranged");
        }
    }
}

/// Everything the app can ask this service for.
#[rustfmt::skip]
pub(super) fn register(registry: &mut Registry, context: &Context) {
    let mut on = Methods { registry, service: context.work_layouts.clone() };
    on.add("work_layout.get", |it, _, p: InPlace| async move { it.get(p.place).await });
    on.add("work_layout.set", |it, origin, p: SetWorkLayout| async move { it.set(&origin, p).await });
    on.add("work_layout.adopt", |it, origin, p: AdoptWorkLayout| async move { it.adopt(&origin, p).await });
    on.add("work_layout.touch", |it, origin, p: InPlace| async move { it.touch(&origin, p.place).await });
    on.add("work_layout.last", |it, _, p: OfProject| async move { it.last(p.project_id).await });
    on.add("work_layout.marks", |it, _, p: OfProject| async move { it.marks(p.project_id).await });
    on.add("work_layout.elsewhere", |it, _, p: ListElsewhere| async move { it.elsewhere(p.project_id).await });
    on.add("work_layout.find", |it, _, p: FindProgram| async move { it.find(p).await });
    on.add("work_layout.take", |it, origin, p: TakeProgram| async move { it.take(&origin, p).await });
    on.add("work_layout.file_ref", |it, origin, p: OpenFileRef| async move { it.file_ref(&origin, p).await });
    on.add("workspace.folders", |it, _, p: OfProject| async move { it.folders(p.project_id).await });
}

struct Methods<'a> {
    registry: &'a mut Registry,
    service: WorkLayouts,
}

impl Methods<'_> {
    fn add<P, R, F, Fut>(&mut self, name: &'static str, job: F)
    where
        P: serde::de::DeserializeOwned + Send + 'static,
        R: serde::Serialize,
        F: Fn(WorkLayouts, AppOrigin, P) -> Fut + Send + Sync + 'static,
        Fut: Future<Output = Result<R, WorkspaceError>> + Send + 'static,
    {
        let service = self.service.clone();
        self.registry
            .method(name, move |origin: AppOrigin, params: P| {
                let done = job(service.clone(), origin, params);
                async move { done.await.map_err(ErrorBody::from) }
            });
    }
}
