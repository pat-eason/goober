//! Files that the user has marked as viewed.

mod common;
mod delivery;
mod projws;
mod workspace;

use std::fs;
use std::os::unix::fs::symlink;
use std::path::Path;

use projws::changes::{Tree, pipe};
use projws::{Scene, files_with, git, write};
use serde_json::{Value, json};
use workspace::{App, Canary};

/// What `files.diff` says that is on screen now.
fn seen(scene: &mut Scene, workspace: &str, path: &str) -> String {
    let diff = scene.diff(workspace, path, json!({}));
    let id = diff["content_id"].as_str();
    id.unwrap_or_else(|| panic!("no id: {diff}")).to_owned()
}

fn ask_to_mark(scene: &mut Scene, workspace: &str, path: &str, seen: &str) -> Value {
    let params = json!({"workspace_id": workspace, "path": path, "content_id": seen});
    scene.app.ask("files.mark_viewed", params)
}

/// Look at a file and mark it.
fn view(scene: &mut Scene, workspace: &str, path: &str) {
    let seen = seen(scene, workspace, path);
    let answer = ask_to_mark(scene, workspace, path, &seen);
    assert_eq!(answer["result"], json!({}), "{path}: {answer}");
}

fn marks(scene: &mut Scene, workspace: &str, paths: &[&str]) -> Value {
    let params = json!({"workspace_id": workspace, "paths": paths});
    scene.app.call("files.viewed_list", params)["marks"].take()
}

fn stored(scene: &mut Scene) -> Vec<Vec<String>> {
    scene.app.query("SELECT * FROM file_viewed")
}

/// The project of a workspace, as the helpers about removing want it.
fn project(tree: &Tree) -> Value {
    json!({"id": tree.project, "workspace": {"id": tree.id}})
}

#[test]
fn file_viewed_marks() {
    let mut scene = Scene::new();
    let tree = scene.tree("shop", |_| {});
    let canary = Canary::new();
    let new = format!("src/{}.rs", canary.0);
    write(&tree.path.join(&new), "one\n");
    write(&tree.path.join("src/main.txt"), "edited\n");
    let paths = [&*new, "src/main.txt", "untouched"];
    let none = json!([null, null, null]);
    assert_eq!(marks(&mut scene, &tree.id, &paths), none);

    let event = "SELECT max(seq) FROM events";
    let before = scene.app.query(event);
    view(&mut scene, &tree.id, &new);
    let one = json!(["viewed", null, null]);
    assert_eq!(marks(&mut scene, &tree.id, &paths), one);
    view(&mut scene, &tree.id, "src/main.txt");
    let both = json!(["viewed", "viewed", null]);
    assert_eq!(marks(&mut scene, &tree.id, &paths), both);

    // Whatever writes to the file takes the mark away. The time of a file does
    // not matter, and neither does git.
    write(&tree.path.join(&new), "two\n");
    let changed = json!(["changed", "viewed", null]);
    assert_eq!(marks(&mut scene, &tree.id, &paths), changed);
    write(&tree.path.join(&new), "one\n");
    git(&tree.path, &["add", "-A"]);
    assert_eq!(marks(&mut scene, &tree.id, &paths), both);
    // One that is gone can be viewed too, and is another thing than before.
    fs::remove_file(tree.path.join("src/main.txt")).expect("remove");
    let gone = json!(["viewed", "changed", null]);
    assert_eq!(marks(&mut scene, &tree.id, &paths), gone);
    view(&mut scene, &tree.id, "src/main.txt");
    assert_eq!(marks(&mut scene, &tree.id, &paths), both);

    let unmark = json!({"workspace_id": tree.id, "path": "src/main.txt"});
    for _ in 0..2 {
        scene.app.call("files.unmark_viewed", unmark.clone());
        assert_eq!(marks(&mut scene, &tree.id, &paths), one);
    }

    // Only ids and digests are stored, and no event tells of it.
    assert_eq!(scene.app.query(event), before);
    let rows = stored(&mut scene);
    let [row] = &rows[..] else { panic!("{rows:?}") };
    assert_eq!(row[0], tree.id);
    let is_digest = |it: &String| it.len() == 64 && it.bytes().all(|it| it.is_ascii_hexdigit());
    assert!(is_digest(&row[1]) && is_digest(&row[2]), "{row:?}");
    assert!(row[3].parse::<u64>().is_ok() && row.len() == 4, "{row:?}");
    // And not the one that everybody who has the file can make.
    assert_ne!(row[2], seen(&mut scene, &tree.id, &new));
    // The search index has the paths, and nothing else does.
    let claimed = "SELECT quote(workspace_id) || path_digest || content_digest FROM file_viewed";
    for row in scene.app.query(claimed) {
        assert!(!canary.is_in(row[0].as_bytes()));
    }
}

#[test]
fn marks_stay_in_the_trash_and_go_with_the_workspace() {
    let mut scene = Scene::new();
    let one = scene.tree("shop", |_| {});
    let two = scene.tree_of(&one.main, &one.repository, "two");
    for tree in [&one, &two] {
        write(&tree.path.join("new"), "new\n");
        view(&mut scene, &tree.id, "new");
    }
    let listed = |scene: &mut Scene, id: &str| marks(scene, id, &["new"]);

    scene.remove(&project(&one));
    let code = json!({"workspace_id": one.id, "paths": ["new"]});
    let code = scene.app.code("files.viewed_list", code);
    assert_eq!(code, "workspace_not_ready");
    assert_eq!(stored(&mut scene).len(), 2);
    let id = json!({"id": one.id});
    scene.app.call("workspace.restore_from_trash", id.clone());
    assert_eq!(listed(&mut scene, &one.id), json!(["viewed"]));
    // This makes a new folder, without the file that git never had.
    scene.remove(&project(&one));
    scene.recover(&project(&one));
    assert_eq!(listed(&mut scene, &one.id), json!(["changed"]));

    scene.app.call("workspace.forget", id);
    let rows = stored(&mut scene);
    assert_eq!((rows.len(), &rows[0][0]), (1, &two.id));

    // What is purged has nothing left either.
    let closed = json!({"id": two.project});
    scene.app.value("project.close", closed.clone());
    assert_eq!(stored(&mut scene).len(), 1);
    scene.app.value("project.purge", closed);
    assert_eq!(stored(&mut scene), Vec::<Vec<String>>::new());
}

#[test]
fn only_what_was_seen_can_be_marked() {
    let mut scene = Scene::new();
    let tree = scene.tree("shop", |_| {});
    let file = tree.path.join("new");
    write(&file, "one\n");
    let one = seen(&mut scene, &tree.id, "new");
    write(&file, "two\n");
    let two = seen(&mut scene, &tree.id, "new");
    write(&tree.path.join("other"), "one\n");
    // Something was written after it was on screen.
    let code = |scene: &mut Scene, path: &str, seen: &str| {
        let answer = ask_to_mark(scene, &tree.id, path, seen);
        answer["error"]["code"].as_str().map(str::to_owned)
    };
    let changed = Some("file_changed".to_owned());
    assert_eq!(code(&mut scene, "new", &one), changed);
    assert_eq!(code(&mut scene, "new", ""), changed);
    assert_eq!(code(&mut scene, "new", &two.to_uppercase()), changed);

    // Nothing outside of the workspace is read.
    symlink(&tree.main, tree.path.join("away")).expect("link");
    fs::remove_file(tree.path.join("src/main.txt")).expect("remove");
    let nothing = seen(&mut scene, &tree.id, "src/main.txt");
    write(&tree.main.join("there"), "one\n");
    assert_eq!(code(&mut scene, "away/there", &one), changed);
    assert_eq!(code(&mut scene, "away/there", &nothing), None);
    for (path, why) in [
        ("../there", "file_path_invalid"),
        ("/etc/hosts", "file_path_invalid"),
        ("", "file_path_invalid"),
        (".git", "file_in_git"),
    ] {
        let said = code(&mut scene, path, &one);
        assert_eq!(said.as_deref(), Some(why), "{path}");
    }
    let kept = json!([null, null, "viewed", null]);
    let asked = ["new", "other", "away/there", "../there"];
    assert_eq!(marks(&mut scene, &tree.id, &asked), kept);
    let there = json!({"workspace_id": "nobody", "path": "new", "content_id": two});
    let said = scene.app.code("files.mark_viewed", there);
    assert_eq!(said, "workspace_not_found");
}

#[test]
fn a_file_that_nobody_can_compare_is_not_shown_as_viewed() {
    let mut scene = Scene::new();
    let tree = scene.tree("shop", |_| {});
    let names = ["pipe", "large", "nested", "fine"];
    for name in names {
        write(&tree.path.join(name), "one\n");
        view(&mut scene, &tree.id, name);
    }
    let path = |name: &str| tree.path.join(name);
    pipe(&path("pipe"));
    let large = fs::File::options().write(true).open(path("large"));
    let large = large.expect("opens");
    // It takes no room on the drive.
    large.set_len(1024 * 1024 * 1024).expect("sets");
    fs::remove_file(path("nested")).expect("remove");
    projws::repository(&path("nested"));
    let marks_now = marks(&mut scene, &tree.id, &names);
    let expected = json!(["unknown", "unknown", "unknown", "viewed"]);
    assert_eq!(marks_now, expected);

    let many: Vec<_> = (0..5_001).map(|it| it.to_string()).collect();
    let mut list = json!({"workspace_id": tree.id, "paths": many});
    let code = scene.app.code("files.viewed_list", list.clone());
    assert_eq!(code, "too_many_files");
    list["paths"].as_array_mut().expect("a list").pop();
    let answer = scene.app.call("files.viewed_list", list);
    assert_eq!(answer["marks"], json!(vec![Value::Null; 5_000]));
}

#[test]
fn a_mark_leaves_no_path_anywhere() {
    let mut scene = Scene::with(|command, _| {
        command.env("GOOBER_LOG", "trace");
    });
    // No list was asked for, so the search index does not know the file.
    let top = projws::repository(&scene.real.join("pond"));
    let ws = scene.workspace_at(&top);
    let (name, text) = (Canary::new(), Canary::new());
    let path = format!("src/{}", name.0);
    write(&top.join(&path), &text.0);
    view(&mut scene, &ws, &path);
    assert_eq!(marks(&mut scene, &ws, &[&path]), json!(["viewed"]));
    write(&top.join(&path), "other");
    assert_eq!(marks(&mut scene, &ws, &[&path]), json!(["changed"]));
    let digests = scene.app.query("SELECT path_digest FROM file_viewed");
    assert_eq!(digests.len(), 1);
    assert_eq!(files_with(&scene.engine, &[&name, &text]), [""; 0]);
    assert!(Path::new(&top).join(&path).exists());
}
