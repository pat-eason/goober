//! Finding a coding tool, and where the user says that it is.
//!
//! The user's login shell finds it, as it would in their own terminal. Only when
//! that finds none does a path count that the user has set. Goober asks it for
//! its version and nothing else, each time, because these tools update
//! themselves.

use std::future::pending;
use std::path::Path;
use std::time::Duration;

use goober_agents::Version;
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
use crate::services::workspace::WorkspaceError;

use super::{Agents, refused};

/// The setting with the path.
const PATH: &str = "tools.claude.path";

/// What a shell ends with when it finds no such program, or one that it may not
/// run.
const NOT_FOUND: [i32; 2] = [127, 126];

/// More than start-up files and a version are.
const OUTPUT: usize = 64 * 1024;

/// A tool that was found.
pub struct Found {
    /// As it is stored, such as `claude`.
    pub name: &'static str,
    pub version: Version,
    /// What to start it as.
    pub(super) program: String,
    at_path: bool,
}

impl Agents {
    /// Find the tool, in a version that has everything Goober uses.
    pub(super) async fn find_tool(&self) -> Result<Found, WorkspaceError> {
        let found = self.look_for_tool().await?;
        let (title, oldest) = (self.inner.adapter.title(), self.inner.adapter.oldest());
        if found.version < oldest {
            return Err(WorkspaceError::refused(
                "coding_tool_too_old",
                format!(
                    "this {title} is too old for Goober, which needs {oldest} or newer; update it"
                ),
            ));
        }
        Ok(found)
    }

    async fn look_for_tool(&self) -> Result<Found, WorkspaceError> {
        let name = self.inner.adapter.program();
        if let Some(version) = self.ask_version(name).await? {
            return Ok(Found {
                name: self.inner.adapter.name(),
                program: name.to_owned(),
                version,
                at_path: false,
            });
        }
        let path = self.read(|r| Ok(settings::current(r, PATH)?)).await?;
        if let Some(path) = path.as_str()
            && is_program(Path::new(path))
            && let Some(version) = self.ask_version(path).await?
        {
            return Ok(Found {
                name: self.inner.adapter.name(),
                program: path.to_owned(),
                version,
                at_path: true,
            });
        }
        Err(WorkspaceError::refused(
            "coding_tool_not_found",
            format!(
                "your login shell does not find {}; install it, or set the path to it in the \
                 settings",
                self.inner.adapter.title()
            ),
        ))
    }

    /// None when there is no such program.
    async fn ask_version(&self, program: &str) -> Result<Option<Version>, WorkspaceError> {
        let adapter = &self.inner.adapter;
        let argv: Vec<_> = [program]
            .into_iter()
            .chain(adapter.version_args().iter().copied())
            .map(str::to_owned)
            .collect();
        let silent = || {
            WorkspaceError::refused(
                "coding_tool_silent",
                format!(
                    "{} was found, and did not say which version it is; try `{} {}` in a terminal",
                    adapter.title(),
                    adapter.program(),
                    adapter.version_args().join(" ")
                ),
            )
        };
        let ready = tokio::task::spawn_blocking(move || {
            let login = Login::current();
            let env = login.environment()?.set("TERM", "dumb")?;
            Ok::<_, crate::spawn::SpawnError>(login.run_unseen(env, argv))
        });
        let program = ready.await.map_err(|_| silent())?.map_err(|_| silent())?;
        let run = Run {
            label: "coding tool version",
            program,
            input: Vec::new(),
            output: Output::Keep { most: OUTPUT },
            time: self.limits().version,
            stop_with: StopWith::HangUp,
            stop: Box::pin(pending()),
        };
        let done = run.to_its_end().await.map_err(|_| silent())?;
        match done.end {
            End::Exited(Some(code)) if NOT_FOUND.contains(&code) => Ok(None),
            End::Exited(_) => {
                let output = String::from_utf8_lossy(&done.output);
                adapter.version(&output).map(Some).ok_or_else(silent)
            }
            End::Stopped | End::TimedOut | End::TooMuchOutput => Err(silent()),
        }
    }

    /// Say whether the tool is there and new enough. Starts it for its version.
    pub async fn check_tool(
        &self,
        params: CheckCodingTool,
    ) -> Result<CodingToolChecked, WorkspaceError> {
        self.check_name(&params.tool)?;
        let found = self.look_for_tool().await?;
        let oldest = self.inner.adapter.oldest();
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
        self.check_name(&params.tool)?;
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
        self.write(move |tx| settings::set_own(tx, Actor::User, PATH, &path).map(drop))
            .await?;
        Ok(Empty {})
    }

    fn check_name(&self, tool: &str) -> Result<(), WorkspaceError> {
        if tool == self.inner.adapter.name() {
            return Ok(());
        }
        Err(refused(
            "coding_tool_unknown",
            "tool: Goober does not run a coding tool with this name yet",
        ))
    }
}

/// Wait for the version this long. A login shell can take a while.
pub(super) const VERSION_WAIT: Duration = Duration::from_secs(20);

fn is_program(path: &Path) -> bool {
    path.is_absolute() && path.is_file() && access(path, AccessFlags::X_OK).is_ok()
}
