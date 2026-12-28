//! Looking for a text in the files of a workspace, over the real socket.

mod common;
mod delivery;
mod projws;
mod workspace;

use std::os::unix::fs::symlink;

use projws::{Scene, git, path, write};
use serde_json::{Value, json};
use workspace::{App, Canary, id};

fn search(scene: &mut Scene, workspace: &str, text: &str) -> Value {
    let params = json!({"workspace_id": workspace, "text": text});
    scene.app.ask("files.search", params)["result"].clone()
}

/// `src/pay.rs:3 the line`
fn lines(found: &Value) -> Vec<String> {
    let lines = found["lines"].as_array().expect("lines").iter();
    let text = |it: &Value| it.as_str().expect("a text").to_owned();
    let line = |it: &Value| format!("{}:{} {}", text(&it["path"]), it["line"], text(&it["text"]));
    lines.map(line).collect()
}

/// What git ignores, what usually holds secrets, keys, links and other repositories
/// are left out, and the rest is in the order of the folders.
#[test]
fn a_text_in_all_files() {
    let mut scene = Scene::new();
    let (_, repository) = scene.repository("pond");
    let project = scene.project(&repository, "Pond", json!({}));
    let (top, ws) = (path(&project), id(&project["workspace"]));
    write(&top.join("README.md"), "# Pond\n\nRound the FEE up.\n");
    write(
        &top.join("src/pay.ts"),
        "import fs;\nconst fee = 3;\nfee;\n",
    );
    write(&top.join("src/a/deep.ts"), "// no such thing\n// coffee\n");
    write(&top.join(".gitignore"), "/dist\n");
    write(&top.join("dist/out.js"), "fee\n");
    write(&top.join(".env"), "FEE=1\n");
    // The app asks before it shows these, and agents may read them.
    write(&top.join(".env.example"), "FEE=\n");
    write(
        &top.join("src/credentials.rs"),
        "let fee = \"swordfish\";\n",
    );
    write(&scene.real.join("outside"), "fee\n");
    symlink(scene.real.join("outside"), top.join("link")).expect("a link");
    write(&top.join("other/fee.txt"), "fee\n");
    git(&top.join("other"), &["init", "-q"]);

    let found = search(&mut scene, &ws, "Fee");
    assert_eq!(
        lines(&found),
        [
            "README.md:3 Round the FEE up.",
            "src/pay.ts:2 const fee = 3;",
            "src/pay.ts:3 fee;",
            "src/a/deep.ts:2 // coffee",
        ]
    );
    assert_eq!(found["end"], "all");
    // Three files that can hold secrets, and the other repository.
    assert_eq!(found["left_out"], 4);
    assert!(lines(&search(&mut scene, &ws, "no fee")).is_empty());
    // It is a text, and no pattern.
    assert!(lines(&search(&mut scene, &ws, "f.e")).is_empty());
}

#[test]
fn a_folder_without_git_and_more_than_anybody_reads() {
    let mut scene = Scene::new();
    let ws = scene.in_folder("shed");
    let top = scene.real.join("shed");
    write(&top.join("deep/list.txt"), &"a tin of paint\n".repeat(400));
    let long = format!("{}tin{}\n", "x".repeat(500), "y".repeat(500));
    write(&top.join("long.txt"), &long);
    let found = search(&mut scene, &ws, "tin");
    let all = found["lines"].as_array().expect("lines");
    assert_eq!(all.len(), 300);
    assert_eq!(found["end"], "more_lines");
    // The part of a long line in which it is.
    assert_eq!(all[0]["path"], "long.txt");
    let text = all[0]["text"].as_str().expect("a text");
    assert!(text.contains("tin") && text.len() == 200, "{text}");
    assert_eq!(
        (&all[0]["cut_before"], &all[0]["cut_after"]),
        (&json!(true), &json!(true))
    );
}

#[test]
fn what_is_not_looked_for() {
    let mut scene = Scene::new();
    let ws = scene.in_folder("shed");
    let key = format!("sk-{}", "a1B2c3D4".repeat(6));
    for (text, code) in [
        ("", "search_empty"),
        ("  ", "search_empty"),
        (&*"x".repeat(201), "search_too_long"),
        ("one\ntwo", "search_several_lines"),
        (&*key, "search_for_key"),
    ] {
        let params = json!({"workspace_id": ws, "text": text});
        assert_eq!(scene.app.code("files.search", params), code, "{text}");
    }
    let nowhere = json!({"workspace_id": Canary::new().0, "text": "tin"});
    assert_eq!(
        scene.app.code("files.search", nowhere),
        "workspace_not_found"
    );
}
