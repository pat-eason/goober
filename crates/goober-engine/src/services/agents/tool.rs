//! Finding a coding tool, and where the user says that it is.
//!
//! The user's login shell finds it, as it would in their own terminal. Only when
//! that finds none does a path count that the user has set. Goober asks it for
//! its version, and for what its adapter needs to know before a run (such as
//! Codex's help), and nothing else, each time, because these tools update
//! themselves.
//!
//! Which tool a run uses: the project's own choice, or else the setting
//! `tools.build_with`. A run that goes on keeps the tool it was started with.

use std::future::pending;
use std::path::Path;
use std::time::Duration;

use goober_agents::{CodingAgentAdapter, Version, registry};
use goober_protocol::agents::{CheckCodingTool, CodingToolChecked, SetCodingToolPath};
use goober_protocol::message::Empty;
use goober_protocol::workspace::Limits;
use goober_store::Actor;
use goober_worktree::End;
use nix::unistd::{AccessFlags, access};

use crate::connection::AppOrigin;
use crate::login::Login;
use crate::services::project_workspace_runner::{Output, Run, StopWith};
use crate::services::settings;
use crate::services::workspace::{Rows, WorkspaceError};

use super::{Agents, refused};

/// An adapter, from [`registry`].
pub(super) type Adapter = &'static dyn CodingAgentAdapter;

/// What new runs use when their project does not say.
const BUILD_WITH: &str = "tools.build_with";

/// What a shell ends with when it finds no such program, or one that it may not
/// run.
const NOT_FOUND: [i32; 2] = [127, 126];

/// More than start-up files and a help are.
const OUTPUT: usize = 64 * 1024;

/// A tool that was found.
pub struct Found {
    /// As it is stored, such as `claude`.
    pub name: &'static str,
    pub version: Version,
    /// What to start it as.
    pub(super) program: String,
    pub(super) adapter: Adapter,
    at_path: bool,
}

/// The adapter of a tool that a run stores, or that somebody asks for.
pub(super) fn adapter(name: &str) -> Result<Adapter, WorkspaceError> {
    registry::named(name).ok_or_else(|| {
        refused(
            "coding_tool_unknown",
            "tool: Goober does not run a coding tool with this name yet",
        )
    })
}

/// The tool that a new run of this project uses.
pub(super) fn chosen(db: &impl Rows, project: &str) -> Result<Adapter, WorkspaceError> {
    let own = db.one(
        "SELECT coding_tool FROM project WHERE id = ?1",
        [project],
        |row| row.get::<_, Option<String>>(0),
    )?;
    let own = own.ok_or_else(|| refused("project_not_found", "there is no such project"))?;
    let name = match own {
        Some(name) => name,
        None => {
            let setting = settings::current(db, BUILD_WITH)?;
            setting.as_str().unwrap_or_default().to_owned()
        }
    };
    adapter(&name)
}

impl Agents {
    /// Find the tool, in a version that has everything Goober uses, and that
    /// takes what Goober passes.
    pub(super) async fn find_tool(&self, adapter: Adapter) -> Result<Found, WorkspaceError> {
        let found = self.look_for_tool(adapter).await?;
        let (title, oldest) = (adapter.title(), adapter.oldest());
        if found.version < oldest {
            return Err(WorkspaceError::refused(
                "coding_tool_too_old",
                format!(
                    "this {title} is too old for Goober, which needs {oldest} or newer; update it"
                ),
            ));
        }
        if let Some(args) = adapter.probe_args() {
            let printed = self.ask(adapter, &found.program, args).await?;
            if !printed.is_some_and(|it| adapter.supports(&it)) {
                return Err(WorkspaceError::refused(
                    adapter.unsupported(),
                    format!(
                        "this {title} ({}) does not take what Goober passes to it; update it",
                        found.version
                    ),
                ));
            }
        }
        Ok(found)
    }

    async fn look_for_tool(&self, adapter: Adapter) -> Result<Found, WorkspaceError> {
        let name = adapter.program();
        if let Some(version) = self.ask_version(adapter, name).await? {
            return Ok(Found {
                name: adapter.name(),
                program: name.to_owned(),
                adapter,
                version,
                at_path: false,
            });
        }
        let key = adapter.path_setting();
        let path = self.read(move |r| Ok(settings::current(r, key)?)).await?;
        if let Some(path) = path.as_str()
            && is_program(Path::new(path))
            && let Some(version) = self.ask_version(adapter, path).await?
        {
            return Ok(Found {
                name: adapter.name(),
                program: path.to_owned(),
                adapter,
                version,
                at_path: true,
            });
        }
        Err(WorkspaceError::refused(
            "coding_tool_not_found",
            format!(
                "your login shell does not find {}; install it, or set the path to it in the \
                 settings",
                adapter.title()
            ),
        ))
    }

    /// None when there is no such program.
    async fn ask_version(
        &self,
        adapter: Adapter,
        program: &str,
    ) -> Result<Option<Version>, WorkspaceError> {
        let printed = self.ask(adapter, program, adapter.version_args()).await?;
        let Some(printed) = printed else {
            return Ok(None);
        };
        let version = adapter.version(&printed).ok_or_else(|| silent(adapter))?;
        Ok(Some(version))
    }

    /// What the program prints for these arguments, through the login shell.
    /// None when there is no such program.
    async fn ask(
        &self,
        adapter: Adapter,
        program: &str,
        args: &[&str],
    ) -> Result<Option<String>, WorkspaceError> {
        let argv: Vec<_> = [program]
            .into_iter()
            .chain(args.iter().copied())
            .map(str::to_owned)
            .collect();
        let ready = tokio::task::spawn_blocking(move || {
            let login = Login::current();
            let env = login.environment()?.set("TERM", "dumb")?;
            Ok::<_, crate::spawn::SpawnError>(login.run_unseen(env, argv))
        });
        let program = ready.await.map_err(|_| silent(adapter))?;
        let program = program.map_err(|_| silent(adapter))?;
        let run = Run {
            label: "coding tool version",
            program,
            input: Vec::new(),
            output: Output::Keep { most: OUTPUT },
            time: self.limits().version,
            stop_with: StopWith::HangUp,
            stop: Box::pin(pending()),
        };
        let done = run.to_its_end().await.map_err(|_| silent(adapter))?;
        match done.end {
            End::Exited(Some(code)) if NOT_FOUND.contains(&code) => Ok(None),
            End::Exited(_) => Ok(Some(String::from_utf8_lossy(&done.output).into_owned())),
            End::Stopped | End::TimedOut | End::TooMuchOutput => Err(silent(adapter)),
        }
    }

    /// Say whether the tool is there and new enough. Starts it for its version.
    pub async fn check_tool(
        &self,
        params: CheckCodingTool,
    ) -> Result<CodingToolChecked, WorkspaceError> {
        let adapter = adapter(&params.tool)?;
        let found = self.look_for_tool(adapter).await?;
        let oldest = adapter.oldest();
        Ok(CodingToolChecked {
            version: found.version.to_string(),
            too_old: found.version < oldest,
            oldest: oldest.to_string(),
            at_path: found.at_path,
        })
    }

    /// Say where the tool is. It decides what Goober runs, so only the user can,
    /// through the app.
    pub async fn set_tool_path(
        &self,
        _origin: &AppOrigin,
        params: SetCodingToolPath,
    ) -> Result<Empty, WorkspaceError> {
        let key = adapter(&params.tool)?.path_setting();
        let path = params.path.filter(|it| !it.is_empty());
        if let Some(path) = path.clone() {
            let good = tokio::task::spawn_blocking(move || {
                path.len() <= Limits::PATH_BYTES && is_program(Path::new(&path))
            });
            if !good.await.unwrap_or(false) {
                return Err(refused(
                    "coding_tool_path_invalid",
                    "path: not the absolute path of a program that you can run",
                ));
            }
        }
        let path = serde_json::json!(path);
        self.write(move |tx| settings::set_own(tx, Actor::User, key, &path).map(drop))
            .await?;
        Ok(Empty {})
    }
}

fn silent(adapter: Adapter) -> WorkspaceError {
    WorkspaceError::refused(
        "coding_tool_silent",
        format!(
            "{} was found, and did not say which version it is; try `{} {}` in a terminal",
            adapter.title(),
            adapter.program(),
            adapter.version_args().join(" ")
        ),
    )
}

/// Wait for the version this long. A login shell can take a while.
pub(super) const VERSION_WAIT: Duration = Duration::from_secs(20);

fn is_program(path: &Path) -> bool {
    path.is_absolute() && path.is_file() && access(path, AccessFlags::X_OK).is_ok()
}
