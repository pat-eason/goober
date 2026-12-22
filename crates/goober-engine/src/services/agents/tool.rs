//! Finding a coding tool, and where the user says that it is.
//!
//! The user's login shell finds it, as it would in their own terminal. Only when
//! that finds none does a path count that the user has set. Goober asks it for
//! its version, and for what its adapter needs to know before a run (such as
//! Codex's help), and nothing else, each time, because these tools update
//! themselves.
//!
//! That path is a program that Goober starts. Only the user can set it, and it
//! is looked at when it is set and again before each use: an absolute path to a
//! file that can be run and has the name of the tool. The shell gets it as an
//! argument, never as a part of what it reads.
//!
//! Which tool a run uses: the project's own choice, or else the setting
//! `tools.build_with`. For one build the user can say another. A run that goes on
//! keeps the tool it was started with.

use std::future::pending;
use std::path::{Path, PathBuf};
use std::time::Duration;

use goober_agents::{CodingAgentAdapter, Version, prompt, registry};
use goober_protocol::agents::{
    CheckCodingTool, CodingToolChecked, CodingToolHook, CodingToolHooks, SetCodingToolPath,
    ShowCodingToolHooks,
};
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

use super::{Agents, refused, rows};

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

impl Found {
    /// What to call it, for people.
    pub fn title(&self) -> &'static str {
        self.adapter.title()
    }

    /// What it is started as.
    pub fn program(&self) -> &str {
        &self.program
    }

    /// What it takes for a command, and therefore gets written out.
    pub fn guard(&self) -> prompt::Guard {
        self.adapter.guard()
    }
}

/// The tool that a new run of this project uses: the one that somebody has
/// `asked` for, or else the project's own, or else that of the settings.
pub(super) fn chosen(
    db: &impl Rows,
    project: &str,
    asked: Option<&str>,
) -> Result<Adapter, WorkspaceError> {
    let own = db.one(
        "SELECT coding_tool FROM project WHERE id = ?1",
        [project],
        |row| row.get::<_, Option<String>>(0),
    )?;
    let own = own.ok_or_else(|| refused("project_not_found", "there is no such project"))?;
    let name = match asked.map(str::to_owned).or(own) {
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
        let found = found.ok_or_else(|| not_found(adapter))?;
        let title = adapter.title();
        match self.fit(&found).await? {
            Fit::Fits => Ok(found),
            Fit::TooOld => Err(WorkspaceError::refused(
                "coding_tool_too_old",
                format!(
                    "this {title} is too old for Goober, which needs {} or newer; update it",
                    adapter.oldest()
                ),
            )),
            Fit::Unsupported => Err(WorkspaceError::refused(
                adapter.unsupported(),
                format!(
                    "this {title} ({}) does not take what Goober passes to it; update it",
                    found.version
                ),
            )),
        }
    }

    /// Whether Goober can start what was found.
    async fn fit(&self, found: &Found) -> Result<Fit, WorkspaceError> {
        let adapter = found.adapter;
        if found.version < adapter.oldest() {
            return Ok(Fit::TooOld);
        }
        let Some(args) = adapter.probe_args() else {
            return Ok(Fit::Fits);
        };
        let printed = self.ask(adapter, &found.program, args).await?;
        Ok(if printed.is_some_and(|it| adapter.supports(&it)) {
            Fit::Fits
        } else {
            Fit::Unsupported
        })
    }

    /// None when neither the shell nor the setting leads to it.
    async fn look_for_tool(&self, adapter: Adapter) -> Result<Option<Found>, WorkspaceError> {
        let name = adapter.program();
        if let Some(version) = self.ask_version(adapter, name).await? {
            return Ok(Some(Found {
                name: adapter.name(),
                program: name.to_owned(),
                adapter,
                version,
                at_path: false,
            }));
        }
        let key = adapter.path_setting();
        let path = self.read(move |r| Ok(settings::current(r, key)?)).await?;
        if let Some(path) = path.as_str()
            && wrong_path(adapter, Path::new(path)).is_none()
        {
            // It is there, so one that cannot be started is not missing.
            let version = self.ask_version(adapter, path).await?;
            let version = version.ok_or_else(|| silent(adapter))?;
            return Ok(Some(Found {
                name: adapter.name(),
                program: path.to_owned(),
                adapter,
                version,
                at_path: true,
            }));
        }
        Ok(None)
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
        let printed = self.ask_shell(program, args).await;
        printed.ok_or_else(|| silent(adapter))
    }

    /// The same. None when nothing came to its end in time.
    async fn ask_shell(&self, program: &str, args: &[&str]) -> Option<Option<String>> {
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
        let run = Run {
            label: "coding tool version",
            program: ready.await.ok()?.ok()?,
            input: Vec::new(),
            output: Output::Keep { most: OUTPUT },
            time: self.limits().version,
            stop_with: StopWith::HangUp,
            stop: Box::pin(pending()),
        };
        let done = run.to_its_end().await.ok()?;
        match done.end {
            End::Exited(Some(code)) if NOT_FOUND.contains(&code) => Some(None),
            End::Exited(_) => Some(Some(String::from_utf8_lossy(&done.output).into_owned())),
            End::Stopped | End::TimedOut | End::TooMuchOutput => None,
        }
    }

    /// Where the login shell finds the tool. None when it finds none.
    ///
    /// A program is asked and not the shell, because Goober starts a program: a
    /// shell also knows short names that somebody gave to a command, and those
    /// lead nowhere here.
    async fn place(&self, adapter: Adapter) -> Result<Option<String>, WorkspaceError> {
        let name = adapter.program();
        let printed = self.ask_shell(WHICH, &[name]).await.ok_or_else(|| {
            refused(
                "login_shell_silent",
                "your login shell did not get through its start-up files, so nothing could be \
                 looked for; open a terminal to see what it waits for",
            )
        })?;
        // What the start-up files print comes before it.
        let last = printed.as_deref().and_then(|it| it.lines().next_back());
        let path = last.filter(|it| {
            let path = Path::new(it);
            path.is_absolute() && path.ends_with(name)
        });
        Ok(path.map(str::to_owned))
    }

    /// Say whether the tool is there, where, and whether Goober can start it.
    /// Starts it for its version, and for what else its adapter has to know.
    pub async fn check_tool(
        &self,
        params: CheckCodingTool,
    ) -> Result<CodingToolChecked, WorkspaceError> {
        let adapter = adapter(&params.tool)?;
        let (place, found) = tokio::join!(self.place(adapter), self.look_for_tool(adapter));
        let (found, place) = match (found, place) {
            (Ok(Some(found)), place) => (found, place.ok().flatten()),
            // The shell is why, whatever came of the tool.
            (_, Err(shell)) => return Err(shell),
            (Err(err), _) => return Err(err),
            // The shell finds it, and it cannot be started: a program that it
            // needs itself can be missing.
            (Ok(None), Ok(Some(_))) => return Err(silent(adapter)),
            (Ok(None), Ok(None)) => return Err(not_found(adapter)),
        };
        let fit = self.fit(&found).await?;
        Ok(CodingToolChecked {
            version: found.version.to_string(),
            too_old: fit == Fit::TooOld,
            oldest: adapter.oldest().to_string(),
            unsupported: fit == Fit::Unsupported,
            path: if found.at_path {
                Some(found.program)
            } else {
                place
            },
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
        let adapter = adapter(&params.tool)?;
        let path = match params.path.filter(|it| !it.is_empty()) {
            None => None,
            Some(path) => {
                let looked = tokio::task::spawn_blocking(move || good_path(adapter, &path));
                Some(looked.await.map_err(|err| super::internal(&err))??)
            }
        };
        let path = serde_json::json!(path);
        let key = adapter.path_setting();
        self.write(move |tx| settings::set_own(tx, Actor::User, key, &path).map(drop))
            .await?;
        Ok(Empty {})
    }

    /// What the user has to trust in the tool itself, exactly as Goober passes
    /// it. Starts nothing, and opens no file of the tool's.
    pub async fn tool_hooks(
        &self,
        params: ShowCodingToolHooks,
    ) -> Result<CodingToolHooks, WorkspaceError> {
        let adapter = adapter(&params.tool)?;
        let hook = super::lock(&self.inner.tools).0.clone();
        let Some(shown) = adapter.to_trust(&hook) else {
            return Ok(CodingToolHooks {
                to_trust: Vec::new(),
                begins: None,
                by_hand: None,
                last_run_reported: None,
            });
        };
        let last_run_reported = self.last_reported(adapter).await?;
        let to_trust = shown.commands.into_iter().map(|(event, command)| {
            let event = event.to_owned();
            CodingToolHook { event, command }
        });
        Ok(CodingToolHooks {
            to_trust: to_trust.collect(),
            begins: Some(shown.begins),
            by_hand: Some(shown.by_hand),
            last_run_reported,
        })
    }

    /// Whether the newest run with this tool has reported anything. None when there
    /// was none.
    async fn last_reported(&self, adapter: Adapter) -> Result<Option<bool>, WorkspaceError> {
        let last = self
            .read(move |r| rows::last_with(r, adapter.name()))
            .await?;
        Ok(last.map(|it| {
            let live = self.live(&it.run.id).map(|live| live.shown());
            it.session.is_some() || live.is_some_and(|it| it.reported_at.is_some())
        }))
    }

    /// Whether Goober can count on the reports of its hooks with this tool. A tool
    /// that asks nobody to trust them always runs them. With another one it can
    /// only be told from the last run.
    pub(super) async fn reports_of(&self, tool: &Found) -> Result<bool, WorkspaceError> {
        let hook = super::lock(&self.inner.tools).0.clone();
        if tool.adapter.to_trust(&hook).is_none() {
            return Ok(true);
        }
        Ok(self.last_reported(tool.adapter).await? == Some(true))
    }
}

/// What a tool that was found is good for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Fit {
    Fits,
    TooOld,
    /// It does not take what Goober passes to it.
    Unsupported,
}

fn not_found(adapter: Adapter) -> WorkspaceError {
    WorkspaceError::refused(
        "coding_tool_not_found",
        format!(
            "your login shell does not find {}; install it, or set the path to it in the settings",
            adapter.title()
        ),
    )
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

/// Says where a program is. It takes only names, and follows no short names of
/// the shell.
const WHICH: &str = "/usr/bin/which";

/// A path as the user gave it, once it leads to a program that can be this tool.
fn good_path(adapter: Adapter, given: &str) -> Result<String, WorkspaceError> {
    let path = match given.strip_prefix("~/") {
        Some(rest) => Login::current().home().join(rest),
        None => PathBuf::from(given),
    };
    if let Some(wrong) = wrong_path(adapter, &path) {
        return Err(wrong);
    }
    // It was text, and so is a home folder that has been joined to text.
    Ok(path.to_string_lossy().into_owned())
}

/// Why Goober would not run what is at this path. Links are followed, because
/// installers make them. Asked again before each use, because files change.
fn wrong_path(adapter: Adapter, path: &Path) -> Option<WorkspaceError> {
    let (code, message) = if !path.is_absolute()
        || path.as_os_str().len() > Limits::PATH_BYTES
        || path.to_str().is_none_or(|it| it.contains(char::is_control))
    {
        ("coding_tool_path_invalid", "path: not an absolute path")
    } else if !path.exists() {
        ("coding_tool_path_missing", "path: there is nothing there")
    } else if path.is_dir() {
        ("coding_tool_path_folder", "path: this is a folder")
    } else if !path.is_file() || access(path, AccessFlags::X_OK).is_err() {
        (
            "coding_tool_path_not_program",
            "path: this is no program that you can run",
        )
    } else if !named_like(adapter, path) {
        (
            "coding_tool_path_other_program",
            "path: the name of the file does not begin with that of the tool's program",
        )
    } else {
        return None;
    };
    Some(refused(code, message))
}

/// Whether the file can be the tool, by its name. Goober starts what is there to
/// ask for its version, and by then it is too late to find out that it was
/// something that restarts the Mac.
fn named_like(adapter: Adapter, path: &Path) -> bool {
    let name = path.file_name().and_then(|it| it.to_str());
    name.is_some_and(|it| it.starts_with(adapter.program()))
}
