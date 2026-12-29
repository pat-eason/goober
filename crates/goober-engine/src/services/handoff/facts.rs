//! All that a build starts with.
//!
//! [`Facts`] are read twice in the same way: for the preview, and in the
//! transaction that starts the build. As bytes they are what the user has agreed
//! to. A build starts only when they are the same to the byte.

use std::collections::BTreeSet;

use goober_agents::prompt::Guard;
use goober_protocol::decisions::HandoffDecisions;
use goober_protocol::handoff::{HandoffPart, HandoffPlacement, HandoffTask};
use goober_protocol::plan_documents::PlanDocumentMarks;
use goober_protocol::work_layout::{FolderKind, ProjectFolder};
use goober_protocol::workspace::StoredText;
use goober_store::{Id, StoreError};
use serde::Serialize;

use crate::bound::is_changed;
use crate::services::agents::{Found, argument, tool_of};
use crate::services::chat::{Place, last_deletion};
use crate::services::decisions::{for_envelope, since_preview};
use crate::services::plan_documents::{ForBuild, for_build};
use crate::services::tasks::{Asks, Handoff, KickoffBrief, Kickoffs};
use crate::services::threads::check_open;
use crate::services::work_layout::folders_of;
use crate::services::workspace::{Rows, WorkspaceError};

use super::refused;

/// What the user wants to build, and what of it they were shown. From this the
/// facts can be read again.
pub(super) struct Wanted {
    pub project: Id,
    pub session: Id,
    pub thread: Option<Id>,
    pub repository: Option<String>,
    /// As it was asked for. None means the project's own, whichever that is by
    /// then.
    pub tool: Option<String>,
    pub brief: Option<Brief>,
    pub asks: Asks,
    /// All that was shown of the decisions, also what is left out of the build. A
    /// change of either takes the preview back.
    pub decisions: HandoffDecisions,
    pub leave_out: BTreeSet<String>,
    pub placement: HandoffPlacement,
}

pub(super) enum Brief {
    Text(String),
    /// The version that was shown. What it says is read again each time.
    Document {
        id: Id,
        version: u32,
    },
}

/// Where a brief comes from, as in [`goober_protocol::handoff::BriefSource`]. It is in
/// the bytes, so that two kinds with the same words are two things. A kind says here
/// what identifies it, and what the user was shown beside the text.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub(super) enum Source {
    Text,
    Document(DocumentFact),
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub(super) struct DocumentFact {
    pub id: String,
    pub version: u32,
    /// The ids of its title and of its text.
    pub title: String,
    pub text: String,
    /// What stands for it: that somebody has written it after reading files, say.
    pub marks: PlanDocumentMarks,
    /// What the user was shown it against, and how much of it is new since.
    pub since: Option<u32>,
    pub lines_gone: u32,
    pub lines_new: u32,
}

impl DocumentFact {
    fn new(id: &Id, now: &ForBuild) -> Self {
        Self {
            id: id.to_string(),
            version: now.version,
            title: now.title.to_string(),
            text: now.body.to_string(),
            marks: now.changes.document.marks,
            since: now.changes.since,
            lines_gone: now.changes.lines_gone,
            lines_new: now.changes.lines_new,
        }
    }
}

impl Wanted {
    pub fn place(&self) -> Place {
        Place {
            session: self.session.clone(),
            thread: self.thread.clone(),
        }
    }

    /// What the build is told of the decisions, and what the user keeps from it.
    pub fn told(&self) -> (HandoffDecisions, HandoffDecisions) {
        let (mut told, mut kept) = (self.decisions.clone(), self.decisions.clone());
        told.decided.retain(|it| !self.leave_out.contains(&it.id));
        told.open.retain(|it| !self.leave_out.contains(&it.id));
        kept.decided.retain(|it| self.leave_out.contains(&it.id));
        kept.open.retain(|it| self.leave_out.contains(&it.id));
        kept.left_out = 0;
        (told, kept)
    }

    /// The brief for the text. `document` is what [`Read`] has found of it, and without
    /// that there is none.
    pub fn brief<'a>(&'a self, document: Option<&'a ForBuild>) -> Option<KickoffBrief<'a>> {
        match (self.brief.as_ref()?, document) {
            (Brief::Text(text), _) => Some(KickoffBrief::Text(text)),
            (Brief::Document { id, .. }, Some(now)) => Some(KickoffBrief::Document {
                id,
                version: now.version,
                title: &now.title_text,
                text: &now.text,
            }),
            (Brief::Document { .. }, None) => None,
        }
    }
}

/// The coding tool, as far as it says what a build is started as.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub(super) struct ToolFact {
    pub name: String,
    pub version: String,
    pub program: String,
}

impl ToolFact {
    pub fn of(tool: &Found) -> Self {
        Self {
            name: tool.name.to_owned(),
            version: tool.version.to_string(),
            program: tool.program().to_owned(),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub(super) struct FolderFact {
    pub id: String,
    pub repository: Option<String>,
    pub state: String,
    pub path: StoredText,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub(super) struct ThreadFact {
    pub id: String,
    pub open: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub(super) struct TasksFact {
    pub confirmation: Option<String>,
    pub tasks: Vec<HandoffTask>,
    pub left_out: Vec<HandoffTask>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub(super) struct DecisionsFact {
    pub told: HandoffDecisions,
    pub left_out: HandoffDecisions,
}

/// None stands for what is not there, or not as it was shown any more.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub(super) struct Facts {
    pub project: String,
    pub session: String,
    pub thread: Option<ThreadFact>,
    pub brief_source: Option<Source>,
    pub placement: HandoffPlacement,
    pub folder: Option<FolderFact>,
    pub branch: Option<String>,
    pub tool: ToolFact,
    pub tasks: Option<TasksFact>,
    pub decisions: Option<DecisionsFact>,
    /// With a brief that somebody has typed: the last time that something of the session
    /// was deleted for good. Those words can repeat it.
    pub deleted: Option<i64>,
    /// The argument for the tool, to the letter.
    pub text: Option<String>,
}

/// What was found beside the facts.
pub(super) struct Read {
    pub facts: Facts,
    /// Decisions that came into the plan since they were shown.
    pub decisions_since: HandoffDecisions,
    /// The plan document that is the brief, if it still has the version that was shown.
    pub document: Option<ForBuild>,
}

/// What has to be looked at before, because it is in no database.
pub(super) struct Outside<'a> {
    pub tool: ToolFact,
    pub guard: Guard,
    /// The branch that is checked out.
    pub branch: Option<&'a str>,
}

/// Read them. An error is something that no other preview would put right, or a
/// fault. That something is different is no error here.
pub(super) fn read(
    db: &impl Rows,
    wanted: &Wanted,
    kickoffs: &Kickoffs,
    outside: Outside<'_>,
) -> Result<Read, WorkspaceError> {
    let project = wanted.project.as_str();
    let thread = wanted.thread.as_ref().map(|id| {
        let open = is_so(check_open(db, &wanted.place()))?;
        Ok::<_, WorkspaceError>(ThreadFact {
            id: id.to_string(),
            open,
        })
    });
    let folder = unless_refused(folder_of(db, project, wanted.repository.as_deref()))?;
    // What the project or the settings say can have changed since it was looked for.
    let name = tool_of(db, project, wanted.tool.as_deref())?;
    let tool = ToolFact {
        name: name.to_owned(),
        ..outside.tool
    };

    let document = match &wanted.brief {
        Some(Brief::Document { id, version }) => {
            let now = unless_refused(for_build(db, &wanted.session, id.as_str()))?;
            now.filter(|it| it.version == *version)
        }
        Some(Brief::Text(_)) | None => None,
    };
    let brief_source = match &wanted.brief {
        Some(Brief::Text(_)) => Some(Source::Text),
        Some(Brief::Document { id, .. }) => {
            let now = document.as_ref().map(|it| DocumentFact::new(id, it));
            now.map(Source::Document)
        }
        None => None,
    };

    let (told, left_out) = wanted.told();
    let since = unless_changed(since_preview(db, &wanted.session, &wanted.decisions))?;
    let (is_same, decisions_since) = (since.is_some(), since.unwrap_or_default());
    let given = unless_changed(kickoffs.given(
        db,
        &Handoff {
            project: &wanted.project,
            session: &wanted.session,
            tool: name,
            asks: &wanted.asks,
            brief: wanted.brief(document.as_ref()),
            decisions: &for_envelope(&told),
        },
    ))?;
    let text = given.as_ref().map(|it| as_sent(&it.text, outside.guard));
    let confirmation = match &wanted.asks {
        Asks::Confirmed(id) => Some(id.to_string()),
        Asks::Without(_) | Asks::Nothing => None,
    };
    let facts = Facts {
        project: project.to_owned(),
        session: wanted.session.to_string(),
        thread: thread.transpose()?,
        brief_source,
        placement: wanted.placement,
        folder: folder.map(FolderFact::from),
        branch: outside.branch.map(str::to_owned),
        tool,
        tasks: given.map(|it| TasksFact {
            confirmation,
            tasks: it.tasks,
            left_out: it.left_out,
        }),
        decisions: is_same.then_some(DecisionsFact { told, left_out }),
        deleted: match &wanted.brief {
            Some(Brief::Text(_)) => last_deletion(db, &wanted.session)?,
            Some(Brief::Document { .. }) | None => None,
        },
        text: text.transpose()?,
    };
    Ok(Read {
        facts,
        decisions_since,
        document,
    })
}

/// The argument that the tool gets for this text.
pub(super) fn as_sent(text: &str, guard: Guard) -> Result<String, WorkspaceError> {
    match argument("brief", Some(text), guard) {
        Ok(argument) => Ok(argument.map_or_else(String::new, |it| it.as_str().to_owned())),
        Err(err) if err.code() == "prompt_too_long" => Err(refused(
            "handoff_too_large",
            "with everything written out, this is longer than a program can be given; shorten \
             the brief or leave something out",
        )),
        Err(err) => Err(err),
    }
}

fn is_so(checked: Result<(), WorkspaceError>) -> Result<bool, WorkspaceError> {
    Ok(unless_refused(checked)?.is_some())
}

/// None when it is not there, or not to be used.
fn unless_refused<T>(found: Result<T, WorkspaceError>) -> Result<Option<T>, WorkspaceError> {
    match found {
        Ok(it) => Ok(Some(it)),
        Err(WorkspaceError::Refused(_)) => Ok(None),
        Err(fault) => Err(fault),
    }
}

/// None when it is not what the user was shown.
fn unless_changed<T>(found: Result<T, WorkspaceError>) -> Result<Option<T>, WorkspaceError> {
    match found {
        Err(err) if is_changed(&err) => Ok(None),
        found => found.map(Some),
    }
}

impl From<ProjectFolder> for FolderFact {
    fn from(folder: ProjectFolder) -> Self {
        Self {
            id: folder.id,
            repository: folder.repository_id,
            state: folder.state,
            path: folder.path,
        }
    }
}

/// The folder that a build works in or is made from. One of several is never taken
/// because it comes first.
pub(super) fn folder_of(
    db: &impl Rows,
    project: &str,
    repository: Option<&str>,
) -> Result<ProjectFolder, WorkspaceError> {
    which(folders_of(db, project)?, repository)
}

fn which(
    folders: Vec<ProjectFolder>,
    repository: Option<&str>,
) -> Result<ProjectFolder, WorkspaceError> {
    let folders = folders.into_iter();
    let mut own = folders.filter(|it| it.kind == FolderKind::Project);
    if repository.is_some() {
        let its = own.find(|it| it.repository_id.as_deref() == repository);
        return its.ok_or_else(|| {
            refused(
                "repository_not_in_project",
                "repository_id: this project has no folder of such a repository",
            )
        });
    }
    match (own.next(), own.next()) {
        (Some(folder), None) => Ok(folder),
        (None, _) => Err(refused(
            "project_has_no_folder",
            "a coding tool needs a folder to work in, and this project has none; give it one \
             first",
        )),
        (Some(_), Some(_)) => Err(refused(
            "folder_needed",
            "repository_id: this project has several folders; say which one the build is for",
        )),
    }
}

impl Facts {
    /// What the user agrees to.
    pub fn bytes(&self) -> Result<Vec<u8>, WorkspaceError> {
        let written = serde_json::to_vec(self);
        written.map_err(|err| StoreError::Invalid(err.to_string()).into())
    }

    /// What is different in `now`.
    pub fn differences(&self, now: &Self) -> Vec<HandoffPart> {
        // All of them by name, so that nobody adds one and forgets it here.
        let Self {
            project: _,
            session: _,
            thread,
            brief_source,
            placement: _,
            folder,
            branch,
            tool,
            tasks,
            decisions,
            deleted,
            text: _,
        } = self;
        let parts = [
            // Nothing but a document can be another one by itself.
            (HandoffPart::Document, *brief_source != now.brief_source),
            (HandoffPart::Tasks, *tasks != now.tasks),
            (HandoffPart::Decisions, *decisions != now.decisions),
            (HandoffPart::Deleted, *deleted != now.deleted),
            (HandoffPart::Thread, *thread != now.thread),
            (HandoffPart::Tool, *tool != now.tool),
            (HandoffPart::Folder, *folder != now.folder),
            (HandoffPart::Branch, *branch != now.branch),
        ];
        let changed = parts.into_iter().filter(|(_, is)| *is);
        changed.map(|(part, _)| part).collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn folder(id: &str, kind: FolderKind, repository: Option<&str>) -> ProjectFolder {
        ProjectFolder {
            id: id.to_owned(),
            kind,
            repository_id: repository.map(str::to_owned),
            run_id: None,
            state: "ready".to_owned(),
            name: StoredText::Text(id.to_owned()),
            path: StoredText::Text(format!("/{id}")),
            branch: None,
            base: None,
        }
    }

    /// The folders of a project come from one place, which knows that there can be
    /// several. Nothing here asks the database for them.
    #[test]
    fn no_folder_is_looked_up_here() {
        let sources = [
            include_str!("../handoff.rs"),
            include_str!("build.rs"),
            include_str!("facts.rs"),
            include_str!("written_out.rs"),
        ];
        let query = ["FROM", "workspace"].join(" ");
        for source in sources {
            assert!(!source.contains(&query));
        }
    }

    /// Of several folders nobody but the user chooses one.
    #[test]
    fn one_folder_through_workspace_folders() {
        let found = |folders: &[ProjectFolder], repository: Option<&str>| match which(
            folders.to_vec(),
            repository,
        ) {
            Ok(folder) => folder.id,
            Err(err) => err.code().to_owned(),
        };
        let one = folder("one", FolderKind::Project, Some("r1"));
        let two = folder("two", FolderKind::Project, Some("r2"));
        let plain = folder("plain", FolderKind::Project, None);
        let build = folder("build", FolderKind::Build, Some("r1"));

        let with_build = [build.clone(), one.clone()];
        assert_eq!(found(&with_build, None), "one", "not that of another build");
        assert_eq!(found(&with_build, Some("r1")), "one");
        assert_eq!(found(&with_build, Some("r2")), "repository_not_in_project");
        assert_eq!(found(&[plain], Some("r1")), "repository_not_in_project");

        let several = [one, two, build.clone()];
        assert_eq!(found(&several, None), "folder_needed");
        assert_eq!(found(&several, Some("r2")), "two");
        assert_eq!(found(&[build], None), "project_has_no_folder");
        assert_eq!(found(&[], None), "project_has_no_folder");
    }
}
