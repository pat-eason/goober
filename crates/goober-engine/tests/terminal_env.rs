//! What a program in a terminal gets to know, and what the start-up files of
//! the user's shell can do on the way to it.
//!
//! Only names of variables are ever compared or printed here. With one
//! exception the home folder is an empty one that the test made.

mod common;
mod terminal;

use std::collections::BTreeSet;
use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};

use common::{Engine, temp_dir};
use serde_json::{Value, json};
use terminal::{App, MUCH, home, perl, start, start_with};

/// What a shell and the system itself add.
const ADDED: [&str; 5] = ["OLDPWD", "PWD", "SHLVL", "_", "__CF_USER_TEXT_ENCODING"];

/// Run `env` in a terminal, with more parameters for `terminal.spawn`, and
/// return what it printed, one variable in each line.
fn variables(app: &mut App, dir: &Path, more: Value) -> Vec<(String, String)> {
    let out = dir.join("variables");
    let _ = fs::remove_file(&out);
    let mut params = json!({
        "argv": ["sh", "-c", "env >$0", &out], "cols": 80, "rows": 24,
    });
    let more = more.as_object().expect("an object").clone();
    params.as_object_mut().expect("an object").extend(more);
    let id = app.spawn_with(params);
    assert_eq!(app.wait_for_state(&id, "exited")["exit_code"], 0);
    let text = fs::read_to_string(&out).expect("reads");
    let lines = text.lines().filter_map(|line| line.split_once('='));
    lines
        .map(|(name, value)| (name.to_owned(), value.to_owned()))
        .filter(|(name, _)| !ADDED.contains(&name.as_str()))
        .collect()
}

fn value<'a>(variables: &'a [(String, String)], name: &str) -> &'a str {
    let found = variables.iter().find(|(it, _)| it == name);
    &found.unwrap_or_else(|| panic!("no {name}")).1
}

#[test]
fn terminal_env() {
    let engine = start_with(temp_dir(), |command| {
        command
            .env("ANTHROPIC_API_KEY", "canary")
            .env("GITHUB_TOKEN", "canary")
            .env("GOOBER_HOOK_TOKEN", "canary")
            .env("SOME_SETTING", "canary")
            .env("EDITOR", "ed")
            .env("SSH_AUTH_SOCK", "/a/socket")
            .env("PATH", "/canary:/usr/bin:/bin");
    });
    let mut app = App::enter(&engine);
    let dir = temp_dir();
    let given = variables(&mut app, dir.path(), json!({"env_allowlist": ["EDITOR"]}));
    let names: BTreeSet<_> = given.iter().map(|(name, _)| name.as_str()).collect();
    let expected = [
        "COLORTERM",
        "EDITOR",
        "GOOBER_HOOK_SOCKET",
        "GOOBER_HOOK_TOKEN",
        "GOOBER_TERMINAL_ID",
        "HOME",
        "LANG",
        "LOGNAME",
        "PATH",
        "SHELL",
        "SSH_AUTH_SOCK",
        "TERM",
        "TERM_PROGRAM",
        "TERM_PROGRAM_VERSION",
        "USER",
    ];
    assert_eq!(names, BTreeSet::from(expected));
    for (name, value) in &given {
        assert!(!value.contains("canary"), "{name}");
    }
    let socket = engine.run_dir().join("hook.sock");
    assert_eq!(Path::new(value(&given, "GOOBER_HOOK_SOCKET")), socket);

    // Each terminal has a token of its own.
    let token = value(&given, "GOOBER_HOOK_TOKEN");
    assert_eq!(token.len(), 64);
    let other = variables(&mut app, dir.path(), json!({}));
    assert_ne!(value(&other, "GOOBER_HOOK_TOKEN"), token);
    assert!(other.iter().all(|(name, _)| name != "EDITOR"));

    // Asking for a secret by its name does not help.
    for name in ["ANTHROPIC_API_KEY", "GITHUB_TOKEN"] {
        let params = json!({"argv": ["true"], "env_allowlist": [name], "cols": 80, "rows": 24});
        assert_eq!(app.code("terminal.spawn", params), "secret_in_environment");
    }
}

/// A hook can say which terminal it runs in for as long as that one runs.
#[test]
fn a_hook_token_belongs_to_one_running_terminal() {
    let engine = start();
    let mut app = App::enter(&engine);
    let dir = temp_dir();
    let script = "echo $GOOBER_HOOK_TOKEN >$0; read line";
    let start = |app: &mut App, name: &str| {
        let out = dir.path().join(name);
        let id = app.spawn(&["sh", "-c", script, out.to_str().expect("text")]);
        (id, terminal::read_file(&out).trim().to_owned())
    };
    let (first, first_token) = start(&mut app, "first");
    let (second, second_token) = start(&mut app, "second");
    let owner = |app: &mut App, token: &str| {
        let answer = app.call("test.hook_terminal", json!({ "token": token }));
        answer.as_str().map(str::to_owned)
    };
    assert_eq!(owner(&mut app, &first_token), Some(first.clone()));
    assert_eq!(owner(&mut app, &second_token), Some(second));
    assert_eq!(owner(&mut app, ""), None);
    assert_eq!(owner(&mut app, &first_token[..63]), None);

    app.input(&first, "\r");
    app.wait_for_state(&first, "exited");
    assert_eq!(owner(&mut app, &first_token), None);
}

/// Start an engine whose user has these start-up files, and this shell.
fn with_files(shell: &str, files: &[(&str, &str)]) -> Engine {
    let dir = temp_dir();
    let home = home(&dir);
    fs::create_dir_all(&home).expect("makes a home");
    for (name, text) in files {
        fs::write(home.join(name), text).expect("writes");
    }
    start_with(dir, |command| {
        command.env("SHELL", shell);
    })
}

/// A program that says `text`, in a folder of its own below `home`.
fn install(home: &Path, folder: &str, name: &str, text: &str) {
    let folder = home.join(folder);
    fs::create_dir_all(&folder).expect("makes a folder");
    let path = folder.join(name);
    fs::write(&path, format!("#!/bin/sh\necho {text}\n")).expect("writes");
    fs::set_permissions(&path, fs::Permissions::from_mode(0o755)).expect("allows to run");
}

/// People set their `PATH` up in either kind of file.
#[test]
fn programs_are_found_where_the_start_up_files_say() {
    let engine = with_files(
        "/bin/zsh",
        &[
            (".zprofile", "path+=(~/one)\necho from zprofile\n"),
            (".zshrc", "path+=(~/two)\nalias tool-one='echo an alias'\n"),
        ],
    );
    let home = engine.data_dir().parent().expect("a parent").join("home");
    install(&home, "one", "tool-one", "this is one");
    install(&home, "two", "tool-two", "this is two");
    let mut app = App::enter(&engine);
    for (tool, says) in [("tool-one", "this is one"), ("tool-two", "this is two")] {
        let id = app.spawn(&[tool]);
        let view = app.attach(&id, MUCH);
        let seen = app.read_until(view, |seen| seen.ended);
        // What the files print is there to be read too.
        assert!(seen.shows("from zprofile") && seen.shows(says), "{tool}");
        assert_eq!(app.wait_for_state(&id, "exited")["exit_code"], 0);
    }
    let id = app.spawn(&["tool-three"]);
    let view = app.attach(&id, MUCH);
    app.read_to(view, "command not found: tool-three");
    assert_eq!(app.wait_for_state(&id, "exited")["exit_code"], 127);
}

#[test]
fn start_up_files_can_ask_and_fail() {
    // A question. The user answers it, and then the program starts.
    let asks = "echo 'Update now?'\nread -r answer\necho \"so $answer\"\n";
    let engine = with_files("/bin/zsh", &[(".zshrc", asks)]);
    let mut app = App::enter(&engine);
    let id = app.spawn(&["echo", "started"]);
    let view = app.attach(&id, MUCH);
    app.read_to(view, "Update now?");
    app.input(&id, "no\r");
    let seen = app.read_until(view, |seen| seen.ended);
    assert!(seen.shows("so no") && seen.shows("started"));

    // Mistakes are shown and do not keep the program from starting.
    let wrong = "no-such-thing\nfalse\nif then\n";
    let engine = with_files("/bin/zsh", &[(".zshrc", wrong)]);
    let mut app = App::enter(&engine);
    let id = app.spawn(&["echo", "started"]);
    let view = app.attach(&id, MUCH);
    let seen = app.read_until(view, |seen| seen.ended);
    assert!(seen.shows("parse error") && seen.shows("started"));

    // Leaving does, and the terminal says so.
    let engine = with_files("/bin/zsh", &[(".zshrc", "echo bye\nexit 3\n")]);
    let mut app = App::enter(&engine);
    let id = app.spawn(&["echo", "started"]);
    let view = app.attach(&id, MUCH);
    let seen = app.read_until(view, |seen| seen.ended);
    assert!(seen.shows("bye") && !seen.shows("started"));
    assert_eq!(app.wait_for_state(&id, "exited")["exit_code"], 3);
}

/// There is no limit on the time they take: they may be waiting for the user,
/// who sees them and can end the terminal.
#[test]
fn start_up_files_that_hang_can_be_ended() {
    let hangs = "echo waiting\nsleep 600\n";
    let engine = with_files("/bin/zsh", &[(".zshrc", hangs)]);
    let mut app = App::enter(&engine);
    let id = app.spawn(&["echo", "started"]);
    let view = app.attach(&id, MUCH);
    app.read_to(view, "waiting");
    let ended = app.call("terminal.kill", json!({ "id": id }));
    assert_eq!(ended["value"]["state"], "exited");
    let seen = app.read_until(view, |seen| seen.ended);
    assert!(!seen.shows("started"));
}

/// The shell becomes the program, which has the terminal to itself then.
///
/// An interactive shell ignores the signals of job control, and macOS's bash
/// and ksh pass that on. Nothing could wake a program with no shell above it
/// anyway, so that is left as it is. No other signal may be ignored. (Perl
/// ignores FPE by itself.)
#[test]
fn the_program_takes_the_place_of_the_shell() {
    let script = perl(
        "my %usual = map { $_ => 1 } qw(FPE TSTP TTIN TTOU); \
         my @ignored = grep { ($SIG{$_} // '') eq 'IGNORE' } keys %SIG; \
         print 'ignored:', join(',', grep { !$usual{$_} } @ignored), \"\\n\"; \
         print 'stops:', (($SIG{TSTP} // '') eq 'IGNORE' ? 0 : 1), \"\\n\"; \
         print 'alone:', (getpgrp() == $$ ? 1 : 0), \"\\n\"; \
         open T, '>', '/dev/tty' or die; print \"terminal\\n\"; sleep 600",
    );
    for shell in ["/bin/zsh", "/bin/bash", "/bin/sh", "/bin/ksh", "/bin/tcsh"] {
        let engine = with_files(shell, &[]);
        let mut app = App::enter(&engine);
        let id = app.spawn(&["perl", "-e", &script]);
        let view = app.attach(&id, MUCH);
        app.read_to(view, "terminal\r\n");
        let seen = &app.views[&view];
        assert!(seen.shows("ignored:\r\n"), "{shell}");
        assert!(seen.shows("alone:1\r\n"), "{shell}");
        if shell == "/bin/zsh" {
            assert!(seen.shows("stops:1\r\n"), "{shell}");
        }
        // Ctrl-C reaches it, so it is in the foreground.
        app.input(&id, "\x03");
        app.read_until(view, |seen| seen.ended);
    }
}

/// Where `claude` is, judging by the usual places and this test's own `PATH`.
fn installed_claude() -> Option<PathBuf> {
    let home = std::env::var_os("HOME").map(PathBuf::from)?;
    let path = std::env::var_os("PATH").unwrap_or_default();
    let usual = [home.join(".local/bin"), "/opt/homebrew/bin".into()];
    std::env::split_paths(&path)
        .chain(usual)
        .map(|dir| dir.join("claude"))
        .find(|program| program.is_file())
}

/// With nothing but the real home folder in its environment, as when the system
/// starts it, the engine still finds what the user has installed. This runs the
/// user's own start-up files, so nothing they print is looked at.
#[test]
fn terminal_login_env() {
    if installed_claude().is_none() {
        println!("skipped: claude is not installed");
        return;
    }
    let home = std::env::var_os("HOME").expect("a home");
    let engine = start_with(temp_dir(), |command| {
        command.env_clear().env("HOME", home);
    });
    let mut app = App::enter(&engine);
    // Looks for it and does not start it.
    let id = app.spawn(&["sh", "-c", "command -v claude >/dev/null"]);
    let code = app.wait_for_state(&id, "exited")["exit_code"].clone();
    assert_eq!(code, 0, "claude is installed and was not found");
}
