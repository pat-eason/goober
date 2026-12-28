//! What is in a file, and what it is called, is for whoever asked and for
//! nobody else.

mod common;
mod delivery;
mod projws;
mod workspace;

use std::collections::BTreeSet;

use goober_engine::describe_protocol;
use projws::{Scene, files_with, write};
use serde_json::{Value, json};
use workspace::{App, Canary};

#[test]
fn files_no_content_leak() {
    let mut scene = Scene::with(|command, _| {
        command.env("GOOBER_LOG", "trace");
    });
    let top = projws::repository(&scene.real.join("pond"));
    let ws = scene.workspace_at(&top);
    let (text, name) = (Canary::new(), Canary::new());
    let folder = format!("src/{}", name.0);
    let source = format!("{folder}/{}.rs", name.0);
    let files = [".env", ".ENV", "server/.ENV", &source];
    for file in files {
        write(&top.join(file), &format!("KEY={}\n", text.0));
    }
    write(
        &top.join(format!("{folder}/large")),
        &text.0.repeat(100_000),
    );
    scene.app.subscribe(0);

    let mut called = BTreeSet::new();
    let mut failures = Vec::new();
    let mut ask = |scene: &mut Scene, method: &str, params: Value| {
        called.insert(method.to_owned());
        let answer = scene.app.ask(method, params);
        if answer["error"].is_object() {
            failures.push(answer["error"].to_string());
        }
        answer["result"].clone()
    };
    ask(&mut scene, "files.watch", json!({"workspace_id": ws}));
    for file in files {
        let read = json!({"workspace_id": ws, "path": file});
        let read = ask(&mut scene, "files.read", read);
        assert!(text.is_in(read.to_string().as_bytes()));
        let diff = json!({"workspace_id": ws, "path": file, "compare": "uncommitted"});
        let diff = ask(&mut scene, "files.diff", diff);
        assert!(text.is_in(diff.to_string().as_bytes()));
        let mark = json!({"workspace_id": ws, "path": file, "content_id": diff["content_id"]});
        assert_eq!(ask(&mut scene, "files.mark_viewed", mark), json!({}));
    }
    let list = json!({"workspace_id": ws, "paths": files});
    let list = ask(&mut scene, "files.viewed_list", list);
    assert_eq!(list["marks"], json!(vec!["viewed"; 4]));
    let unmark = json!({"workspace_id": ws, "path": ".env"});
    ask(&mut scene, "files.unmark_viewed", unmark);
    // Git reads these, and complains about the settings with what is in them.
    write(&top.join("src/main.txt"), &text.0);
    let main = json!({"workspace_id": ws, "path": "src/main.txt", "compare": "uncommitted"});
    let diff = ask(&mut scene, "files.diff", main.clone());
    assert!(text.is_in(diff.to_string().as_bytes()));
    let config = top.join(".git/config");
    let plain = std::fs::read_to_string(&config).expect("reads");
    write(&config, &format!("{plain}[{}\n", text.0));
    ask(&mut scene, "files.diff", main);
    write(&config, &plain);
    let search = json!({"workspace_id": ws, "text": text.0});
    let search = ask(&mut scene, "files.search", search);
    // One is too large, and what usually holds secrets is left out.
    let found = search["lines"].as_array().expect("lines").iter();
    let found: Vec<_> = found
        .map(|it| it["path"].as_str().expect("a path"))
        .collect();
    assert_eq!(found, ["src/main.txt", &source]);
    for folder in ["", "src", &folder] {
        let list = json!({"workspace_id": ws, "folder": folder});
        ask(&mut scene, "files.list", list);
    }
    // Where it goes wrong, the answer does not say with what.
    let large = format!("{folder}/large/{}", text.0);
    for wrong in [
        &*text.0,
        &format!("../{}", text.0),
        &format!("{source}/x"),
        &large,
    ] {
        for (method, params) in [
            ("files.read", json!({"workspace_id": ws, "path": wrong})),
            ("files.read", json!({"workspace_id": wrong, "path": wrong})),
            ("files.read", json!({"workspace_id": ws, wrong: wrong})),
            (
                "files.diff",
                json!({"workspace_id": ws, "path": wrong, "compare": "uncommitted"}),
            ),
            (
                "files.diff",
                json!({"workspace_id": ws, "path": source, "old_path": wrong, "compare": "uncommitted"}),
            ),
            (
                "files.diff",
                json!({"workspace_id": wrong, "path": wrong, "compare": wrong}),
            ),
            (
                "files.search",
                json!({"workspace_id": wrong, "text": text.0}),
            ),
            (
                "files.search",
                json!({"workspace_id": ws, "text": format!("{wrong}\n{wrong}")}),
            ),
            ("files.list", json!({"workspace_id": ws, "folder": wrong})),
            ("files.list", json!({"workspace_id": wrong, "folder": ""})),
            ("files.watch", json!({"workspace_id": wrong})),
            ("files.unwatch", json!({"workspace_id": wrong})),
            (
                "files.mark_viewed",
                json!({"workspace_id": ws, "path": wrong, "content_id": wrong}),
            ),
            (
                "files.unmark_viewed",
                json!({"workspace_id": wrong, "path": wrong}),
            ),
            (
                "files.viewed_list",
                json!({"workspace_id": wrong, "paths": [wrong]}),
            ),
        ] {
            ask(&mut scene, method, params);
        }
    }
    // A change is told without saying where.
    write(&top.join(&source), &format!("KEY={} again\n", text.0));
    loop {
        let pushed = scene.app.next();
        assert!(!name.is_in(pushed.to_string().as_bytes()), "{pushed}");
        if pushed["kind"] == "files.changed" {
            break;
        }
    }
    ask(&mut scene, "files.unwatch", json!({"workspace_id": ws}));

    let described = describe_protocol();
    let all = described["methods"].as_array().expect("methods").iter();
    let all = all.map(|it| it["name"].as_str().expect("a name").to_owned());
    let all: BTreeSet<_> = all.filter(|it| it.starts_with("files.")).collect();
    assert_eq!(called, all, "none was forgotten");

    assert!(failures.len() >= 20, "{}", failures.len());
    for failure in &failures {
        for canary in [&text, &name] {
            assert!(!canary.is_in(failure.as_bytes()), "{failure}");
        }
        assert!(!failure.contains("\"internal\""), "{failure}");
    }
    for event in scene
        .app
        .query("SELECT kind || entity_id || payload FROM events")
    {
        assert!(!name.is_in(event[0].as_bytes()) && !text.is_in(event[0].as_bytes()));
    }
    let log = scene.engine.log();
    assert!(log.contains("DEBUG") && log.contains("files.read"));
    assert_eq!(files_with(&scene.engine, &[&text, &name]), [""; 0]);
}
