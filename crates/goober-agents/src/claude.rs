//! Claude Code, from Anthropic.
//!
//! Everything here is from its documentation at code.claude.com/docs, read in
//! December 2026 up to version 2.1.353: the hooks, tools and errors references, the
//! command line reference, and the list of environment variables.
//!
//! What is not used, and why:
//!
//! - `--permission-mode` and `--dangerously-skip-permissions`: what a session
//!   may do is between the user and the tool.
//! - `PreToolUse`: it runs before each tool and can decide about it.
//! - The transcript. Its format is called internal and changes between versions.
//! - `--bg` and everything else that outlives the terminal.

use std::path::Path;

use serde_json::{Map, Value, json};

use crate::{
    Asks, Background, CodingAgentAdapter, Event, Launch, Report, Session, Step, ToolUse, Version,
};

/// What hooks are for. The second says whether the tool goes on without waiting
/// for it. It has to wait for those that begin or end something, so that they
/// are reported in the order in which they happened.
const HOOKS: [(&str, bool); 11] = [
    ("SessionStart", false),
    ("UserPromptSubmit", false),
    ("Notification", false),
    ("PermissionRequest", false),
    ("Elicitation", false),
    ("Stop", false),
    ("StopFailure", false),
    ("SessionEnd", false),
    ("Interrupt", false),
    ("PostToolUse", true),
    ("PostToolUseFailure", true),
];

/// After this many seconds the tool gives up on a hook. Ours has ended long
/// before.
const TIMEOUT: u32 = 2;

/// Kinds of background work that make the session go on when they are done. The
/// others, and those that are not known, can run for ever beside it.
const AGENTS: [&str; 5] = [
    "subagent",
    "workflow",
    "teammate",
    "cloud session",
    "MCP task",
];

#[derive(Debug, Clone, Copy, Default)]
pub struct Claude;

impl CodingAgentAdapter for Claude {
    fn name(&self) -> &'static str {
        "claude"
    }

    fn title(&self) -> &'static str {
        "Claude Code"
    }

    fn program(&self) -> &'static str {
        "claude"
    }

    fn version_args(&self) -> &'static [&'static str] {
        &["--version"]
    }

    /// `2.1.348 (Claude Code)`
    fn version(&self, output: &str) -> Option<Version> {
        output.lines().find_map(|line| {
            let (numbers, _) = line.split_once(" (Claude Code)")?;
            let numbers = numbers.rsplit(|it: char| it != '.' && !it.is_ascii_digit());
            let mut numbers = numbers.into_iter().next()?.split('.');
            let mut next = || numbers.next()?.parse().ok();
            Some(Version(next()?, next()?, next()?))
        })
    }

    /// The `Interrupt` hook came with 2.1.335. Without it a turn that the user
    /// stopped would look like one that goes on. Older are hooks without a shell
    /// (`args`, 2.1.139), what runs in the background (2.1.145) and
    /// `CLAUDE_CODE_DISABLE_FILE_MENTIONS` (2.1.299).
    fn oldest(&self) -> Version {
        Version(2, 1, 335)
    }

    fn path_setting(&self) -> &'static str {
        "tools.claude.path"
    }

    /// It takes `--session-id`.
    fn names_sessions(&self) -> bool {
        true
    }

    /// `SessionStart` comes before the first prompt. Without it, the tool asks
    /// something first, such as whether it may work in this folder.
    fn reports_start(&self) -> bool {
        true
    }

    fn settings(&self, hook: &Path) -> Option<String> {
        Some(self.settings_file(hook))
    }

    fn launch(&self, launch: &Launch<'_>) -> Vec<String> {
        let settings = launch.settings.unwrap_or(Path::new(""));
        let mut argv = vec![
            launch.program.to_owned(),
            "--settings".to_owned(),
            settings.to_string_lossy().into_owned(),
        ];
        match launch.session {
            Session::New(Some(id)) => argv.extend(["--session-id".to_owned(), id.to_owned()]),
            Session::New(None) => {}
            Session::Resume(id) => argv.extend(["--resume".to_owned(), id.to_owned()]),
        }
        // As documented: `claude --resume <session> "check the tests too"`. It
        // is no option and no command, because of its first line.
        argv.extend(launch.prompt.map(|it| it.as_str().to_owned()));
        argv
    }

    fn variables(&self, launch: &Launch<'_>) -> Vec<(&'static str, String)> {
        // Text can come from a review or from an agent, and `@` with a path in
        // it would read that file without asking.
        let sends = launch.prompt.is_some();
        let off = ("CLAUDE_CODE_DISABLE_FILE_MENTIONS", "1".to_owned());
        sends.then_some(off).into_iter().collect()
    }

    fn event(&self, report: &Report) -> Option<Event> {
        self.event_of(report)
    }

    fn begins_session(&self, report: &Report) -> bool {
        report.event == "SessionStart"
    }

    /// As documented, it keeps a session once that has a message, and finds no other
    /// with `--resume`. After `/clear` it is in a new one.
    fn begins_empty(&self, report: &Report) -> bool {
        let source = report.detail.as_deref();
        self.begins_session(report) && matches!(source, Some("startup" | "clear"))
    }
}

impl Claude {
    fn settings_file(&self, hook: &Path) -> String {
        let hooks: Map<String, Value> = HOOKS
            .into_iter()
            .map(|(event, goes_on)| {
                let mut handler = json!({
                    "type": "command",
                    "command": hook.to_string_lossy(),
                    // With this, no shell is involved.
                    "args": [event],
                    "timeout": TIMEOUT,
                });
                if goes_on {
                    handler["async"] = json!(true);
                }
                (event.to_owned(), json!([{ "hooks": [handler] }]))
            })
            .collect();
        json!({ "hooks": hooks }).to_string()
    }

    fn event_of(&self, report: &Report) -> Option<Event> {
        let detail = report.detail.as_deref();
        Some(match report.event.as_str() {
            "SessionStart" if detail == Some("compact") => Event::Compacted,
            "SessionStart" => Event::Started,
            // Other sessions that this one started have their own.
            "UserPromptSubmit" if report.in_subagent => return None,
            "UserPromptSubmit" => Event::Prompted,
            "PostToolUse" | "PostToolUseFailure" => Event::ToolUsed(ToolUse {
                tool: report.tool.clone(),
                step: step(report.tool.as_deref().unwrap_or_default()),
                in_subagent: report.in_subagent,
                goes_on: report.in_background,
            }),
            "PermissionRequest" | "Elicitation" => Event::Asks(Asks {
                tool: report.tool.clone(),
                question: report.question.clone(),
                in_subagent: report.in_subagent,
            }),
            "Notification" => match detail? {
                "permission_prompt" | "elicitation_dialog" | "elicitation_url_dialog" => {
                    Event::StillAsks
                }
                "elicitation_response" | "elicitation_complete" => Event::Answered,
                // It had run out of usage and goes on by itself.
                "quota_auto_resume_fired" => Event::Prompted,
                // Such as `idle_prompt`, which says nothing new.
                _ => return None,
            },
            "Stop" if report.in_subagent => return None,
            "Stop" => Event::TurnEnded(background(report)),
            "StopFailure" if report.in_subagent => return None,
            "StopFailure" => Event::TurnFailed,
            "Interrupt" => Event::Interrupted,
            // `SessionEnd` comes before the next `SessionStart`, or before the
            // program ends, and the engine sees that itself.
            _ => return None,
        })
    }
}

/// The names are from the tools reference. One that is not known, such as that
/// of an MCP server's, says nothing about what it does.
fn step(tool: &str) -> Step {
    match tool {
        "Bash" | "PowerShell" | "Monitor" | "REPL" => Step::Ran,
        "Edit" | "Write" | "NotebookEdit" => Step::Edited,
        "Read" => Step::Read,
        "Glob" | "Grep" | "LSP" => Step::Searched,
        "WebFetch" | "WebSearch" => Step::Web,
        _ => Step::Other,
    }
}

fn background(report: &Report) -> Background {
    let kinds = report.background.as_deref();
    let agents = kinds.map(|kinds| {
        let wakes = |kind: &&String| AGENTS.contains(&kind.as_str());
        kinds.iter().filter(wakes).count()
    });
    let all = kinds.map_or(0, <[String]>::len);
    Background {
        agents,
        others: all - agents.unwrap_or(0),
        wakeups: report.wakeups.map_or(0, |it| it as usize),
    }
}

#[cfg(test)]
mod tests {
    use goober_hook::Input;

    use super::*;
    use crate::prompt;

    fn event(name: &str, input: Value) -> Option<Event> {
        let input = Input::read(input.to_string().as_bytes());
        Claude.event(&input.report(name, "t".to_owned(), 1))
    }

    /// The payloads are written by hand from the fields in the documentation.
    #[test]
    fn hook_mapping() {
        for source in ["startup", "resume", "clear", "fork"] {
            let started = event("SessionStart", json!({"source": source}));
            assert_eq!(started, Some(Event::Started), "{source}");
        }
        // One that a later version may have.
        assert_eq!(
            event("SessionStart", json!({"source": "new"})),
            Some(Event::Started)
        );
        assert_eq!(event("SessionStart", json!({})), Some(Event::Started));
        assert_eq!(
            event("SessionStart", json!({"source": "compact"})),
            Some(Event::Compacted)
        );
        assert_eq!(
            event("UserPromptSubmit", json!({"prompt": "x"})),
            Some(Event::Prompted)
        );

        let used = |input| match event("PostToolUse", input) {
            Some(Event::ToolUsed(used)) => used,
            other => panic!("{other:?}"),
        };
        let bash = used(json!({"tool_name": "Bash", "tool_input": {"run_in_background": true}}));
        assert_eq!(
            bash,
            ToolUse {
                tool: Some("Bash".to_owned()),
                step: Step::Ran,
                in_subagent: false,
                goes_on: true
            }
        );
        assert!(used(json!({"agent_id": "a", "tool_name": "Read"})).in_subagent);
        let failed = event(
            "PostToolUseFailure",
            json!({"tool_name": "Bash", "error": "x"}),
        );
        assert!(matches!(failed, Some(Event::ToolUsed(_))));

        let asks = event(
            "PermissionRequest",
            json!({"tool_name": "Edit", "tool_input": {"file_path": "/w/a.rs", "new_string": "x"}}),
        );
        let Some(Event::Asks(asks)) = asks else {
            panic!("{asks:?}");
        };
        assert_eq!(asks.question.expect("a question").text, "/w/a.rs");
        let plan = event(
            "PermissionRequest",
            json!({"tool_name": "ExitPlanMode", "tool_input": {"plan": "x"}}),
        );
        let Some(Event::Asks(plan)) = plan else {
            panic!("{plan:?}");
        };
        assert_eq!(
            (plan.tool.as_deref(), plan.question),
            (Some("ExitPlanMode"), None)
        );
        assert!(matches!(
            event("Elicitation", json!({"message": "Name?"})),
            Some(Event::Asks(_))
        ));

        for (kind, expected) in [
            ("permission_prompt", Some(Event::StillAsks)),
            ("elicitation_dialog", Some(Event::StillAsks)),
            ("elicitation_url_dialog", Some(Event::StillAsks)),
            ("elicitation_response", Some(Event::Answered)),
            ("idle_prompt", None),
            ("auth_success", None),
            ("agent_completed", None),
            ("something_new", None),
        ] {
            let notified = event("Notification", json!({"notification_type": kind}));
            assert_eq!(notified, expected, "{kind}");
        }
        assert_eq!(
            event("StopFailure", json!({"error": "rate_limit"})),
            Some(Event::TurnFailed)
        );
        assert_eq!(
            event("Interrupt", json!({"reason": "stop"})),
            Some(Event::Interrupted)
        );
        assert_eq!(event("SessionEnd", json!({"reason": "other"})), None);
        for other in ["PreToolUse", "SubagentStop", "SomethingNew", ""] {
            assert_eq!(event(other, json!({})), None, "{other}");
        }
    }

    #[test]
    fn steps_are_told_in_goobers_words() {
        for (tool, word) in [
            ("Bash", "command"),
            ("Write", "edit"),
            ("NotebookEdit", "edit"),
            ("Read", "read"),
            ("Grep", "search"),
            ("WebFetch", "web"),
            ("mcp__files__read", "other"),
            ("SomethingNew", "other"),
        ] {
            for name in ["PostToolUse", "PostToolUseFailure"] {
                let Some(Event::ToolUsed(used)) = event(name, json!({"tool_name": tool})) else {
                    panic!("{tool}");
                };
                assert_eq!(used.step.as_str(), word, "{tool}");
            }
        }
    }

    /// The documentation gives `rate_limit` for an account that is out of usage
    /// and for a server that is busy, and no field with the time of the reset.
    #[test]
    fn out_of_usage_looks_like_other_failures() {
        for error in ["rate_limit", "billing_error", "server_error"] {
            let failed = event("StopFailure", json!({"error": error}));
            assert_eq!(failed, Some(Event::TurnFailed), "{error}");
        }
        let goes_on = json!({"notification_type": "quota_auto_resume_fired"});
        assert_eq!(event("Notification", goes_on), Some(Event::Prompted));
        for waits in ["quota_auto_resume_stale", "quota_auto_resume_disabled"] {
            let input = json!({"notification_type": waits});
            assert_eq!(event("Notification", input), None, "{waits}");
        }
    }

    #[test]
    fn what_goes_on_after_a_turn() {
        let ended = |input| match event("Stop", input) {
            Some(Event::TurnEnded(background)) => background,
            other => panic!("{other:?}"),
        };
        let tasks = |kinds: &[&str]| {
            let tasks: Vec<_> = kinds.iter().map(|it| json!({"type": it})).collect();
            json!({"background_tasks": tasks, "session_crons": []})
        };
        let is = |agents, others, wakeups| Background {
            agents,
            others,
            wakeups,
        };
        assert_eq!(ended(tasks(&[])), is(Some(0), 0, 0));
        assert_eq!(
            ended(tasks(&["shell", "monitor", "something_new"])),
            is(Some(0), 3, 0)
        );
        for agent in AGENTS {
            assert_eq!(
                ended(tasks(&["shell", agent])),
                is(Some(1), 1, 0),
                "{agent}"
            );
        }
        assert_eq!(ended(json!({})), is(None, 0, 0));
        let crons = json!({"background_tasks": [], "session_crons": [{"id": "a"}, {"id": "b"}]});
        assert_eq!(ended(crons), is(Some(0), 0, 2));
    }

    #[test]
    fn launch_spec_flags() {
        let prompt = prompt::argument("!ls").expect("fits");
        let id = "00893aaf-19fa-41d2-8238-13269b9b3ca0";
        let launch = |session, prompt| Launch {
            program: "claude",
            hook: Path::new("/a/goober-hook"),
            settings: Some(Path::new("/d/run/hooks/t.json")),
            session,
            prompt,
        };
        let new = launch(Session::New(Some(id)), None);
        assert_eq!(
            Claude.launch(&new),
            [
                "claude",
                "--settings",
                "/d/run/hooks/t.json",
                "--session-id",
                id
            ]
        );
        assert!(Claude.variables(&new).is_empty());
        let resumed = launch(Session::Resume(id), Some(&prompt));
        let argv = Claude.launch(&resumed);
        assert_eq!(
            argv[..5],
            [
                "claude",
                "--settings",
                "/d/run/hooks/t.json",
                "--resume",
                id,
            ]
        );
        assert_eq!(argv[5], prompt.as_str());
        assert_eq!(argv.len(), 6);
        assert_eq!(
            Claude.variables(&resumed),
            [("CLAUDE_CODE_DISABLE_FILE_MENTIONS", "1".to_owned())]
        );
        for session in [Session::New(Some(id)), Session::Resume(id)] {
            for prompt in [None, Some(&prompt)] {
                for argument in Claude.launch(&launch(session, prompt)) {
                    for never in [
                        "--dangerously-skip-permissions",
                        "--permission-mode",
                        "--bg",
                    ] {
                        assert!(!argument.starts_with(never), "{argument}");
                    }
                }
            }
        }
        assert!(!format!("{resumed:?}").contains("ls"), "{resumed:?}");
    }

    #[test]
    fn the_settings_have_hooks_and_nothing_else() {
        let hook = "/Applications/A \"b\".app/goober-hook";
        let settings: Value =
            serde_json::from_str(&Claude.settings(Path::new(hook)).expect("a file")).expect("JSON");
        assert_eq!(settings.as_object().map(Map::len), Some(1));
        let hooks = settings["hooks"].as_object().expect("hooks");
        assert_eq!(hooks.len(), HOOKS.len());
        for (event, groups) in hooks {
            let handler = &groups[0]["hooks"][0];
            assert_eq!(handler["type"], "command");
            assert_eq!(handler["command"], hook);
            assert_eq!(handler["args"], json!([event]), "without a shell");
            let goes_on = event.starts_with("PostToolUse");
            assert_eq!(handler["async"] == true, goes_on, "{event}");
        }
        // It can decide about a tool, so it is none of them.
        assert!(!hooks.contains_key("PreToolUse"));
    }

    #[test]
    fn versions() {
        for (output, version) in [
            ("2.1.348 (Claude Code)\n", Some(Version(2, 1, 348))),
            (
                "Welcome to my shell!\n2.1.99 (Claude Code)",
                Some(Version(2, 1, 99)),
            ),
            ("\u{1b}[0m3.0.0 (Claude Code)", Some(Version(3, 0, 0))),
            ("2.1 (Claude Code)", None),
            ("claude: command not found", None),
            ("", None),
        ] {
            assert_eq!(Claude.version(output), version, "{output:?}");
        }
        assert!(Version(2, 1, 299) > Version(2, 1, 99) && Version(3, 0, 0) > Version(2, 9, 9));
        assert_eq!(Version(2, 1, 5).to_string(), "2.1.5");
    }
}
