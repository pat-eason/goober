//! Projects, and the one workspace that each of them has.

use std::path::Path;

use goober_protocol::reading::AgentReading;
use goober_protocol::workspace::{
    self as wire, CreateProject, Limits, ListProjects, NewWorkspace, NewWorktree, Page, Project,
    RenameProject, StoredText, Versioned,
};
use goober_store::{Actor, ContentKind, Id, LayoutPlace, NewEvent, Row, RowChange, Value, WriteTx};

use super::begun::is_begun;
use super::error::not_found;
use super::folders::{Folder, clear_of, overlap};
use super::provision::{NewProject, Worktree};
use super::rows::{Window, content_id, id, ids, same, some_text, text, versioned};
use super::words::{self, Look};
use super::{Rows, Workspace, WorkspaceError, channels, purge};
use crate::connection::AppOrigin;

/// The event that made it comes last.
const PROJECT: &str = "
    SELECT p.id, p.channel_id, p.name_content_id, n.body, p.purpose_content_id, u.body, p.color,
      p.icon, p.state, w.id, w.kind, w.state, w.path_content_id, l.body, w.branch_content_id,
      b.body, w.repository_id, p.created_seq, p.coding_tool,
      (SELECT json_group_array(m.agent_id ORDER BY m.rowid) FROM project_agent AS m
       WHERE m.project_id = p.id), p.tasks_suggest, p.decisions_suggest, p.agent_reading
    FROM project AS p
      JOIN workspace AS w ON w.project_id = p.id
      LEFT JOIN content AS n ON n.id = p.name_content_id
      LEFT JOIN content AS u ON u.id = p.purpose_content_id
      LEFT JOIN content AS l ON l.id = w.path_content_id
      LEFT JOIN content AS b ON b.id = w.branch_content_id";

fn project(row: &Row<'_>) -> rusqlite::Result<Project> {
    let reading: String = row.get(22)?;
    Ok(Project {
        id: row.get(0)?,
        channel_id: row.get(1)?,
        name: some_text(row, 2, 3)?,
        purpose: text(row, 4, 5)?,
        color: row.get(6)?,
        icon: row.get(7)?,
        state: row.get(8)?,
        coding_tool: row.get(18)?,
        agents: ids(row, 19)?,
        tasks_suggest: row.get(20)?,
        decisions_suggest: row.get(21)?,
        // The schema allows no other. Nobody reads anything without a yes.
        agent_reading: AgentReading::from_name(&reading).unwrap_or(AgentReading::NotTold),
        workspace: wire::Workspace {
            id: row.get(9)?,
            kind: row.get(10)?,
            state: row.get(11)?,
            path: some_text(row, 12, 13)?,
            branch: text(row, 14, 15)?,
            repository_id: row.get(16)?,
        },
    })
}

/// What a client said about a new project, checked as far as that goes without
/// the database.
struct Draft {
    channel: String,
    name: String,
    purpose: Option<String>,
    look: Look,
    agent_reading: AgentReading,
}

impl Draft {
    fn check(
        origin: Option<&AppOrigin>,
        actor: Actor,
        params: &CreateProject,
    ) -> Result<Self, WorkspaceError> {
        let purpose = params.purpose.clone().unwrap_or_default();
        Ok(Self {
            agent_reading: match params.agent_reading {
                None => AgentReading::NotTold,
                // It says what the user has answered, so nobody says it for them.
                Some(_) if origin.is_none() || actor != Actor::User => {
                    return Err(WorkspaceError::refused(
                        "only_the_user",
                        "whether agents may read files is for the user to say",
                    ));
                }
                Some(true) => AgentReading::On,
                Some(false) => AgentReading::Off,
            },
            channel: params.channel_id.clone(),
            name: words::name("name", &params.name)?,
            purpose: words::long("purpose", purpose, Limits::PURPOSE)?,
            look: Look::parse(params.color.as_deref(), params.icon.as_deref())?,
        })
    }
}

/// Where the files of a new project are.
enum Site {
    Folder { name: String, path: String },
    Worktree(Worktree),
}

impl Site {
    fn path(&self) -> &str {
        match self {
            Self::Folder { path, .. } => path,
            Self::Worktree(worktree) => &worktree.path,
        }
    }
}

impl Workspace {
    pub async fn project(&self, id: String) -> Result<Versioned<Project>, WorkspaceError> {
        self.read(move |r| versioned(r, find(r, &id)?.1)).await
    }

    /// Closed ones too, oldest first. Those of archived channels only when they
    /// or their channel are asked for.
    pub async fn projects(&self, params: ListProjects) -> Result<Page<Project>, WorkspaceError> {
        let window = Window::new(params.after, params.limit);
        self.read(move |r| {
            let sql = format!(
                "{PROJECT} WHERE p.created_seq > ?1 AND (?3 IS NULL OR p.channel_id = ?3)
                   AND (?3 IS NOT NULL OR ?4
                     OR p.channel_id IN (SELECT id FROM channel WHERE archived = 0))
                 ORDER BY p.created_seq LIMIT ?2"
            );
            let (channel, all) = (params.channel_id, params.with_archived);
            let found = r.rows(&sql, (window.after(), window.rows(), channel, all), |row| {
                Ok((row.get(17)?, project(row)?))
            })?;
            window.page(r, found)
        })
        .await
    }

    /// Without the proof that the app asked for it, nobody can say in there that
    /// agents may read the files.
    pub async fn create_project(
        &self,
        origin: Option<&AppOrigin>,
        actor: Actor,
        params: CreateProject,
    ) -> Result<Versioned<Project>, WorkspaceError> {
        let draft = Draft::check(origin, actor, &params)?;
        match params.workspace {
            NewWorkspace::Folder { path } => self.create_in_folder(actor, draft, path).await,
            NewWorkspace::Worktree(worktree) => {
                self.create_in_worktree(actor, draft, worktree).await
            }
        }
    }

    async fn create_in_folder(
        &self,
        actor: Actor,
        draft: Draft,
        path: String,
    ) -> Result<Versioned<Project>, WorkspaceError> {
        let root = self.worktrees_root().await?;
        let service = self.clone();
        // All of it on one thread that may block: a drive can take its time.
        let job = move |store: &goober_store::Store| {
            let folder = Folder::open(&path)?;
            let taken = store.read(|r| taken(r))?;
            // Outside of the transaction, or a drive that does not answer would
            // stop every other command.
            let ground = &service.inner.ground;
            ground.check(&folder, root.as_deref(), &taken)?;
            folder.confirm()?;
            let site = Site::Folder {
                name: folder.name().to_owned(),
                path: folder.path().to_owned(),
            };
            let (project, workspace) = (Id::new(), Id::new());
            store.write(move |tx| {
                record(tx, actor, &project, &workspace, draft, &site)?;
                answer(tx, &project)
            })
        };
        Ok(self.inner.database.run(job).await?.value)
    }

    async fn create_in_worktree(
        &self,
        actor: Actor,
        draft: Draft,
        worktree: NewWorktree,
    ) -> Result<Versioned<Project>, WorkspaceError> {
        let Some(provisioner) = self.inner.worktrees.get() else {
            return Err(WorkspaceError::refused(
                "workspace_kind_unavailable",
                "workspace: this engine cannot make worktrees yet",
            ));
        };
        let (project, workspace) = (Id::new(), Id::new());
        let planned = provisioner
            .plan(NewProject {
                actor,
                project: project.clone(),
                workspace: workspace.clone(),
                name: draft.name.clone(),
                worktree,
            })
            .await?;
        let site = Site::Worktree(planned.worktree().clone());
        let (id, its) = (project.clone(), workspace.clone());
        self.write(move |tx| record(tx, actor, &id, &its, draft, &site))
            .await?;
        if let Err(failed) = planned.create().await {
            let (id, code) = (project.clone(), failed.code().to_owned());
            let its = workspace.clone();
            let taken_back = self.write(move |tx| {
                if is_begun(tx, &id)? {
                    stay_without_folder(tx, &its, &code)?;
                    return Ok(false);
                }
                take_back(tx, actor, &id)?;
                Ok(true)
            });
            match taken_back.await {
                Ok(done) if done.value => {
                    purge::report(done.purge);
                    // What is kept about it outside of the database.
                    if let Err(err) = provisioner.let_go(workspace).await {
                        tracing::error!(%err, "could not let go of a project taken back");
                    }
                }
                Ok(_) => return self.project(project.to_string()).await,
                // The project stays in the state `creating`, and can be closed
                // and purged like any other.
                Err(err) => tracing::error!(%err, "could not take a project back"),
            }
            return Err(failed);
        }
        self.project(project.to_string()).await
    }

    /// The old name stays in the content table until `project.purge`. The
    /// event says under which id, which is what undoing a rename goes by.
    pub async fn rename_project(
        &self,
        actor: Actor,
        params: RenameProject,
    ) -> Result<Versioned<Project>, WorkspaceError> {
        let done = self.write(move |tx| rename(tx, actor, &params)).await?;
        Ok(done.value)
    }

    /// Its sessions stay as they are, and so do its files. Nobody else can use
    /// its folder until it is purged or forgotten.
    pub async fn close_project(
        &self,
        actor: Actor,
        id: String,
    ) -> Result<Versioned<Project>, WorkspaceError> {
        let done = self
            .write(move |tx| {
                let (id, now) = find(tx, &id)?;
                if now.state == wire::ProjectState::Open.as_str() {
                    let closed = [
                        ("state", wire::ProjectState::Closed.as_str().into()),
                        ("updated_seq", Value::SEQ),
                    ];
                    let row = RowChange::update("project", [("id", (&id).into())], closed);
                    tx.append(NewEvent::new(actor, "project.closed", "project", &id).row(row))?;
                }
                answer(tx, &id)
            })
            .await?;
        Ok(done.value)
    }

    /// Go on with a closed project. Its folder has to be where it was, and is
    /// looked at as for a new project. Its sessions stay as they are.
    pub async fn reopen_project(
        &self,
        actor: Actor,
        id: String,
    ) -> Result<Versioned<Project>, WorkspaceError> {
        let root = self.worktrees_root().await?;
        let service = self.clone();
        let job = move |store: &goober_store::Store| {
            let (now, others) = store.read(|r| {
                let (id, now) = find(r, &id)?;
                Ok::<_, WorkspaceError>((versioned(r, now)?, taken_by_others(r, &id)?))
            })?;
            if now.value.state == wire::ProjectState::Open.as_str() {
                return Ok(now);
            }
            let folder = Folder::open_stored(path_to_reopen(&now.value)?)?;
            if now.value.workspace.kind == wire::WorkspaceKind::Folder.as_str() {
                let ground = &service.inner.ground;
                ground.check(&folder, root.as_deref(), &others)?;
            } else {
                // Goober chose the place of a worktree, so only others matter.
                let others = others.iter().map(Path::new);
                clear_of(others.map(|other| folder.relation(other)))?;
            }
            // Nobody took the folder meanwhile, because a closed project keeps
            // its claim. But another client may have purged this one.
            let done = store.write(move |tx| {
                let (id, now) = find(tx, &id)?;
                if now.state != wire::ProjectState::Open.as_str() {
                    path_to_reopen(&now)?;
                    let open = [
                        ("state", wire::ProjectState::Open.as_str().into()),
                        ("updated_seq", Value::SEQ),
                    ];
                    let row = RowChange::update("project", [("id", (&id).into())], open);
                    tx.append(NewEvent::new(actor, "project.reopened", "project", &id).row(row))?;
                }
                answer(tx, &id)
            })?;
            Ok(done.value)
        };
        self.inner.database.run(job).await
    }
}

/// Where the files of a closed project have to be for it to be opened again.
fn path_to_reopen(project: &Project) -> Result<&str, WorkspaceError> {
    let state = project.workspace.state.as_str();
    match &project.workspace.path {
        StoredText::Purged => Err(WorkspaceError::refused(
            "project_purged",
            "this project was purged, so nobody knows where it was",
        )),
        StoredText::Text(_) if state == wire::WorkspaceState::Forgotten.as_str() => {
            Err(WorkspaceError::refused(
                "workspace_forgotten",
                "the folder of this project was given up; make a new project for it",
            ))
        }
        StoredText::Text(_) if state == wire::WorkspaceState::Trashed.as_str() => {
            Err(WorkspaceError::refused(
                "folder_not_found",
                "the folder of this project is in the Trash",
            ))
        }
        StoredText::Text(path) => Ok(path),
    }
}

/// Like [`taken`], without the project's own.
fn taken_by_others(db: &impl Rows, project: &Id) -> Result<Vec<String>, WorkspaceError> {
    Ok(db.rows(
        "SELECT path FROM path_claim WHERE owner_id NOT IN (
           SELECT id FROM workspace WHERE project_id = ?1
           UNION ALL SELECT id FROM build_worktree WHERE project_id = ?1)",
        [project.as_str()],
        |row| row.get(0),
    )?)
}

pub(in crate::services) fn find(
    db: &impl Rows,
    text_id: &str,
) -> Result<(Id, Project), WorkspaceError> {
    let id = id(text_id).ok_or_else(|| not_found("project"))?;
    let sql = format!("{PROJECT} WHERE p.id = ?1");
    let found = db.one(&sql, [id.as_str()], project)?;
    let found = found.ok_or_else(|| not_found("project"))?;
    Ok((id, found))
}

/// Refuse a project that is closed.
pub(super) fn check_open(project: &Project) -> Result<(), WorkspaceError> {
    if project.state != wire::ProjectState::Open.as_str() {
        return Err(WorkspaceError::refused(
            "project_closed",
            "this project is closed",
        ));
    }
    Ok(())
}

pub(super) fn answer(tx: &WriteTx<'_>, id: &Id) -> Result<Versioned<Project>, WorkspaceError> {
    versioned(tx, find(tx, id.as_str())?.1)
}

/// The path of every workspace and build worktree that is not forgotten.
fn taken(db: &impl Rows) -> Result<Vec<String>, WorkspaceError> {
    Ok(db.rows("SELECT path FROM path_claim", [], |row| row.get(0))?)
}

/// Store a project and its workspace.
fn record(
    tx: &mut WriteTx<'_>,
    actor: Actor,
    project: &Id,
    workspace: &Id,
    draft: Draft,
    site: &Site,
) -> Result<(), WorkspaceError> {
    let (channel, now) = channels::find(tx, &draft.channel)?;
    channels::check_listed(&now)?;
    // Another client may have taken the folder since it was looked at. Both
    // paths are the drive's own spelling, so comparing letters is enough here.
    let taken = taken(tx)?;
    let path = Path::new(site.path());
    clear_of(taken.iter().map(|other| overlap(path, Path::new(other))))?;
    let (color, icon) = draft.look.or_next(tx, "project")?;

    let name = tx.text(ContentKind::NAME, draft.name);
    let purpose = draft
        .purpose
        .map(|purpose| tx.text(ContentKind::PURPOSE, purpose));
    tx.append(
        NewEvent::new(actor, "project.created", "project", project)
            .data("channel_id", &channel)
            .data("workspace_id", workspace)
            .row(RowChange::insert(
                "project",
                [("id", project.into())],
                [
                    ("channel_id", (&channel).into()),
                    ("name_content_id", (&name).into()),
                    ("purpose_content_id", purpose.as_ref().into()),
                    ("color", color.into()),
                    ("icon", icon.into()),
                    ("state", wire::ProjectState::Open.as_str().into()),
                    ("agent_reading", draft.agent_reading.as_str().into()),
                    ("created_seq", Value::SEQ),
                    ("updated_seq", Value::SEQ),
                ],
            )),
    )?;

    let path = tx.text(ContentKind::PATH, site.path());
    let mut set = vec![
        ("project_id", project.into()),
        ("path_content_id", (&path).into()),
        ("created_seq", Value::SEQ),
        ("updated_seq", Value::SEQ),
    ];
    let event = NewEvent::new(actor, "workspace.created", "workspace", workspace)
        .data("project_id", project);
    let event = match site {
        Site::Folder { name, .. } => {
            let name = tx.text(ContentKind::NAME, name);
            set.extend([
                ("kind", wire::WorkspaceKind::Folder.as_str().into()),
                ("state", wire::WorkspaceState::Ready.as_str().into()),
                ("created_by_goober", false.into()),
                ("name_content_id", (&name).into()),
            ]);
            event.data("created_by_goober", false)
        }
        Site::Worktree(worktree) => {
            let name = tx.text(ContentKind::NAME, &worktree.name);
            let branch = tx.text(ContentKind::BRANCH, &worktree.branch);
            let base_ref = tx.text(ContentKind::BRANCH, &worktree.base_ref);
            let commit = Value::commit(&worktree.base_commit)?;
            set.extend([
                ("kind", wire::WorkspaceKind::Worktree.as_str().into()),
                ("state", wire::WorkspaceState::Creating.as_str().into()),
                ("created_by_goober", true.into()),
                ("repository_id", (&worktree.repository).into()),
                ("base_ref_content_id", (&base_ref).into()),
                ("base_commit", commit.clone()),
                ("name_content_id", (&name).into()),
                ("branch_content_id", (&branch).into()),
            ]);
            event
                .data("created_by_goober", true)
                .data("base_commit", commit)
        }
    };
    let row = RowChange::insert("workspace", [("id", workspace.into())], set);
    tx.append(event.row(row))?;
    Ok(())
}

/// For a worktree that could not be made while somebody was writing in the
/// project already. What was said stays, and the folder is missing.
fn stay_without_folder(
    tx: &mut WriteTx<'_>,
    workspace: &Id,
    code: &str,
) -> Result<(), WorkspaceError> {
    let state = wire::WorkspaceState::Missing.as_str();
    let row = RowChange::update(
        "workspace",
        [("id", workspace.into())],
        [("state", state.into()), ("updated_seq", Value::SEQ)],
    );
    let event = NewEvent::new(
        Actor::System,
        "workspace.create_failed",
        "workspace",
        workspace,
    );
    let event = event
        .data("code", Value::token(code)?)
        .data("directory_left", false)
        .data("branch_left", false);
    tx.append(event.row(row))?;
    Ok(())
}

/// Undo [`record`] for a worktree that could not be made, with the sessions in
/// which nobody has begun anything.
fn take_back(tx: &mut WriteTx<'_>, actor: Actor, project: &Id) -> Result<(), WorkspaceError> {
    let mut texts = purge::own_texts(tx, project)?;
    let sessions = tx.rows(
        "SELECT id FROM session WHERE project_id = ?1 ORDER BY created_seq",
        [project.as_str()],
        |row| row.get::<_, String>(0),
    )?;
    for session in sessions {
        let session = Id::parse(&session)?;
        texts.extend(purge::every_text(
            tx,
            "session",
            session.as_str(),
            "title_content_id",
        )?);
        tx.forget_work_layout(&LayoutPlace::Session(session.clone()))?;
        tx.append(
            NewEvent::new(actor, "session.taken_back", "session", &session)
                .data("project_id", project)
                .row(RowChange::delete(
                    "session_agent",
                    [("session_id", (&session).into())],
                ))
                .row(RowChange::delete("session", [("id", (&session).into())])),
        )?;
    }
    // What a window has arranged for the session that it does not have yet.
    tx.forget_work_layout(&LayoutPlace::New(project.clone()))?;
    tx.append(
        NewEvent::new(actor, "project.taken_back", "project", project)
            .row(RowChange::delete(
                "workspace",
                [("project_id", project.into())],
            ))
            // Making a worktree takes a while, and a client can do this then.
            .row(RowChange::delete(
                "project_agent",
                [("project_id", project.into())],
            ))
            .row(RowChange::delete("project", [("id", project.into())])),
    )?;
    tx.purge(actor, &texts)?;
    Ok(())
}

pub(super) fn rename(
    tx: &mut WriteTx<'_>,
    actor: Actor,
    params: &RenameProject,
) -> Result<Versioned<Project>, WorkspaceError> {
    let new = words::name("name", &params.name)?;
    let (id, now) = find(tx, &params.id)?;
    check_open(&now)?;
    if !same(Some(&now.name), Some(&new)) {
        let old = content_id(
            tx,
            "SELECT name_content_id FROM project WHERE id = ?1",
            [id.as_str()],
        )?;
        let new = tx.text(ContentKind::NAME, new);
        tx.append(
            NewEvent::new(actor, "project.renamed", "project", &id)
                .data("name_content_id", &new)
                .data("previous_name_content_id", old.as_ref())
                .row(RowChange::update(
                    "project",
                    [("id", (&id).into())],
                    [
                        ("name_content_id", (&new).into()),
                        ("updated_seq", Value::SEQ),
                    ],
                )),
        )?;
    }
    answer(tx, &id)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Whoever makes a project without the app, the assistant for one, can't say
    /// that agents may read its files.
    #[test]
    fn nobody_says_yes_to_reading_for_the_user() {
        let check = |agent_reading: Option<bool>| {
            let params = CreateProject {
                channel_id: String::new(),
                name: "Pond".to_owned(),
                purpose: None,
                color: None,
                icon: None,
                agent_reading,
                workspace: NewWorkspace::Folder {
                    path: "/x".to_owned(),
                },
            };
            let draft = Draft::check(None, Actor::User, &params);
            draft
                .map(|it| it.agent_reading)
                .map_err(|err| err.code().to_owned())
        };
        assert_eq!(check(None), Ok(AgentReading::NotTold));
        for says in [true, false] {
            assert_eq!(check(Some(says)), Err("only_the_user".to_owned()));
        }
    }

    /// States that only other services bring about.
    #[test]
    fn a_project_without_its_folder_is_not_reopened() {
        let closed = |state: wire::WorkspaceState, path: StoredText| {
            let project = Project {
                id: String::new(),
                channel_id: String::new(),
                name: StoredText::Purged,
                purpose: None,
                color: "rose".to_owned(),
                icon: "cart".to_owned(),
                coding_tool: None,
                state: "closed".to_owned(),
                agents: Vec::new(),
                tasks_suggest: true,
                decisions_suggest: true,
                agent_reading: AgentReading::NotTold,
                workspace: wire::Workspace {
                    id: String::new(),
                    kind: "worktree".to_owned(),
                    state: state.as_str().to_owned(),
                    path,
                    branch: None,
                    repository_id: None,
                },
            };
            let answer = path_to_reopen(&project).map(str::to_owned);
            answer.map_err(|err| err.code().to_owned())
        };
        let path = || StoredText::Text("/x".to_owned());
        use wire::WorkspaceState::{Forgotten, Missing, Ready, Trashed};
        for (state, path, answer) in [
            (Ready, path(), Ok("/x")),
            // It may have come back. Opening it tells.
            (Missing, path(), Ok("/x")),
            (Trashed, path(), Err("folder_not_found")),
            (Forgotten, path(), Err("workspace_forgotten")),
            (Forgotten, StoredText::Purged, Err("project_purged")),
            (Ready, StoredText::Purged, Err("project_purged")),
        ] {
            let answer = answer.map(str::to_owned).map_err(str::to_owned);
            assert_eq!(closed(state, path), answer, "{state:?}");
        }
    }
}
