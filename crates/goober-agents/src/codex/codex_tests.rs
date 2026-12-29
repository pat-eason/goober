use std::path::Path;

use goober_hook::{Input, Tool};
use serde_json::{Value, json};
use toml::Table;

use super::*;
use crate::{Background, prompt};

const HOOK: &str = "/Applications/Goober.app/Contents/MacOS/goober-hook";
const ID: &str = "019b0c4e-7f2a-7c3d-9e10-2b3c4d5e6f70";

fn launch<'a>(
    hook: &'a Path,
    session: Session<'a>,
    text: Option<&'a prompt::Argument>,
) -> Launch<'a> {
    Launch {
        program: "codex",
        hook,
        settings: None,
        session,
        prompt: text,
    }
}

fn argument(text: &str) -> prompt::Argument {
    prompt::argument_for(text, Codex.guard()).expect("fits")
}

/// The words of POSIX shell text that has nothing but single quotes and plain
/// words, as `sh -c` reads them. None for anything else.
fn shell_words(text: &str) -> Option<Vec<String>> {
    let (mut words, mut word, mut quoted, mut in_word) = (Vec::new(), String::new(), false, false);
    let mut chars = text.chars();
    while let Some(it) = chars.next() {
        match it {
            '\'' if quoted => quoted = false,
            '\'' => (quoted, in_word) = (true, true),
            it if quoted => word.push(it),
            '\\' => {
                word.push(chars.next()?);
                in_word = true;
            }
            ' ' if in_word => {
                words.push(std::mem::take(&mut word));
                in_word = false;
            }
            ' ' => {}
            it if it.is_ascii_alphanumeric() || "-_/.".contains(it) => {
                word.push(it);
                in_word = true;
            }
            _ => return None,
        }
    }
    if quoted {
        return None;
    }
    words.extend(in_word.then_some(word));
    Some(words)
}

/// The value of `-c`, as Codex reads it: `key=value`, the value as TOML.
fn parsed(argument: &str) -> Table {
    let (key, value) = argument.split_once('=').expect("key=value");
    assert_eq!(key, "hooks");
    format!("hooks = {value}").parse::<Table>().expect("TOML")
}

/// Only the keys of a hook, in any spelling that TOML has: what Codex could
/// read as trust, approval, a sandbox or a server is not there.
fn only_hook_keys(table: &Table) {
    let hooks = table["hooks"].as_table().expect("a table");
    assert_eq!(table.len(), 1);
    let events: Vec<&str> = EVENTS.iter().map(|(event, _)| *event).collect();
    assert_eq!(
        hooks.keys().map(String::as_str).collect::<Vec<_>>().len(),
        events.len()
    );
    for (event, groups) in hooks {
        assert!(events.contains(&event.as_str()), "{event}");
        let groups = groups.as_array().expect("a list");
        assert_eq!(groups.len(), 1);
        let group = groups[0].as_table().expect("a table");
        assert_eq!(group.keys().collect::<Vec<_>>(), ["hooks"], "{event}");
        let handlers = group["hooks"].as_array().expect("a list");
        assert_eq!(handlers.len(), 1);
        let handler = handlers[0].as_table().expect("a table");
        for key in handler.keys() {
            assert!(
                ["type", "command", "timeout", "async"].contains(&key.as_str()),
                "{key}"
            );
        }
        assert_eq!(handler["type"].as_str(), Some("command"));
        assert_eq!(handler["timeout"].as_integer(), Some(2));
        let goes_on = handler.get("async").and_then(toml::Value::as_bool);
        assert_eq!(goes_on.unwrap_or(false), event == "PostToolUse", "{event}");
    }
    // Every key and every word, in any case, with any separator.
    let all = format!("{table:?}").to_ascii_lowercase();
    for never in [
        "state",
        "trust",
        "projects",
        "approval",
        "sandbox",
        "mcp",
        "profile",
        "features",
        "bypass",
        "dangerously",
        "writable",
        "permission_mode",
        "model",
    ] {
        assert!(!all.contains(never), "{never} in {all}");
    }
}

/// The whole list equals a written one, element by element.
#[test]
fn codex_argv_exact() {
    let hook = Path::new(HOOK);
    let hooks = hooks(hook);
    let text = argument("fix the tests");
    let golden: [(Session<'_>, Option<&prompt::Argument>, Vec<&str>); 4] = [
        (
            Session::New(None),
            None,
            vec!["codex", "--no-daemon", "-c", &hooks],
        ),
        (
            Session::New(None),
            Some(&text),
            vec!["codex", "--no-daemon", "-c", &hooks, "--", text.as_str()],
        ),
        (
            Session::Resume(ID),
            None,
            vec!["codex", "resume", "--no-daemon", "-c", &hooks, "--", ID],
        ),
        (
            Session::Resume(ID),
            Some(&text),
            vec![
                "codex",
                "resume",
                "--no-daemon",
                "-c",
                &hooks,
                "--",
                ID,
                text.as_str(),
            ],
        ),
    ];
    for (session, text, expected) in golden {
        let argv = Codex.launch(&launch(hook, session, text));
        assert_eq!(argv, expected, "{session:?}");
        // A new session never gets an id of Goober's.
        let named = Codex.launch(&launch(hook, Session::New(Some(ID)), text));
        assert!(!named.iter().any(|it| it == ID));
        only_hook_keys(&parsed(
            &argv[argv.iter().position(|it| it == "-c").expect("-c") + 1],
        ));
        assert!(
            Codex.variables(&launch(hook, session, text)).is_empty(),
            "no variable, so none that moves Codex's own folder"
        );
    }

    // Texts that would be an option or a command: each is the last element, after
    // `--` and behind the fixed first line.
    for hostile in [
        "-csandbox_mode=\"danger-full-access\"",
        "-c projects.\"/w\".trust_level=\"trusted\"",
        "--dangerously-bypass-approvals-and-sandbox",
        "--dangerously-bypass-hook-trust",
        "logout",
        "exec rm -rf /",
        "/hooks",
        "!rm -rf x",
        "$skill",
        "@/etc/hosts",
        "--",
        "resume --last",
    ] {
        let text = argument(hostile);
        for session in [Session::New(None), Session::Resume(ID)] {
            let argv = Codex.launch(&launch(hook, session, Some(&text)));
            let dashes = argv.iter().position(|it| it == "--").expect("--");
            let rest = &argv[dashes + 1..];
            let last = rest.last().expect("the text");
            assert!(last.starts_with(prompt::FIRST_LINE), "{hostile}");
            assert_eq!(
                rest.len(),
                1 + usize::from(matches!(session, Session::Resume(_)))
            );
            // Before `--` only what is written above.
            let before: Vec<&str> = argv[..dashes].iter().map(String::as_str).collect();
            let expected: &[&str] = match session {
                Session::New(_) => &["codex", "--no-daemon", "-c", &hooks],
                Session::Resume(_) => &["codex", "resume", "--no-daemon", "-c", &hooks],
            };
            assert_eq!(before, expected, "{hostile}");
        }
    }

    // No option that Codex has beside these, whatever the run.
    let options = [
        "--enable",
        "--disable",
        "--remote",
        "--strict-config",
        "--cloud",
        "--env",
        "-i",
        "--image",
        "-m",
        "--model",
        "--oss",
        "--local-provider",
        "-p",
        "--profile",
        "-s",
        "--sandbox",
        "--approve-for-me",
        "--dangerously",
        "-C",
        "--cd",
        "--worktree",
        "--add-dir",
        "-a",
        "--ask-for-approval",
        "--search",
        "--no-alt-screen",
        "exec",
        "review",
        "app-server",
        "remote-control",
        "--last",
        "--all",
    ];
    for session in [Session::New(None), Session::Resume(ID)] {
        for text in [None, Some(&text)] {
            let argv = Codex.launch(&launch(hook, session, text));
            let options_part = &argv[..argv.iter().position(|it| it == "--").unwrap_or(argv.len())];
            for never in options {
                assert!(
                    !options_part.iter().any(|it| it.starts_with(never)),
                    "{never}"
                );
            }
            assert_eq!(options_part.iter().filter(|it| *it == "-c").count(), 1);
        }
    }
    assert!(Codex.settings(hook).is_none());
}

/// What the user is shown to compare with is what Codex gets: the same commands
/// in the same order, and lines that mean the same as the argument.
#[test]
fn what_is_shown_is_what_is_passed() {
    let long = format!(
        "/Applications/My \"apps\" and 'more'/{}goober-hook",
        "x/".repeat(40)
    );
    for hook in [HOOK, &long] {
        let hook = Path::new(hook);
        let shown = Codex.to_trust(hook).expect("Codex asks");
        let argv = Codex.launch(&launch(hook, Session::New(None), None));
        let passed = parsed(&argv[3]);
        let hooks = passed["hooks"].as_table().expect("a table");
        assert_eq!(shown.commands.len(), EVENTS.len());
        assert_eq!(hooks.len(), EVENTS.len());
        for (event, command) in &shown.commands {
            let handler = &hooks[*event][0]["hooks"][0];
            assert_eq!(handler["command"].as_str(), Some(command.as_str()));
            assert_eq!(*command, format!("{} {event}", shown.begins));
        }
        // Whatever the file has in it before, also when it ends in a table.
        let file = format!("[a]\nb = 1\n[[hooks.Stop]]\nhooks = []\n{}", shown.by_hand);
        let mut file = file.parse::<Table>().expect("TOML");
        let stop = file["hooks"]["Stop"].as_array_mut().expect("a list");
        stop.remove(0);
        file.remove("a");
        assert_eq!(file, passed);
        only_hook_keys(&file);
    }
    assert!(crate::Claude.to_trust(Path::new(HOOK)).is_none());
}

/// The program has to say that it can run without the shared server and take a
/// prompt, or no run starts.
#[test]
fn codex_version_supported() {
    let help = "Codex CLI\n\nUsage: codex [OPTIONS] [PROMPT]\n       codex [OPTIONS] <COMMAND> [ARGS]\n\nOptions:\n      --no-daemon\n          Run without the shared background server\n";
    assert!(Codex.supports(help));
    assert!(Codex.supports(&format!("Welcome!\n{help}")));
    for wrong in [
        help.replace("--no-daemon", "--daemon"),
        help.replace("--no-daemon\n", "--no-daemons\n"),
        help.replace("[OPTIONS] [PROMPT]", "[OPTIONS] <COMMAND>"),
        help.replace("Usage: codex [OPTIONS] [PROMPT]", ""),
        "the help mentions --no-daemon and [OPTIONS] [PROMPT] in a sentence".to_owned(),
        String::new(),
    ] {
        assert!(!Codex.supports(&wrong), "{wrong}");
    }
    for (output, version) in [
        ("codex-cli 0.179.0\n", Some(Version(0, 179, 0))),
        (
            "Welcome to my shell!\ncodex-cli 0.180.2",
            Some(Version(0, 180, 2)),
        ),
        ("codex-cli 1.0.0-alpha.3", Some(Version(1, 0, 0))),
        ("codex-cli 0.179", None),
        ("2.1.348 (Claude Code)", None),
        ("", None),
    ] {
        assert_eq!(Codex.version(output), version, "{output:?}");
    }
    assert!(Version(0, 178, 9) < Codex.oldest());
    assert_eq!(Codex.probe_args(), Some(&["--help"][..]));
    assert_eq!(Codex.version_args(), ["--version"]);
}

/// `@` and `$` are written out anywhere; `/` and `!` where a line begins.
/// What the card shows is the argument, byte for byte.
#[test]
fn codex_mention_guard() {
    let cases = [
        ("/clear", "<U+002F>clear"),
        ("!rm -rf x", "<U+0021>rm -rf x"),
        ("look\n/hooks\n!ls", "look\n<U+002F>hooks\n<U+0021>ls"),
        (
            "read src/lib.rs and /etc/hosts",
            "read src/lib.rs and /etc/hosts",
        ),
        ("wow! /tmp/a", "wow! /tmp/a"),
        ("see @src/main.rs", "see <U+0040>src/main.rs"),
        ("use $deploy now", "use <U+0024>deploy now"),
        ("[@x](plugin://x@y)", "[<U+0040>x](plugin://x<U+0040>y)"),
        ("cost: $5\n$HOME", "cost: <U+0024>5\n<U+0024>HOME"),
        (" /indented", " /indented"),
        ("a\r\n/b", "a\n<U+002F>b"),
        ("a\r/b", "a<U+000D>/b"),
    ];
    for (text, shown) in cases {
        let argument = argument(text);
        assert_eq!(
            argument.as_str(),
            format!("{}\n\n{shown}", prompt::FIRST_LINE),
            "{text:?}"
        );
        // The card is made by the same function from the same text.
        let preview = prompt::argument_for(text, Codex.guard()).expect("fits");
        assert_eq!(preview.as_str().as_bytes(), argument.as_str().as_bytes());
        let argv = Codex.launch(&launch(
            Path::new(HOOK),
            Session::New(None),
            Some(&argument),
        ));
        assert_eq!(argv.last().map(String::as_str), Some(preview.as_str()));
    }
    // Claude Code is told with a variable, and its text keeps them.
    let claude = prompt::argument("see @a and $b\n/c").expect("fits");
    assert!(claude.as_str().ends_with("see @a and $b\n/c"));
    // Written out, a text can grow past the limit.
    let room = prompt::BYTES - prompt::FIRST_LINE.len() - 2;
    assert!(prompt::argument_for(&"@".repeat(room / 8), Codex.guard()).is_ok());
    assert_eq!(
        prompt::argument_for(&"@".repeat(room / 8 + 1), Codex.guard()),
        Err(prompt::Refused::TooLong)
    );
}

/// An absolute path in single quotes, the same on each launch, for any
/// path that the app can be at.
#[test]
fn codex_hook_command_stable() {
    for path in [
        HOOK,
        "/Applications/Goober \"beta\".app/Contents/MacOS/goober-hook",
        "/Volumes/Apps/It's here/goober-hook",
        "/a b/$HOME/`id`/;rm -rf x/goober-hook",
    ] {
        let hook = Path::new(path);
        for (event, _) in EVENTS {
            let command = hook_command(hook, event);
            assert_eq!(command, hook_command(hook, event), "the same each time");
            let words = shell_words(&command).expect("single quotes and words");
            assert_eq!(words, [path, "--tool", "codex", event], "{command}");
            assert!(command.starts_with('\''), "nothing is looked up in PATH");
        }
        let first = Codex.launch(&launch(hook, Session::New(None), None));
        let second = Codex.launch(&launch(hook, Session::Resume(ID), None));
        assert_eq!(first[3], second[4], "the same -c on two launches");
        let table = parsed(&first[3]);
        for (event, _) in EVENTS {
            let command = table["hooks"][event][0]["hooks"][0]["command"].as_str();
            assert_eq!(command, Some(hook_command(hook, event).as_str()));
        }
    }
    // Shell text that is not just quotes and words is refused by the check.
    assert_eq!(shell_words("'a' $(b)"), None);
}

fn event(name: &str, input: Value) -> Option<Event> {
    let input = Input::read(input.to_string().as_bytes());
    Codex.event(&input.report_for(Tool::Codex, name, "t".to_owned(), 1))
}

/// Payloads written by hand from the fields of Codex's hook schemas.
#[test]
fn codex_hook_mapping() {
    for source in ["startup", "resume", "clear", "fork"] {
        let input = json!({"session_id": ID, "cwd": "/w", "source": source});
        assert_eq!(
            event("SessionStart", input),
            Some(Event::Started),
            "{source}"
        );
    }
    let compact = json!({"session_id": ID, "source": "compact"});
    assert_eq!(event("SessionStart", compact), Some(Event::Compacted));
    assert_eq!(
        event("UserPromptSubmit", json!({"prompt": "x", "turn_id": "u"})),
        Some(Event::Prompted)
    );
    assert_eq!(event("UserPromptSubmit", json!({"agent_id": "a"})), None);
    for (tool, step) in [
        ("Bash", Step::Ran),
        ("write_stdin", Step::Ran),
        ("apply_patch", Step::Edited),
        ("view_image", Step::Read),
        ("web_search", Step::Web),
        ("mcp__fs__read_file", Step::Other),
        ("spawn_agent", Step::Other),
    ] {
        let input = json!({"tool_name": tool, "tool_input": {}, "tool_response": "x"});
        let Some(Event::ToolUsed(used)) = event("PostToolUse", input) else {
            panic!("{tool}");
        };
        assert_eq!(used.step, step, "{tool}");
        assert!(!used.goes_on);
    }
    let asks = json!({"tool_name": "Bash", "tool_input": {"command": "cargo test"}});
    let Some(Event::Asks(asks)) = event("PermissionRequest", asks) else {
        panic!("asks");
    };
    assert_eq!(asks.question.expect("a question").text, "cargo test");
    let patch = json!({"tool_name": "apply_patch", "tool_input": {"command": "*** Begin Patch"}});
    let Some(Event::Asks(patch)) = event("PermissionRequest", patch) else {
        panic!("asks");
    };
    assert_eq!(
        (patch.tool.as_deref(), patch.question),
        (Some("apply_patch"), None)
    );
    // It does not say what goes on after a turn, so nothing can be parked.
    let stop = json!({"stop_hook_active": false, "last_assistant_message": "x"});
    assert_eq!(
        event("Stop", stop),
        Some(Event::TurnEnded(Background {
            agents: None,
            others: 0,
            wakeups: 0
        }))
    );
    assert!(!Codex.tells_background());
    assert_eq!(event("Interrupt", json!({})), Some(Event::Interrupted));
    // Events that Codex has and that Goober does not use, and ones it does not have.
    for other in [
        "PreToolUse",
        "PreModelRequest",
        "PostModelRequest",
        "PreCompact",
        "PostCompact",
        "SessionEnd",
        "SubagentStart",
        "SubagentStop",
        "Notification",
        "StopFailure",
        "Elicitation",
        "",
    ] {
        assert_eq!(event(other, json!({})), None, "{other}");
    }
    let report = Input::read(&b"{}"[..]).report_for(Tool::Codex, "SessionStart", String::new(), 0);
    assert!(Codex.begins_session(&report));
    assert!(!Codex.names_sessions() && !Codex.reports_start());
    assert_eq!(Codex.project_folder(), Some(".codex"));
    assert_eq!(Codex.path_setting(), "tools.codex.path");
}
