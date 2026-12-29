//! The list of repositories.

use std::collections::{BTreeSet, HashSet};
use std::path::{Path, PathBuf};
use std::time::{Duration, UNIX_EPOCH};

use goober_protocol::project_workspace::{
    self as wire, AddRepository, CheckCopyFiles, CheckedOut, CopyFilesChecked, FetchRepository,
    FindPullRequest, PullRequestFound, RemoteFetched, RepositoryDetails, RepositoryFetched,
    RepositoryRefs, SetSetup, SetupSaved, UpdateRepository, WorkspaceLimits,
};
use goober_protocol::workspace::{
    ListAll, Page, ProjectState, StoredText, TextPurge, Versioned, WorkspaceState,
};
use goober_store::{
    Actor, ContentId, ContentKind, Id, NewEvent, Row, RowChange, StoreError, Value, WriteTx,
};
use goober_worktree::{
    Address, PullLink, Refused, Repository, check_sources, folder_name, host_of,
};

use crate::connection::AppOrigin;
use crate::services::workspace::folders::Folder;
use crate::services::workspace::rows::{Window, content_id, id, some_text, text, versioned};
use crate::services::workspace::{Rows, WorkspaceError, purge, words};

use super::{COPY, ProjectWorkspaces, blocking, refused};

/// How long to wait for a workspace that is being made from a repository that
/// is to be removed.
const REMOVAL: Duration = Duration::from_secs(5);

/// The most repositories that are looked at for the one that a link is about.
const SEARCHED: i64 = 200;

/// What is stored about a repository.
#[derive(Debug, Clone)]
pub(in crate::services) struct Known {
    pub(super) id: Id,
    pub(in crate::services) wire: wire::Repository,
    pub(in crate::services) setup: Option<String>,
    /// Another one after each change, also back to what there was before.
    pub(in crate::services) setup_id: Option<String>,
    pub(in crate::services) copy_files: Vec<String>,
    pub(in crate::services) copy_id: Option<String>,
    /// None once it was removed, like the next one.
    main_path: Option<String>,
    pub(in crate::services) common_dir: Option<PathBuf>,
}

impl Known {
    pub(super) fn name(&self) -> &str {
        shown(Some(&self.wire.name)).unwrap_or_default()
    }

    pub(super) fn default_base_ref(&self) -> Option<&str> {
        shown(self.wire.default_base_ref.as_ref())
    }

    fn details(self) -> RepositoryDetails {
        RepositoryDetails {
            repository: self.wire,
            setup_command: self.setup,
            setup_command_id: self.setup_id,
            copy_files: self.copy_files,
        }
    }
}

fn shown(text: Option<&StoredText>) -> Option<&str> {
    match text? {
        StoredText::Text(text) => Some(text),
        StoredText::Purged => None,
    }
}

const REPOSITORY: &str = "
    SELECT r.id, r.name_content_id, n.body, r.main_path_content_id, m.body,
      r.default_base_ref_content_id, d.body, s.body, c.body, r.removed_seq IS NOT NULL,
      r.git_common_dir, r.created_seq, r.setup_content_id, r.copy_content_id
    FROM repository AS r
      LEFT JOIN content AS n ON n.id = r.name_content_id
      LEFT JOIN content AS m ON m.id = r.main_path_content_id
      LEFT JOIN content AS d ON d.id = r.default_base_ref_content_id
      LEFT JOIN content AS s ON s.id = r.setup_content_id
      LEFT JOIN content AS c ON c.id = r.copy_content_id";

/// The columns with text. All of it goes when a repository is removed.
const TEXTS: [&str; 6] = [
    "git_common_dir_content_id",
    "main_path_content_id",
    "default_base_ref_content_id",
    "name_content_id",
    "setup_content_id",
    "copy_content_id",
];

fn repository(row: &Row<'_>) -> rusqlite::Result<wire::Repository> {
    Ok(wire::Repository {
        id: row.get(0)?,
        name: some_text(row, 1, 2)?,
        main_path: some_text(row, 3, 4)?,
        default_base_ref: text(row, 5, 6)?,
        has_setup: row.get::<_, Option<String>>(7)?.is_some(),
        removed: row.get(9)?,
    })
}

pub(in crate::services) fn find(db: &impl Rows, text_id: &str) -> Result<Known, WorkspaceError> {
    let missing = || refused("repository_not_found", "there is no such repository");
    let id = id(text_id).ok_or_else(missing)?;
    let sql = format!("{REPOSITORY} WHERE r.id = ?1");
    let found = db.one(&sql, [id.as_str()], |row| {
        let files: Option<String> = row.get(8)?;
        let common_dir: Option<String> = row.get(10)?;
        Ok(Known {
            id: id.clone(),
            wire: repository(row)?,
            setup: row.get(7)?,
            setup_id: row.get(12)?,
            // Goober wrote it as a JSON list.
            copy_files: files
                .and_then(|files| serde_json::from_str(&files).ok())
                .unwrap_or_default(),
            copy_id: row.get(13)?,
            main_path: row.get(4)?,
            common_dir: common_dir.map(PathBuf::from),
        })
    })?;
    found.ok_or_else(missing)
}

/// One that new workspaces can be made from.
fn find_in_use(db: &impl Rows, id: &str) -> Result<Known, WorkspaceError> {
    let known = find(db, id)?;
    if known.wire.removed {
        return Err(refused(
            "repository_not_found",
            "this repository was removed; add it again",
        ));
    }
    Ok(known)
}

fn answer(tx: &WriteTx<'_>, id: &Id) -> Result<Versioned<RepositoryDetails>, WorkspaceError> {
    versioned(tx, find(tx, id.as_str())?.details())
}

/// The event that says when Goober has fetched.
const FETCHED: &str = "repository.fetched";

fn fetched_by_goober(db: &impl Rows, id: &Id) -> Result<Option<i64>, WorkspaceError> {
    let sql = "SELECT max(ts) FROM events
        WHERE entity_type = 'repository' AND entity_id = ?1 AND kind = ?2";
    let found = db.one(sql, [id.as_str(), FETCHED], |row| {
        row.get::<_, Option<i64>>(0)
    })?;
    Ok(found.flatten())
}

/// The pull request that a link is about. The link isn't repeated.
fn pull_link(link: &str) -> Result<PullLink, WorkspaceError> {
    PullLink::read(link).ok_or_else(|| {
        refused(
            "link_not_pull_request",
            "this is not the link of a pull request: https://github.com/<owner>/<name>/pull/<number>",
        )
    })
}

/// The first remote that a pull request is at.
fn remote_of(there: Vec<Address>, pull: &PullLink) -> Option<Address> {
    there.into_iter().find(|it| pull.is_at(&it.address))
}

/// The folder whose path the client sent, or that is stored. A drive can take
/// its time.
async fn open_folder(path: String, stored: bool) -> Result<PathBuf, WorkspaceError> {
    blocking(move || {
        let folder = if stored {
            Folder::open_stored(&path)
        } else {
            Folder::open(&path)
        };
        Ok(PathBuf::from(folder?.path()))
    })
    .await
}

/// A name for the list that says the same as the name of the folder.
fn name_of(top: &Path) -> Result<String, WorkspaceError> {
    let folder = top.file_name().and_then(|it| it.to_str());
    let folder = folder.unwrap_or("repository");
    match words::name("name", folder) {
        Ok(name) if folder_name(&name, "repository").is_ok() => Ok(name),
        _ => Ok(folder_name(folder, "repository").unwrap_or_else(|_| "repository".to_owned())),
    }
}

fn check_name(name: &str) -> Result<String, WorkspaceError> {
    let name = words::name("name", name)?;
    folder_name(&name, "repository")?;
    Ok(name)
}

impl ProjectWorkspaces {
    pub async fn repository(
        &self,
        id: String,
    ) -> Result<Versioned<RepositoryDetails>, WorkspaceError> {
        self.read(move |r| versioned(r, find(r, &id)?.details()))
            .await
    }

    /// Removed ones too, oldest first.
    pub async fn repositories(
        &self,
        params: ListAll,
    ) -> Result<Page<wire::Repository>, WorkspaceError> {
        let window = Window::new(params.after, params.limit);
        self.read(move |r| {
            let sql =
                format!("{REPOSITORY} WHERE r.created_seq > ?1 ORDER BY r.created_seq LIMIT ?2");
            let found = r.rows(&sql, (window.after(), window.rows()), |row| {
                Ok((row.get(11)?, repository(row)?))
            })?;
            window.page(r, found)
        })
        .await
    }

    pub(super) async fn known(&self, id: String) -> Result<Known, WorkspaceError> {
        self.read(move |r| find_in_use(r, &id)).await
    }

    /// Also one that was removed.
    pub(in crate::services) async fn any_repository(
        &self,
        id: Id,
    ) -> Result<Known, WorkspaceError> {
        self.read(move |r| find(r, id.as_str())).await
    }

    pub async fn add_repository(
        &self,
        actor: Actor,
        params: AddRepository,
    ) -> Result<Versioned<RepositoryDetails>, WorkspaceError> {
        let name = params.name.as_deref().map(check_name).transpose()?;
        let folder = open_folder(params.main_path, false).await?;
        let git = self.git();
        let found = git.inspect(&folder).await?;
        let base = match params.default_base_ref.filter(|it| !it.is_empty()) {
            Some(base) => Some(git.base(&found, Some(&base)).await?.name),
            None => None,
        };
        let name = match name {
            Some(name) => name,
            None => name_of(&found.top)?,
        };
        let done = self.write(move |tx| add(tx, actor, &found, name, base));
        Ok(done.await?.value)
    }

    /// The old name stays in the content table until the repository is removed.
    pub async fn update_repository(
        &self,
        actor: Actor,
        params: UpdateRepository,
    ) -> Result<Versioned<RepositoryDetails>, WorkspaceError> {
        let name = params.name.as_deref().map(check_name).transpose()?;
        let known = self.known(params.id).await?;
        let base = match params.default_base_ref {
            None => None,
            Some(base) if base.is_empty() => Some(None),
            Some(base) => {
                let found = self.at_hand(&known).await?;
                Some(Some(self.git().base(&found, Some(&base)).await?.name))
            }
        };
        let done = self.write(move |tx| {
            let now = find_in_use(tx, known.id.as_str())?;
            let mut set = Vec::new();
            if let Some(name) = name.filter(|name| name != now.name()) {
                let name = tx.text(ContentKind::NAME, name);
                set.push(("name_content_id", (&name).into()));
            }
            if let Some(base) = base.filter(|base| base.as_deref() != now.default_base_ref()) {
                let base = base.map(|base| tx.text(ContentKind::BRANCH, base));
                set.push(("default_base_ref_content_id", base.as_ref().into()));
            }
            change(tx, actor, "repository.updated", &now.id, set)?;
            answer(tx, &now.id)
        });
        Ok(done.await?.value)
    }

    /// Look at a repository that is in the list, where the list says it is.
    pub(in crate::services) async fn at_hand(
        &self,
        known: &Known,
    ) -> Result<Repository, WorkspaceError> {
        let gone = || {
            refused(
                "repository_missing",
                "the main checkout of this repository is not where it was",
            )
        };
        let path = known.main_path.clone().ok_or_else(gone)?;
        let folder = open_folder(path, true).await.map_err(|_| gone())?;
        let found = self.git().inspect(&folder).await?;
        if Some(&found.common_dir) != known.common_dir.as_ref() || found.top != folder {
            return Err(refused(
                "repository_changed",
                "there is another repository now where this one was",
            ));
        }
        Ok(found)
    }

    pub async fn repository_refs(&self, id: String) -> Result<RepositoryRefs, WorkspaceError> {
        let known = self.known(id).await?;
        let found = self.at_hand(&known).await?;
        let refs = self.git().refs(&found).await?;
        // Without them nothing can be fetched, and all of the rest is of use.
        let there = self.git().addresses(&found, refs.remotes.clone()).await;
        let hosts = there.unwrap_or_default().into_iter();
        let mut hosts: Vec<_> = hosts.filter_map(|it| host_of(&it.address)).collect();
        let mut seen = HashSet::new();
        hosts.retain(|it| seen.insert(it.clone()));
        let in_files = blocking(move || Ok(found.fetched_at())).await?;
        let in_files = in_files.and_then(|it| it.duration_since(UNIX_EPOCH).ok());
        let in_files = in_files.and_then(|it| i64::try_from(it.as_millis()).ok());
        let own = self.read(move |r| fetched_by_goober(r, &known.id)).await?;
        let checked_out = refs.checked_out.into_iter();
        Ok(RepositoryRefs {
            names: refs.names,
            truncated: refs.truncated,
            current: refs.current,
            suggested: refs.suggested,
            remotes: refs.remotes,
            hosts,
            checked_out: checked_out
                .map(|(name, path)| CheckedOut { name, path })
                .collect(),
            fetched_at: in_files.max(own),
        })
    }

    /// Get what is new at the remotes. It uses the network and the user's own
    /// sign-in there, so it takes a click: only the app has an [`AppOrigin`].
    pub async fn fetch(
        &self,
        _origin: &AppOrigin,
        params: FetchRepository,
    ) -> Result<RepositoryFetched, WorkspaceError> {
        let pull = params.pull_request.as_deref().map(pull_link).transpose()?;
        let known = self.known(params.id).await?;
        let found = self.at_hand(&known).await?;
        let held = self.inner.fetches.hold(&found.common_dir, Duration::ZERO);
        let _held = held.await.map_err(|_| {
            refused(
                "fetch_running",
                "this repository is being fetched already; it takes a moment",
            )
        })?;
        if let Some(pull) = pull {
            let fetched = self.fetch_pull_request(&found, &pull, &params.hosts);
            let fetched = fetched.await?;
            self.note_fetched(&known.id).await?;
            return Ok(fetched);
        }
        let is_meant = |address: &str| Some(params.hosts.contains(&host_of(address)?));
        let all = self.git().fetch(&found, &is_meant).await?;
        if all.iter().any(|it| it.problem.is_none()) {
            self.note_fetched(&known.id).await?;
        }
        let remotes = all.into_iter().map(|it| RemoteFetched {
            name: it.remote,
            code: it.problem.map(|why| why.code.to_owned()),
        });
        Ok(RepositoryFetched {
            remotes: remotes.collect(),
            branch: None,
        })
    }

    async fn fetch_pull_request(
        &self,
        repository: &Repository,
        pull: &PullLink,
        seen: &[String],
    ) -> Result<RepositoryFetched, WorkspaceError> {
        let git = self.git();
        let found = remote_of(self.addresses(repository).await?, pull);
        let Address { remote, .. } = found.ok_or_else(|| {
            refused(
                "pull_request_elsewhere",
                "this pull request is of another repository",
            )
        })?;
        let number = pull.number();
        let is_meant = |address: &str| {
            let host = host_of(address)?;
            Some(pull.is_at(address) && (seen.is_empty() || seen.contains(&host)))
        };
        let fetched = git.fetch_pull_request(repository, &remote, number, &is_meant);
        let branch = fetched.await?;
        Ok(RepositoryFetched {
            remotes: vec![RemoteFetched {
                name: remote,
                code: None,
            }],
            branch: Some(branch),
        })
    }

    /// Git writes down no time of its own here: see `goober_worktree`'s `fetch.rs`.
    async fn note_fetched(&self, id: &Id) -> Result<(), WorkspaceError> {
        let id = id.clone();
        let done = self.write(move |tx| {
            let event = NewEvent::new(Actor::User, FETCHED, "repository", &id);
            Ok(tx.append(event).map(|_| ())?)
        });
        done.await.map(|_| ())
    }

    /// Those that matter most first.
    async fn addresses(&self, repository: &Repository) -> Result<Vec<Address>, Refused> {
        let git = self.git();
        let remotes = git.refs(repository).await?.remotes;
        git.addresses(repository, remotes).await
    }

    /// Which repository in the list has a remote that a pull request is at. Only
    /// looks at their settings, one after the other.
    pub async fn find_pull_request(
        &self,
        params: FindPullRequest,
    ) -> Result<PullRequestFound, WorkspaceError> {
        let pull = pull_link(&params.link)?;
        let all = self
            .read(|r| {
                let sql = "SELECT id FROM repository WHERE removed_seq IS NULL
                    ORDER BY created_seq LIMIT ?1";
                Ok(r.rows(sql, [SEARCHED], |row| row.get::<_, String>(0))?)
            })
            .await?;
        for id in all {
            let Ok(known) = self.known(id).await else {
                continue;
            };
            // One that is gone, or that git can't read, is not the one.
            let Ok(found) = self.at_hand(&known).await else {
                continue;
            };
            let there = self.addresses(&found).await.unwrap_or_default();
            if let Some(at) = remote_of(there, &pull) {
                return Ok(PullRequestFound {
                    repository_id: Some(known.id.to_string()),
                    host: host_of(&at.address),
                });
            }
        }
        Ok(PullRequestFound {
            repository_id: None,
            host: None,
        })
    }

    pub async fn check_copy_files(
        &self,
        params: CheckCopyFiles,
    ) -> Result<CopyFilesChecked, WorkspaceError> {
        let known = self.known(params.id).await?;
        let checked = self.look_at_files(&known, &params.copy_files).await?;
        let code = |it: Result<(), Refused>| it.err().map(|why| why.code.to_owned());
        Ok(CopyFilesChecked {
            codes: checked.into_iter().map(code).collect(),
        })
    }

    async fn look_at_files(
        &self,
        known: &Known,
        files: &[String],
    ) -> Result<Vec<Result<(), Refused>>, WorkspaceError> {
        if files.len() > WorkspaceLimits::COPY_FILES {
            return Err(refused("copy_too_many", "copy_files: at most 50 files"));
        }
        if files.is_empty() {
            return Ok(Vec::new());
        }
        let found = self.at_hand(known).await?;
        Ok(check_sources(&self.git(), &found, files, COPY).await?)
    }

    /// The one way in which text becomes a command. Only the app has an
    /// [`AppOrigin`], and it sends what the user typed. Goober does not look
    /// for setup steps in a repository.
    pub async fn set_setup(
        &self,
        _origin: &AppOrigin,
        params: SetSetup,
    ) -> Result<Versioned<SetupSaved>, WorkspaceError> {
        let command = match params.setup_command {
            Some(text) => Some(words::command(
                "setup_command",
                text,
                WorkspaceLimits::SETUP,
            )?),
            None => None,
        };
        let known = self.known(params.id).await?;
        if let Some(files) = &params.copy_files {
            let mut seen = HashSet::new();
            let twice = files.iter().position(|file| !seen.insert(file));
            let checked = self.look_at_files(&known, files).await?;
            let bad = checked.iter().position(Result::is_err);
            if let Some((index, Err(why))) = bad.map(|index| (index, checked[index])) {
                let message = format!("copy_files: number {} {}", index + 1, why.message);
                return Err(WorkspaceError::refused(why.code, message));
            }
            if let Some(index) = twice {
                let message = format!("copy_files: number {} is there twice", index + 1);
                return Err(WorkspaceError::refused("copy_twice", message));
            }
        }
        let files = params.copy_files;
        let done = self.write(move |tx| {
            let now = find_in_use(tx, known.id.as_str())?;
            let mut set = Vec::new();
            let mut old = BTreeSet::new();
            if let Some(command) = command.filter(|command| *command != now.setup) {
                old.extend(now.texts(tx, "setup_content_id")?);
                let command = command.map(|text| tx.text(ContentKind::SETUP_COMMAND, text));
                set.push(("setup_content_id", command.as_ref().into()));
            }
            if let Some(files) = files.filter(|files| *files != now.copy_files) {
                old.extend(now.texts(tx, "copy_content_id")?);
                let files = (!files.is_empty()).then(|| serde_json::json!(files).to_string());
                let files = files.map(|text| tx.text(ContentKind::COPY_LIST, text));
                set.push(("copy_content_id", files.as_ref().into()));
            }
            change(tx, Actor::User, "repository.setup_changed", &now.id, set)?;
            // A command can have had a password in it.
            tx.purge(Actor::User, &old)?;
            answer(tx, &now.id)
        });
        let done = done.await?;
        let Versioned { seq, value } = done.value;
        Ok(Versioned {
            seq,
            value: SetupSaved {
                details: value,
                old_text: purge::outcome(done.purge),
            },
        })
    }

    /// Forget a repository. Nothing on the drive is touched, and workspaces that
    /// were made from it go on as they are.
    pub async fn remove_repository(
        &self,
        actor: Actor,
        id: String,
    ) -> Result<Versioned<TextPurge>, WorkspaceError> {
        let known = self.read(move |r| find(r, &id)).await?;
        // A workspace that is being made has a row only in a moment.
        let _held = match &known.common_dir {
            Some(common_dir) => Some(self.inner.locks.hold(common_dir, REMOVAL).await?),
            None => None,
        };
        let done = self.write(move |tx| {
            remove(tx, actor, &known.id)?;
            versioned(tx, ())
        });
        let done = done.await?;
        Ok(Versioned {
            seq: done.value.seq,
            value: purge::outcome(done.purge),
        })
    }
}

impl Known {
    /// What a column says and ever said.
    fn texts(
        &self,
        db: &impl Rows,
        column: &'static str,
    ) -> Result<BTreeSet<ContentId>, WorkspaceError> {
        purge::every_text(db, "repository", self.id.as_str(), column)
    }
}

fn add(
    tx: &mut WriteTx<'_>,
    actor: Actor,
    found: &Repository,
    name: String,
    base: Option<String>,
) -> Result<Versioned<RepositoryDetails>, WorkspaceError> {
    // Both were checked to be text when they were found.
    let common_dir = found.common_dir.to_string_lossy().into_owned();
    let sql = "SELECT id FROM repository WHERE git_common_dir = ?1";
    if content_id(tx, sql, [&common_dir])?.is_some() {
        return Err(refused(
            "repository_exists",
            "main_path: this repository is in the list already, perhaps by another checkout of it",
        ));
    }
    let id = Id::new();
    let common_dir = tx.text(ContentKind::PATH, common_dir);
    let main_path = tx.text(ContentKind::PATH, found.top.to_string_lossy());
    let name = tx.text(ContentKind::NAME, name);
    let base = base.map(|base| tx.text(ContentKind::BRANCH, base));
    tx.append(
        NewEvent::new(actor, "repository.added", "repository", &id).row(RowChange::insert(
            "repository",
            [("id", (&id).into())],
            [
                ("git_common_dir_content_id", (&common_dir).into()),
                ("main_path_content_id", (&main_path).into()),
                ("name_content_id", (&name).into()),
                ("default_base_ref_content_id", base.as_ref().into()),
                ("created_seq", Value::SEQ),
                ("updated_seq", Value::SEQ),
            ],
        )),
    )?;
    answer(tx, &id)
}

/// Set these columns. Without any, nothing has changed and nothing is written.
fn change(
    tx: &mut WriteTx<'_>,
    actor: Actor,
    kind: &'static str,
    id: &Id,
    mut set: Vec<(&'static str, Value)>,
) -> Result<(), StoreError> {
    if !set.is_empty() {
        set.push(("updated_seq", Value::SEQ));
        let row = RowChange::update("repository", [("id", id.into())], set);
        tx.append(NewEvent::new(actor, kind, "repository", id).row(row))?;
    }
    Ok(())
}

fn remove(tx: &mut WriteTx<'_>, actor: Actor, id: &Id) -> Result<(), WorkspaceError> {
    let now = find(tx, id.as_str())?;
    if !now.wire.removed {
        // Of the workspaces and build worktrees that came from it.
        let trees = "(SELECT project_id, state FROM workspace WHERE repository_id = ?1
                      UNION ALL
                      SELECT project_id, state FROM build_worktree WHERE repository_id = ?1)";
        let count = |tx: &WriteTx<'_>, sql: &str, state: &str| {
            let count = tx.one(sql, [id.as_str(), state], |row| row.get::<_, i64>(0));
            count.map(Option::unwrap_or_default)
        };
        let trashed = format!("SELECT count(*) FROM {trees} WHERE state = ?2");
        let trashed = count(tx, &trashed, WorkspaceState::Trashed.as_str())?;
        if trashed > 0 {
            return Err(WorkspaceError::refused(
                "repository_has_trashed_workspaces",
                format!(
                    "{trashed} of its workspaces are in the Trash and can still be restored; \
                     restore them, or delete them for good by purging their projects"
                ),
            ));
        }
        let open = format!(
            "SELECT count(*) FROM {trees} AS t JOIN project AS p ON p.id = t.project_id
             WHERE p.state = ?2 AND t.state <> 'forgotten'"
        );
        if count(tx, &open, ProjectState::Open.as_str())? > 0 {
            return Err(refused(
                "repository_in_use",
                "an open project uses this repository; close it first",
            ));
        }
        let set = vec![("removed_seq", Value::SEQ)];
        change(tx, actor, "repository.removed", id, set)?;
    }
    let mut texts = BTreeSet::new();
    for column in TEXTS {
        texts.extend(now.texts(tx, column)?);
    }
    tx.purge(actor, &texts)?;
    Ok(())
}
