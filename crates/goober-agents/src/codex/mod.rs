//! Codex, from OpenAI.
//!
//! Everything here is from its source at the tag of version 0.179.0, as
//! `docs/CODEX.md` says with a link for each fact. Only `codex --version` and
//! `codex --help` were run.
//!
//! What Goober passes is one written list (see [`Codex::launch`]): the program,
//! `--no-daemon`, one `-c` with the hooks, `--`, and the text. Nothing else.
//!
//! What is not used, and why:
//!
//! - Every option about approvals, the sandbox, profiles, features, folders, a
//!   local model, the cloud or a remote server: what a session may do is
//!   between the user and the tool.
//! - `exec`, `review`, `app-server`, `remote-control`: the user's Codex runs in
//!   a terminal of theirs, never without one.
//! - `-c` for anything but the hooks. It could also write the trust of a hook or
//!   a folder, which only the user may give.
//! - The option that runs hooks without trust. The user trusts Goober's hook in
//!   `/hooks`, once, or Goober knows only that the program runs.
//! - `PreToolUse` and the events about model requests: they can decide.
//! - Codex's own folder in the home folder, and the variable that moves it:
//!   Codex keeps its sign-in, settings and history there. Goober neither looks
//!   into it nor sets the variable.

use std::fmt::Write;
use std::path::Path;

use crate::{
    Asks, Background, CodingAgentAdapter, Event, Launch, Report, Session, Step, ToTrust, ToolUse,
    Version, prompt::Guard,
};

/// What hooks are for. The second says whether Codex goes on without waiting
/// for it. These six are all that Goober needs, and the user trusts each once.
pub const EVENTS: [(&str, bool); 6] = [
    ("SessionStart", false),
    ("UserPromptSubmit", false),
    ("PermissionRequest", false),
    ("PostToolUse", true),
    ("Stop", false),
    ("Interrupt", false),
];

/// After this many seconds Codex gives up on a hook. Ours has ended long before.
/// It is part of what the user trusts, so it never changes by itself.
const TIMEOUT: u32 = 2;

/// `$name` picks a skill or an app and `@` a plugin, wherever they stand.
const ANYWHERE: [char; 2] = ['@', '$'];

/// `!` runs a command and `/` is one of Codex's own, at the start of a prompt.
/// In 0.179.0 only at the very start, which is always the fixed first line; a
/// later version may read them at the start of any line.
const LINE_START: [char; 2] = ['/', '!'];

#[derive(Debug, Clone, Copy, Default)]
pub struct Codex;

impl CodingAgentAdapter for Codex {
    fn name(&self) -> &'static str {
        "codex"
    }

    fn title(&self) -> &'static str {
        "Codex"
    }

    fn program(&self) -> &'static str {
        "codex"
    }

    fn version_args(&self) -> &'static [&'static str] {
        &["--version"]
    }

    /// `codex-cli 0.179.0`
    fn version(&self, output: &str) -> Option<Version> {
        output.lines().find_map(|line| {
            let (_, numbers) = line.split_once("codex-cli ")?;
            let numbers = numbers.split(|it: char| it != '.' && !it.is_ascii_digit());
            let mut numbers = numbers.into_iter().next()?.split('.');
            let mut next = || numbers.next()?.parse().ok();
            Some(Version(next()?, next()?, next()?))
        })
    }

    /// The version whose source was read.
    fn oldest(&self) -> Version {
        Version(0, 179, 0)
    }

    fn path_setting(&self) -> &'static str {
        "tools.codex.path"
    }

    fn probe_args(&self) -> Option<&'static [&'static str]> {
        Some(&["--help"])
    }

    /// It has to run without the shared background server, and take a prompt
    /// after its options.
    fn supports(&self, help: &str) -> bool {
        let lines = || help.lines().map(str::trim);
        let prompt =
            lines().any(|it| it.starts_with("Usage:") && it.ends_with(" [OPTIONS] [PROMPT]"));
        let no_daemon = lines().any(|it| {
            it.strip_prefix("--no-daemon")
                .is_some_and(|rest| rest.is_empty() || rest.starts_with(char::is_whitespace))
        });
        prompt && no_daemon
    }

    fn unsupported(&self) -> &'static str {
        "codex_version_unsupported"
    }

    /// Codex takes its hooks from `-c`.
    fn settings(&self, _hook: &Path) -> Option<String> {
        None
    }

    /// The written list. With a text:
    ///
    /// - `codex --no-daemon -c <hooks> -- <text>`
    /// - `codex resume --no-daemon -c <hooks> -- <session> <text>`
    ///
    /// Without one the last element is not there, and a new run has no `--`.
    fn launch(&self, launch: &Launch<'_>) -> Vec<String> {
        let mut argv = vec![launch.program.to_owned()];
        if matches!(launch.session, Session::Resume(_)) {
            argv.push("resume".to_owned());
        }
        argv.extend([
            "--no-daemon".to_owned(),
            "-c".to_owned(),
            hooks(launch.hook),
        ]);
        let prompt = launch.prompt.map(|it| it.as_str().to_owned());
        match launch.session {
            Session::Resume(id) => argv.extend(["--".to_owned(), id.to_owned()]),
            Session::New(_) if prompt.is_some() => argv.push("--".to_owned()),
            Session::New(_) => {}
        }
        argv.extend(prompt);
        argv
    }

    /// None. In particular never the one that moves Codex's own folder.
    fn variables(&self, _launch: &Launch<'_>) -> Vec<(&'static str, String)> {
        Vec::new()
    }

    fn guard(&self) -> Guard {
        Guard {
            anywhere: &ANYWHERE,
            line_start: &LINE_START,
        }
    }

    /// Codex takes no id for a new session.
    fn names_sessions(&self) -> bool {
        false
    }

    /// Its `SessionStart` comes with the first turn, and only once the user has
    /// trusted the hook.
    fn reports_start(&self) -> bool {
        false
    }

    /// Its `Stop` has nothing about that.
    fn tells_background(&self) -> bool {
        false
    }

    fn to_trust(&self, hook: &Path) -> Option<ToTrust> {
        Some(ToTrust {
            commands: EVENTS
                .map(|(event, _)| (event, hook_command(hook, event)))
                .to_vec(),
            begins: hook_begins(hook),
            by_hand: by_hand(hook),
        })
    }

    fn project_folder(&self) -> Option<&'static str> {
        Some(".codex")
    }

    fn event(&self, report: &Report) -> Option<Event> {
        let detail = report.detail.as_deref();
        Some(match report.event.as_str() {
            "SessionStart" if detail == Some("compact") => Event::Compacted,
            "SessionStart" => Event::Started,
            // Agents that the session started have their own.
            "UserPromptSubmit" if report.in_subagent => return None,
            "UserPromptSubmit" => Event::Prompted,
            "PostToolUse" => Event::ToolUsed(ToolUse {
                tool: report.tool.clone(),
                step: step(report.tool.as_deref().unwrap_or_default()),
                in_subagent: report.in_subagent,
                goes_on: false,
            }),
            "PermissionRequest" => Event::Asks(Asks {
                tool: report.tool.clone(),
                question: report.question.clone(),
                in_subagent: report.in_subagent,
            }),
            "Stop" if report.in_subagent => return None,
            // Codex does not say what goes on after a turn, and commands can.
            "Stop" => Event::TurnEnded(Background::default()),
            "Interrupt" => Event::Interrupted,
            _ => return None,
        })
    }

    fn begins_session(&self, report: &Report) -> bool {
        report.event == "SessionStart"
    }
}

/// The names that Codex gives its tools in hooks. Others, such as those of MCP
/// servers, say nothing about what they do.
fn step(tool: &str) -> Step {
    match tool {
        "Bash" | "exec_command" | "write_stdin" => Step::Ran,
        "apply_patch" => Step::Edited,
        "view_image" => Step::Read,
        "web_search" => Step::Web,
        _ => Step::Other,
    }
}

/// What Codex runs for an event: shell text, so a path in single quotes, and
/// then words that need none. The same string on each launch, so that the user
/// trusts it once; the token is in the environment.
pub fn hook_command(hook: &Path, event: &str) -> String {
    format!("{} {event}", hook_begins(hook))
}

/// The part of it that is the same for all events.
fn hook_begins(hook: &Path) -> String {
    let path = hook.to_string_lossy().replace('\'', r"'\''");
    format!("'{path}' --tool codex")
}

/// The value of `-c`: one handler for each event, and nothing else.
pub fn hooks(hook: &Path) -> String {
    let mut value = String::from("hooks={");
    for (at, (event, goes_on)) in EVENTS.into_iter().enumerate() {
        if at > 0 {
            value.push(',');
        }
        // Writing into a string does not fail.
        let _ = write!(
            value,
            "{event}=[{{hooks=[{}]}}]",
            handler(hook, event, goes_on)
        );
    }
    value.push('}');
    value
}

/// The same hooks for the end of a settings file. Each begins with a header of
/// its own, so it does not matter what the file ends with.
fn by_hand(hook: &Path) -> String {
    let mut lines = String::new();
    for (event, goes_on) in EVENTS {
        let _ = writeln!(
            lines,
            "[[hooks.{event}]]\nhooks = [{}]",
            handler(hook, event, goes_on)
        );
    }
    lines
}

/// What an event runs, as an inline table of TOML.
fn handler(hook: &Path, event: &str, goes_on: bool) -> String {
    let command = toml_string(&hook_command(hook, event));
    let goes_on = if goes_on { ",async=true" } else { "" };
    format!("{{type=\"command\",command={command},timeout={TIMEOUT}{goes_on}}}")
}

/// A TOML basic string.
fn toml_string(text: &str) -> String {
    let mut out = String::from("\"");
    for it in text.chars() {
        match it {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            it if it.is_control() => {
                let _ = write!(out, "\\u{:04X}", u32::from(it));
            }
            it => out.push(it),
        }
    }
    out.push('"');
    out
}

#[cfg(test)]
#[path = "codex_tests.rs"]
mod tests;
