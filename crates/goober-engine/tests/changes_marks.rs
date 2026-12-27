//! What git says about the files in a folder, and which files the search knows.

mod common;
mod delivery;
mod projws;
mod workspace;

use std::fs;

use common::wait_for;
use projws::changes::{Tree, pipe};
use projws::files::Look;
use projws::{Scene, commit, files_with, git, write};
use serde_json::{Value, json};
use workspace::{App, Canary};

/// What a folder has, as `mark name`.
fn marked(list: &Value) -> Vec<String> {
    let entries = list["entries"].as_array();
    let entries = entries.unwrap_or_else(|| panic!("{list}")).iter();
    let text = |it: &Value| it.as_str().unwrap_or("-").to_owned();
    entries
        .map(|it| format!("{} {}", text(&it["mark"]), text(&it["name"])))
        .collect()
}

fn list(scene: &mut Scene, workspace: &str, folder: &str, show_ignored: bool) -> Value {
    let params = json!({
        "workspace_id": workspace, "folder": folder, "show_ignored": show_ignored,
    });
    let mut answer = scene.app.ask("files.list", params);
    assert!(answer["error"].is_null(), "{answer}");
    answer["result"].take()
}

/// A workspace with one of everything.
fn with_everything(scene: &mut Scene) -> Tree {
    let tree = scene.tree("shop", |main| {
        write(&main.join(".gitignore"), "node_modules\n.env\n*.log\n");
        for name in ["same", "changed", "gone", "src/deep/file", "lib/a"] {
            write(&main.join(name), "one\n");
        }
        commit(main, "two");
    });
    let put = |name: &str, text: &str| write(&tree.path.join(name), text);
    put("changed", "two\n");
    put("src/deep/file", "two\n");
    put("lib/run.log", "x");
    put("new", "new\n");
    put("folder/new", "new\n");
    put(".env", "KEY=1\n");
    put("node_modules/pack/index.js", "x");
    put("staged", "x");
    git(&tree.path, &["add", "staged"]);
    fs::remove_file(tree.path.join("gone")).expect("remove");
    tree
}

#[test]
fn list_ignore_marks() {
    let mut scene = Scene::new();
    let tree = with_everything(&mut scene);
    let id = &tree.id;
    let top = list(&mut scene, id, "", false);
    let shown = [
        "- .gitignore",
        "changed changed",
        "untracked folder",
        "- lib",
        "untracked new",
        "- same",
        "changed src",
        "added staged",
    ];
    assert_eq!(marked(&top), shown);
    assert_eq!(
        (&top["marks"], &top["ignored"]),
        (&json!("known"), &json!(2))
    );
    // Whoever does not ask for them does not get them.
    let without = scene.app.list(id, "")["result"].take();
    assert_eq!(without, top);

    let all = list(&mut scene, id, "", true);
    let ignored = ["ignored .env", "ignored node_modules"];
    for name in ignored {
        assert!(marked(&all).contains(&name.to_owned()), "{all}");
    }
    assert_eq!(all["entries"].as_array().map(Vec::len), Some(10));
    // It says how many are left out, and here none is.
    assert_eq!(all["ignored"], 0);
    let one = |folder: &str, all: bool, scene: &mut Scene| marked(&list(scene, id, folder, all));
    assert_eq!(one("lib", false, &mut scene), ["- a"]);
    assert_eq!(one("lib", true, &mut scene), ["- a", "ignored run.log"]);
    let src = one("src", false, &mut scene);
    assert_eq!(src, ["changed deep", "- main.txt"]);
    assert_eq!(one("folder", false, &mut scene), ["untracked new"]);
    // In an ignored folder everything is.
    let inside = list(&mut scene, id, "node_modules", false);
    assert_eq!((marked(&inside), &inside["ignored"]), (vec![], &json!(1)));
    let inside = one("node_modules", true, &mut scene);
    assert_eq!(inside, ["ignored pack"]);
    // It can still be read by whoever has its name.
    assert_eq!(scene.app.text(id, ".env").as_deref(), Ok("KEY=1\n"));
    // Names that git would take for patterns.
    write(&tree.path.join("odd/:!run.log"), "x");
    write(&tree.path.join("odd/:(glob)*"), "x");
    let odd = one("odd", true, &mut scene);
    assert_eq!(odd, ["ignored :!run.log", "untracked :(glob)*"]);
    // This folder is new to git, and what is ignored is left out all the same.
    let odd = one("odd", false, &mut scene);
    assert_eq!(odd, ["untracked :(glob)*"]);

    // A folder that no git knows has no marks, and hides nothing.
    let plain = scene.in_folder("plain");
    write(&scene.real.join("plain/.gitignore"), ".env\n");
    write(&scene.real.join("plain/.env"), "x");
    let found = list(&mut scene, &plain, "", false);
    assert_eq!(marked(&found), ["- .env", "- .gitignore"]);
    assert_eq!(
        (&found["marks"], &found["ignored"]),
        (&json!("none"), &json!(0))
    );
}

/// Git waits for a pipe. The files are there all the same, and so is what would
/// have been hidden, because nobody knows that it is ignored.
#[test]
fn a_list_does_not_wait_for_git() {
    let mut scene = Scene::new();
    let tree = with_everything(&mut scene);
    write(&tree.path.join("lib/b"), "x");
    pipe(&tree.path.join(".gitignore"));
    scene.app.call("test.limits", json!({"marks_ms": 1_000}));
    let found = list(&mut scene, &tree.id, "", false);
    assert_eq!(
        (&found["marks"], &found["ignored"]),
        (&json!("unknown"), &json!(0))
    );
    let names = marked(&found);
    assert!(names.contains(&"- .env".to_owned()), "{names:?}");
    assert!(names.contains(&"- node_modules".to_owned()), "{names:?}");
    scene.wait_for_no_children();
}

/// What the search has for a workspace.
fn indexed(scene: &mut Scene, workspace: &str) -> Vec<String> {
    let documents = format!(
        "SELECT ref_id FROM search_doc WHERE kind = 'file' AND scope_id = '{workspace}'
         ORDER BY ref_id"
    );
    let found = scene.app.query(&documents);
    let path = |row: &Vec<String>| row[0][workspace.len() + 1..].to_owned();
    found.iter().map(path).collect()
}

#[test]
fn search_files_indexed() {
    let mut scene = Scene::new();
    let secret = Canary::new();
    let tree = with_everything(&mut scene);
    write(&tree.path.join("changed"), &secret.0);
    write(&tree.path.join("new"), &secret.0);
    write(&tree.path.join(".env"), &secret.0);
    git(&scene.real, &["init", "-q", "own"]);
    write(&scene.real.join("own/inside"), "x");
    fs::rename(scene.real.join("own"), tree.path.join("own")).expect("rename");
    assert_eq!(indexed(&mut scene, &tree.id), [""; 0]);

    scene.changes(&tree.id, "uncommitted");
    let mut wanted = vec![
        ".gitignore",
        "changed",
        "folder/new",
        "lib/a",
        "new",
        "same",
        "src/deep/file",
        "src/main.txt",
        "staged",
    ];
    let until = |scene: &mut Scene, wanted: &[&str]| {
        wait_for("the search to know the files", || {
            (indexed(scene, &tree.id) == wanted).then_some(())
        });
    };
    until(&mut scene, &wanted);
    // Names only, and nothing of a file.
    assert_eq!(files_with(&scene.engine, &[&secret]), [""; 0]);

    fs::remove_file(tree.path.join("new")).expect("remove");
    write(&tree.path.join("newer"), "x");
    scene.changes(&tree.id, "since_base");
    wanted[4] = "newer";
    until(&mut scene, &wanted);

    // Half a list takes nothing out of the index.
    pipe(&tree.path.join("lib/.gitignore"));
    fs::remove_file(tree.path.join("same")).expect("remove");
    let ask = |scene: &mut Scene| scene.ask_changes(&tree.id, "uncommitted");
    let half = scene.with_little_time(ask)["result"].take();
    assert_eq!(half["complete"], false);
    let found = indexed(&mut scene, &tree.id);
    assert!(found.contains(&"newer".to_owned()) && found.contains(&"same".to_owned()));
}

/// Whoever opens the search wants to find a file, and has not looked at a change.
#[test]
fn files_are_found_before_anybody_looks_at_changes() {
    let mut scene = Scene::new();
    let shop = scene.tree("shop", |_| {});
    let copy = scene.tree("copy", |_| {});
    let project = |scene: &mut Scene, workspace: &str| {
        let of = format!("SELECT project_id FROM workspace WHERE id = '{workspace}'");
        scene.app.query(&of)[0][0].clone()
    };
    let projects = [&shop, &copy].map(|it| project(&mut scene, &it.id));
    write(&shop.path.join("lib/retry-later.ts"), "x");
    write(&copy.path.join("lib/retry-later.ts"), "x");
    let ask = |of: &str| json!({ "workspace_id": of });
    for tree in [&shop, &copy] {
        assert_eq!(indexed(&mut scene, &tree.id), [""; 0]);
        // They can be found as soon as this has answered.
        scene.app.call("search.add_files", ask(&tree.id));
        let known = indexed(&mut scene, &tree.id);
        assert!(
            known.contains(&"lib/retry-later.ts".to_owned()),
            "{known:?}"
        );
    }

    for (tree, near) in [(&shop, &projects[0]), (&copy, &projects[1])] {
        let params = json!({"text": "retry", "kinds": ["file"], "near": near});
        let found = scene.app.call("search.query", params);
        let hits = found["groups"][0]["hits"].as_array().expect("hits");
        assert_eq!(hits.len(), 2);
        assert_eq!(hits[0]["id"], format!("{}/lib/retry-later.ts", tree.id));
    }
    // A project that is gone by now is near nothing.
    let params = json!({"text": "retry", "kinds": ["file"], "near": "gone"});
    let found = scene.app.call("search.query", params);
    assert_eq!(found["groups"][0]["total"], 2);

    let code = scene.app.code("search.add_files", ask("nobody"));
    assert_eq!(code, "workspace_not_found");
}

/// More than the search takes, and more than the list of changes has.
#[test]
fn a_repository_with_many_files() {
    let mut scene = Scene::new();
    let tree = scene.tree("shop", |_| {});
    for number in 0..5_100 {
        let folder = tree.path.join(format!("many/{}", number / 1_000));
        fs::create_dir_all(&folder).expect("create");
        fs::write(folder.join(format!("{number}")), "").expect("write");
    }
    let changes = scene.changes(&tree.id, "uncommitted");
    assert_eq!(changes["complete"], false);
    let counted = "SELECT count(*) FROM search_doc WHERE kind = 'file'";
    wait_for("the search to know all files", || {
        (scene.app.query(counted)[0][0] == "5102").then_some(())
    });
}
