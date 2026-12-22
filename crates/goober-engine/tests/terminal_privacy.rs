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
                r#"{"coding_run_id":null,"owner":"shell","project_id":null}"#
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
