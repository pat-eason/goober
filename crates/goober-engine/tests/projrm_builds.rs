//! The separate worktrees of builds, which go by the same rules as workspaces,
//! and are taken back when a build does not start.

mod common;
mod delivery;
mod projws;
mod workspace;

use std::path::{Path, PathBuf};

use projws::removal::{kinds, records};
use projws::{Scene, commit, differences, git, path, snapshot, write};
use serde_json::{Value, json};
use workspace::App;

struct Build {
    id: Value,
    tree: PathBuf,
}

impl Build {
    fn params(&self) -> Value {
        json!({"id": self.id})
    }

    fn state(&self, scene: &mut Scene) -> String {
        let sql = format!("SELECT state FROM build_worktree WHERE id = {}", self.id);
        let sql = sql.replace('"', "'");
        scene.app.query(&sql)[0][0].clone()
    }
}

/// As the service of handoffs makes one: a worktree on a branch of its own.
fn build(scene: &mut Scene, main: &Path, project: &Value, name: &str) -> Build {
    let tree = path(project).with_file_name(format!("one--{name}"));
    let branch = format!("goober/one--{name}");
    let at = tree.to_str().expect("text");
    git(main, &["worktree", "add", "-q", "-b", &branch, at]);
    let id = scene.add_row(json!({
        "kind": "build_worktree", "project": project["id"], "path": tree, "branch": branch,
        "base": git(main, &["rev-parse", "HEAD"]),
    }));
    Build { id, tree }
}

#[test]
fn build_worktree_rules() {
    let mut scene = Scene::new();
    let (main, repository) = scene.repository("shop");
    let one = scene.project(&repository, "one", json!({}));
    let build = build(&mut scene, &main, &one, "fix");
    write(&build.tree.join("src/main.txt"), "edited\n");
    write(&build.tree.join(".env"), "SECRET=1\n");
    let before = snapshot(&build.tree);

    let asked = scene.app.call("worktree.remove", build.params());
    assert_eq!(asked["outcome"], "workspace_has_work");
    assert_eq!(kinds(&asked["report"]), ["changed", "ignored"]);
    let report = scene.app.call("worktree.report", build.params());
    assert_eq!(asked["report"], report);
    let mut params = build.params();
    params["seen"] = report["seen"].clone();

    // While an agent works in it.
    let running = scene.add_row(json!({
        "kind": "coding_run", "project": one["id"], "path": build.tree, "state": "working",
    }));
    let code = scene.app.code("worktree.remove", params.clone());
    assert_eq!(code, "workspace_in_use");
    assert_eq!(build.state(&mut scene), "ready");
    let ended = json!({"table": "coding_run", "id": running, "state": "ended"});
    scene.app.call("test.state", ended);
    // A yes to something else.
    write(&build.tree.join("more"), "x");
    let changed = scene.app.call("worktree.remove", params.clone());
    assert_eq!(changed["outcome"], "workspace_changed");
    std::fs::remove_file(build.tree.join("more")).expect("remove");

    scene.trash_does("fail");
    let code = scene.app.code("worktree.remove", params.clone());
    assert_eq!(code, "trash_failed");
    assert_eq!(build.state(&mut scene), "ready");
    assert_eq!(differences(&build.tree, &before), [""; 0]);
    scene.trash_does("");

    let done = scene.app.call("worktree.remove", params);
    assert_eq!(done["outcome"], "trashed");
    let there = scene.trash().join("one--fix");
    assert_eq!(differences(&there, &before), [""; 0]);
    assert_eq!(build.state(&mut scene), "trashed");
    assert_eq!(records(&main), ["one", "shop"], "and not the workspace's");
    assert_ne!(git(&main, &["branch", "--list", "goober/one--fix"]), "");
    // The two kinds do not know each other's ids.
    let other = json!({"id": one["workspace"]["id"]});
    let code = scene.app.code("worktree.remove", other);
    assert_eq!(code, "workspace_not_found");
    assert_eq!(scene.app.call("test.rebuild", json!({})), true);
}

/// A build that did not start.
#[test]
fn a_build_is_rolled_back() {
    let mut scene = Scene::new();
    let (main, repository) = scene.repository("shop");
    let one = scene.project(&repository, "one", json!({}));
    let has_branch = |name: &str| {
        let branch = format!("goober/one--{name}");
        !git(&main, &["branch", "--list", &branch]).is_empty()
    };

    // The setup has put files there that git ignores. They go along.
    let clean = build(&mut scene, &main, &one, "clean");
    write(&clean.tree.join("node_modules/a.js"), "x");
    let done = scene.app.call("test.roll_back", clean.id.clone());
    assert_eq!(done, json!({"folder": true, "branch": true}));
    assert!(!clean.tree.exists() && !has_branch("clean"));
    assert!(scene.trash().join("one--clean/node_modules/a.js").exists());
    assert_eq!(clean.state(&mut scene), "trashed");

    // Work of any kind keeps both.
    type Change<'a> = &'a dyn Fn(&Path);
    let changes: [(&str, Change<'_>); 4] = [
        ("edit", &|tree| write(&tree.join("src/main.txt"), "x")),
        ("file", &|tree| write(&tree.join("new"), "x")),
        ("commit", &|tree| {
            write(&tree.join("new"), "x");
            commit(tree, "work");
        }),
        ("elsewhere", &|tree| {
            git(tree, &["checkout", "-q", "--detach"]);
        }),
    ];
    for (name, change) in changes {
        let build = build(&mut scene, &main, &one, name);
        change(&build.tree);
        let before = snapshot(&build.tree);
        let done = scene.app.call("test.roll_back", build.id.clone());
        assert_eq!(done, json!({"folder": false, "branch": false}), "{name}");
        assert_eq!(differences(&build.tree, &before), [""; 0], "{name}");
        assert!(has_branch(name), "{name}");
        assert_eq!(build.state(&mut scene), "ready", "{name}");
    }

    // The branch has moved, though the worktree has no commit that is only there.
    let moved = build(&mut scene, &main, &one, "moved");
    write(&moved.tree.join("new"), "x");
    commit(&moved.tree, "work");
    git(&main, &["branch", "copy", "goober/one--moved"]);
    let done = scene.app.call("test.roll_back", moved.id.clone());
    assert_eq!(done, json!({"folder": false, "branch": false}));
    assert!(moved.tree.exists() && has_branch("moved"));

    // When the Trash does not work, nothing is lost either.
    let stuck = build(&mut scene, &main, &one, "stuck");
    scene.trash_does("fail");
    let code = scene.app.code("test.roll_back", stuck.id.clone());
    assert_eq!(code, "trash_failed");
    assert!(stuck.tree.exists() && has_branch("stuck"));
}

/// An engine that died over one is settled by the next.
#[test]
fn a_crash_while_a_build_worktree_goes() {
    for (does, state) in [("die before", "ready"), ("die after", "trashed")] {
        let mut scene = Scene::new();
        let (main, repository) = scene.repository("shop");
        let one = scene.project(&repository, "one", json!({}));
        let build = build(&mut scene, &main, &one, "fix");
        scene.trash_does(does);
        scene.app.send("worktree.remove", build.params());
        scene.app.wait_for_the_end();
        let mut scene = scene.after_a_crash(|data| {
            std::fs::write(data.join("trash-does"), "").expect("write");
        });
        common::wait_for("it to be settled", || {
            (build.state(&mut scene) == state).then_some(())
        });
        assert_eq!(build.tree.exists(), state == "ready");
    }
}
