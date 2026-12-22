//! What a terminal runs and shows is the user's. None of it may end up in the
//! log, in an event or in the database.

mod common;
mod terminal;

use std::collections::hash_map::RandomState;
use std::fs;
use std::hash::BuildHasher;
use std::path::Path;

use common::{Engine, temp_dir};
use goober_engine::describe_protocol;
use serde_json::json;
use terminal::{App, MUCH, start_with};

/// A word that is nowhere else.
fn canary(name: &str) -> String {
    let random = RandomState::new().hash_one(name);
    format!("canary{name}{random:016x}")
}

/// The files below `dir` that hold one of these, with which.
fn files_with(dir: &Path, words: &[&String]) -> Vec<String> {
    let mut found = Vec::new();
    for entry in fs::read_dir(dir).expect("lists") {
        let path = entry.expect("an entry").path();
        if path.is_dir() {
            found.extend(files_with(&path, words));
        } else if let Ok(bytes) = fs::read(&path) {
            for word in words {
                if bytes.windows(word.len()).any(|it| it == word.as_bytes()) {
                    found.push(format!("{}: {word}", path.display()));
                }
            }
        }
    }
    found
}

fn tracing_engine() -> Engine {
    start_with(temp_dir(), |command| {
        command.env("GOOBER_LOG", "trace");
    })
}

#[test]
fn terminal_text_is_written_nowhere() {
    let engine = tracing_engine();
    let mut app = App::enter(&engine);
    let words = [
        "argument", "output", "input", "program", "folder", "refused",
    ]
    .map(canary);
    let [argument, output, input, program, folder, refused] = &words;
    let dir = temp_dir();
    let place = dir.path().join(folder);
    fs::create_dir(&place).expect("makes a folder");

    let script = format!("echo {output}; read line; echo \"$line\"; echo $0");
    let spawn = json!({
        "argv": ["sh", "-c", script, argument], "cwd": place, "cols": 80, "rows": 24,
    });
    let id = app.spawn_with(spawn);
    let view = app.attach(&id, MUCH);
    app.read_to(view, output);
    app.input(&id, &format!("{input}\r"));
    app.read_until(view, |seen| seen.ended);
    let seen = &app.views[&view];
    assert!(seen.shows(input) && seen.shows(argument));
    app.wait_for_state(&id, "exited");

    // And what goes wrong.
    let other = app.spawn(&[program.as_str(), argument]);
    let view = app.attach(&other, MUCH);
    app.read_to(view, program);
    app.wait_for_state(&other, "exited");
    for (method, params) in [
        (
            "terminal.spawn",
            json!({"argv": [format!("-{refused}")], "cols": 80, "rows": 24}),
        ),
        (
            "terminal.spawn",
            json!({"argv": ["x"], "cwd": format!("/{refused}"), "cols": 80, "rows": 24}),
        ),
        (
            "terminal.spawn",
            json!({"argv": ["x"], "env_allowlist": [format!("{refused}!")], "cols": 80, "rows": 24}),
        ),
        (
            "terminal.spawn",
            json!({"argv": [refused], "cols": 80, "rows": 24, "more": refused}),
        ),
        ("terminal.input", json!({"id": id, "data": refused})),
        ("terminal.input", json!({"id": refused, "data": refused})),
        ("terminal.input", json!({"id": id, "data": [refused]})),
        ("terminal.get", json!({ "id": refused })),
        ("terminal.kill", json!({ "id": refused })),
        ("terminal.close", json!({ "id": refused })),
        (
            "terminal.resize",
            json!({"id": refused, "cols": 80, "rows": 24}),
        ),
        (
            "terminal.attach",
            json!({"id": refused, "view": 99, "credit": 0}),
        ),
        (
            "terminal.rename",
            json!({"id": id, "name": refused.repeat(5)}),
        ),
        ("terminal.rename", json!({"id": refused, "name": refused})),
        ("terminal.detach", json!({ "view": refused })),
        ("terminal.list", json!({ "after": refused })),
        ("terminal.bind_stream", json!({ "more": refused, "x": [1] })),
    ] {
        let answer = app.ask(method, params).to_string();
        // The last one takes no parameters and looks at none.
        assert!(
            answer.contains("error") || method == "terminal.bind_stream",
            "{answer}"
        );
        assert!(!answer.contains(refused.as_str()), "{answer}");
    }
    let described = describe_protocol();
    let methods = described["methods"].as_array().expect("methods").iter();
    let names = methods.map(|method| method["name"].as_str().expect("a name"));
    for name in names.filter(|name| name.starts_with("terminal.")) {
        assert!(app.called.contains(name), "{name} was forgotten");
    }

    // The folder is in the database, as text that can be purged, and in no
    // event. The rest is nowhere.
    assert!(!engine.log().contains(folder.as_str()));
    let in_events = format!("SELECT count(*) FROM events WHERE payload LIKE '%{folder}%'");
    assert_eq!(app.query(&in_events), [["0"]]);
    let as_text = format!("SELECT count(*) FROM content WHERE body LIKE '%{folder}'");
    assert_eq!(app.query(&as_text), [["1"]]);
    let engines = engine.data_dir();
    let engines = engines.parent().expect("a parent");
    let rest: Vec<_> = words.iter().filter(|word| *word != folder).collect();
    assert_eq!(files_with(engines, &rest), Vec::<String>::new());
    let anywhere = files_with(engines, &[folder]);
    assert!(
        anywhere.iter().all(|it| it.contains("goober.")),
        "{anywhere:?}"
    );
}

/// Events name things, and say how a program ended.
#[test]
fn terminal_events_hold_ids_only() {
    let engine = tracing_engine();
    let mut app = App::enter(&engine);
    let id = app.spawn(&["sh", "-c", "exit 3"]);
    app.wait_for_state(&id, "exited");
    let events = app.query(
        "SELECT kind, actor, entity_id, json_extract(payload, '$.data') FROM events ORDER BY seq",
    );
    assert_eq!(
        events,
        [
            [
                "terminal.started",
                "user",
                &id,
                r#"{"coding_run_id":null,"number":1,"owner":"shell","project_id":null}"#
            ],
            [
                "terminal.exited",
                "system",
                &id,
                r#"{"exit_code":3,"signal":null}"#
            ],
        ]
    );
}

/// Whether a terminal is idle is found out from numbers, told to whoever asks,
/// and kept nowhere.
#[test]
fn terminal_quiet_reads_no_text() {
    let engine = tracing_engine();
    let mut app = App::enter(&engine);
    let words = ["argument", "variable", "typed"].map(canary);
    let [argument, variable, typed] = &words;
    let id = app.spawn_with(json!({"cols": 200, "rows": 24}));
    let view = app.attach(&id, MUCH);
    app.input(
        &id,
        &format!("X={variable} /bin/sh -c 'echo $0; read x; read y' {argument}\r"),
    );
    app.read_until(view, |seen| seen.shows(&format!("\n{argument}")));
    app.input(&id, typed);
    app.read_to(view, typed);

    let events = app.query("SELECT count(*), max(seq) FROM events");
    let log = engine.log().len();
    let pid = app.look(&id)["pid"].to_string();
    let mut answers = String::new();
    for _ in 0..3 {
        let found = app.call("terminal.get", json!({ "id": id }));
        assert_eq!(found["value"]["screen"]["activity"], "busy");
        answers += &found.to_string();
        let refused = app.call("terminal.close", json!({"id": id, "only_if_idle": true}));
        assert_eq!(refused, json!({"refused": "busy"}));
        answers += &refused.to_string();
    }
    assert!(!words.iter().any(|word| answers.contains(word.as_str())));
    assert!(!answers.contains(&pid), "{answers}");
    assert_eq!(app.query("SELECT count(*), max(seq) FROM events"), events);
    // The log says that somebody has asked, and not what was found.
    let log = engine.log().split_off(log).to_lowercase();
    assert!(log.contains("terminal.close"));
    for found in ["busy", "idle", "unknown", "refused"] {
        assert!(!log.contains(found), "{log}");
    }
    app.call("terminal.close", json!({ "id": id }));
    // Not in the home folder, where the shell itself keeps what was typed.
    let words: Vec<_> = words.iter().collect();
    let found = files_with(&engine.data_dir(), &words);
    assert_eq!(found, Vec::<String>::new());
    let log = engine.log();
    assert!(!words.iter().any(|word| log.contains(word.as_str())));
}

/// Nothing that finds it out can read what a program is called, what it was
/// started with or what is in its environment. Nor does it write anything down.
#[test]
fn terminal_quiet_asks_for_no_text() {
    // Without the tests and what is said about it.
    let code_of = |file: &str| {
        let code = file.split("#[cfg(test)]").next().expect("a first part");
        let lines = code.lines().filter(|it| !it.trim_start().starts_with("//"));
        lines.collect::<Vec<_>>().join("\n")
    };
    let code = [
        include_str!("../src/services/terminal/quiet.rs"),
        include_str!("../src/services/terminal/numbers.rs"),
        include_str!("../src/process.rs"),
        include_str!("../../goober-pty/src/pty.rs"),
    ]
    .map(code_of);
    let [quiet, ..] = &code;
    for name in [
        "pbi_comm",
        "pbi_name",
        "pbsi_comm",
        "pth_name",
        "proc_name",
        "proc_pidpath",
        "PIDPATHINFO",
        "PROCARGS",
        "sysctl",
        "environ",
        "/bin/ps",
        "Command::new",
    ] {
        for (at, code) in code.iter().enumerate() {
            assert!(!code.contains(name), "file {at} knows {name}");
        }
    }
    let uses = quiet.lines().filter(|line| line.starts_with("use "));
    assert_eq!(
        uses.collect::<Vec<_>>(),
        [
            "use std::io;",
            "use std::time::Duration;",
            "use goober_protocol::terminal::TerminalActivity;",
            "use goober_pty::{End, Line};",
            "use tokio::time::sleep;",
            "use super::{Live, input};",
            "use crate::process::{Build, Kernel, Progress};",
        ],
        "what it can use decides what it can read"
    );
    for word in ["tracing", "screen(", "look(", "store", "database", "append"] {
        assert!(!quiet.contains(word), "it knows {word}");
    }
}

/// Where a terminal was goes with its project.
#[test]
fn purging_a_project_takes_the_folders_of_its_terminals() {
    let engine = tracing_engine();
    let mut app = App::enter(&engine);
    let folder = canary("folder");
    let dir = temp_dir();
    let place = dir.path().join(&folder);
    fs::create_dir(&place).expect("makes a folder");
    let channel = app.call("channel.create", json!({"name": "Garden", "agents": []}));
    let project = app.call(
        "project.create",
        json!({
            "channel_id": channel["value"]["id"],
            "name": "Shed",
            "workspace": {"kind": "folder", "path": place},
        }),
    );
    let project = &project["value"]["id"];
    let spawn = json!({"argv": ["true"], "project_id": project, "cols": 80, "rows": 24});
    let id = app.spawn_with(spawn.clone());
    app.wait_for_state(&id, "exited");

    app.call("project.close", json!({ "id": project }));
    assert_eq!(app.code("terminal.spawn", spawn), "project_closed");
    let purged = app.call("project.purge", json!({ "id": project }));
    assert_eq!(purged["value"]["finished"], true, "{purged}");
    let found = app.call("terminal.get", json!({ "id": id }));
    assert_eq!(found["value"]["cwd"], "purged");
    let engines = engine.data_dir();
    let engines = engines.parent().expect("a parent");
    assert_eq!(files_with(engines, &[&folder]), Vec::<String>::new());
}
