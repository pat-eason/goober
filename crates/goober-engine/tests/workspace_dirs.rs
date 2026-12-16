//! Which folders a project may have, and that it has exactly one workspace.
//! The unit tests in `folders.rs` go through more spellings and links.

mod common;
mod delivery;
mod workspace;

use std::fs;
use std::os::unix::fs::symlink;
use std::path::Path;
use std::sync::Barrier;
use std::thread;

use common::temp_dir;
use delivery::Follower;
use serde_json::{Value, json};
use workspace::worktrees::WORKTREES;
use workspace::{App, Canary, files_with, folder_params, folders, id, start, start_with};

/// How many projects and workspaces there are, and how many texts.
fn counts(app: &mut Follower) -> Vec<String> {
    let counts = "SELECT (SELECT count(*) FROM project), (SELECT count(*) FROM workspace),
      (SELECT count(*) FROM path_claim), (SELECT count(*) FROM content)";
    app.query(counts).remove(0)
}

#[test]
fn workspace_dirs() {
    let home = temp_dir();
    let engine = start_with(temp_dir(), |command| {
        command.env("HOME", home.path());
    });
    let mut app = Follower::enter(&engine);
    let channel = app.channel(&[]);
    let (_dir, real) = folders();
    for made in ["code/app/src", "code/other", "code/app-two", "free"] {
        fs::create_dir_all(real.join(made)).expect("create");
    }
    fs::write(real.join("file"), "x").expect("write");
    symlink(real.join("loop-b"), real.join("loop-a")).expect("link");
    symlink(real.join("loop-a"), real.join("loop-b")).expect("link");
    symlink(real.join("code"), real.join("link")).expect("link");

    // Asked for through a link and with a slash too many, stored without both.
    let project = app.folder(&channel, "App", &real.join("link/app/"));
    let stored = real.join("code/app");
    let path = json!({"text": stored.to_str().expect("text")});
    assert_eq!(project["workspace"]["path"], path);
    let claimed = app.query("SELECT path FROM path_claim");
    assert_eq!(claimed, [[stored.to_str().expect("text")]]);

    // Moved away, with a link in its place: the same folder by another name.
    let moved = real.join("free/app");
    fs::rename(&stored, &moved).expect("rename");
    symlink(&moved, &stored).expect("link");
    for (path, why) in [
        ("free/app", "folder_in_workspace"),
        ("free/app/src", "folder_in_workspace"),
        ("free", "folder_contains_workspace"),
    ] {
        let params = folder_params(&channel, "Bad", &real.join(path));
        assert_eq!(app.code("project.create", params), why, "{path}");
    }
    fs::remove_file(&stored).expect("remove the link");
    fs::rename(&moved, &stored).expect("rename");

    // A neighbour whose name starts the same is no part of it.
    app.folder(&channel, "Two", &real.join("code/app-two"));

    let before = counts(&mut app);
    let data_dir = engine.data_dir();
    fs::create_dir_all(data_dir.join("workspaces/x")).expect("create");
    let around_data = data_dir.parent().expect("a parent");
    for (path, why) in [
        (real.join("missing"), "folder_not_found"),
        (real.join("file"), "folder_not_a_folder"),
        (real.join("loop-a"), "folder_link_loop"),
        (real.join("code/app"), "folder_in_workspace"),
        (real.join("link/app"), "folder_in_workspace"),
        (real.join("code/app/src"), "folder_in_workspace"),
        (real.join("code/other/../app/src"), "folder_in_workspace"),
        (real.join("code"), "folder_contains_workspace"),
        (real.clone(), "folder_contains_workspace"),
        // Where worktrees go in a development build, and all around it.
        (data_dir.join("workspaces"), "folder_reserved"),
        (data_dir.join("workspaces/x"), "folder_reserved"),
        (data_dir.clone(), "folder_reserved"),
        (data_dir.join("run"), "folder_reserved"),
        (around_data.to_owned(), "folder_reserved"),
        (home.path().to_owned(), "folder_reserved"),
        ("/".into(), "folder_reserved"),
        ("code".into(), "folder_not_absolute"),
        ("~/code".into(), "folder_not_absolute"),
        ("".into(), "folder_not_absolute"),
    ] {
        let params = folder_params(&channel, "Bad", &path);
        let (code, message) = app.refusal("project.create", params);
        assert_eq!(code, why, "{path:?}");
        let path = path.to_str().expect("text");
        assert!(path.len() < 2 || !message.contains(path), "{message}");
    }
    assert_eq!(counts(&mut app), before);

    // A folder in the home directory is what most projects are.
    let mine = home.path().join("mine");
    fs::create_dir(&mine).expect("create");
    app.folder(&channel, "Mine", &mine);

    // A closed project still has its folder, and so has one whose folder is
    // gone for now. A purged one has not.
    app.value("project.close", json!({"id": project["id"]}));
    fs::rename(real.join("code/app"), real.join("away")).expect("rename");
    for path in ["code", "code/app"] {
        let params = folder_params(&channel, "Bad", &real.join(path));
        let code = app.code("project.create", params);
        assert!(["folder_contains_workspace", "folder_not_found"].contains(&&*code));
    }
    fs::rename(real.join("away"), real.join("code/app")).expect("rename");
    let again = folder_params(&channel, "Again", &real.join("code/app"));
    let code = app.code("project.create", again.clone());
    assert_eq!(code, "folder_in_workspace");
    app.value("project.purge", json!({"id": project["id"]}));
    app.value("project.create", again);
    assert_eq!(app.call("test.rebuild", json!({})), true);
}

/// Clients that ask for the same folder at the same moment, for one inside it
/// and for one around it. Exactly one gets what it wants.
#[test]
fn workspace_dirs_race() {
    let engine = start();
    let mut clients: Vec<_> = (0..4).map(|_| Follower::enter(&engine)).collect();
    let channel = clients[0].channel(&[]);
    let (_dir, real) = folders();
    for round in 0..40 {
        let base = real.join(round.to_string());
        fs::create_dir_all(base.join("a/b")).expect("create");
        let together = Barrier::new(clients.len());
        let wanted = ["a", "a", "a/b", ""].map(|path| base.join(path));
        let mut codes: Vec<_> = thread::scope(|scope| {
            let running: Vec<_> = clients
                .iter_mut()
                .zip(&wanted)
                .map(|(client, path)| {
                    let params = folder_params(&channel, "Race", path);
                    let together = &together;
                    scope.spawn(move || {
                        together.wait();
                        let answer = client.ask("project.create", params);
                        answer["error"]["code"].as_str().map(str::to_owned)
                    })
                })
                .collect();
            let done = running.into_iter().map(|it| it.join().expect("no panic"));
            done.collect()
        });
        codes.sort();
        assert_eq!(codes[0], None, "round {round}: {codes:?}");
        for code in &codes[1..] {
            let code = code.as_deref().expect("only one gets it");
            assert!(
                ["folder_in_workspace", "folder_contains_workspace"].contains(&code),
                "{code}"
            );
        }
    }
}

const WORKSPACES_EACH: &str = "SELECT count(*), sum(n = 1), sum(kind = 'folder') FROM (
  SELECT count(w.id) AS n, max(w.kind) AS kind FROM project AS p
    LEFT JOIN workspace AS w ON w.project_id = p.id GROUP BY p.id)";

fn worktree(channel: &str, name: &str, repository: &str) -> Value {
    json!({
        "channel_id": channel, "name": name,
        "workspace": {"kind": "worktree", "repository_id": repository, "setup": "skip"},
    })
}

#[test]
fn project_one_workspace() {
    let engine = start();
    let mut app = Follower::enter(&engine);
    let channel = app.channel(&[]);
    let (_dir, real) = folders();
    for name in ["a", "b", "c"] {
        let folder = real.join(name);
        fs::create_dir(&folder).expect("create");
        let project = app.folder(&channel, name, &folder);
        assert_eq!(project["workspace"]["kind"], "folder");
    }
    assert_eq!(app.query(WORKSPACES_EACH), [["3", "3", "3"]]);

    // A worktree that cannot be made, because its repository is nowhere.
    let repository = app.call("test.seed", json!({"texts": {}}));
    let before = (counts(&mut app), app.call("project.list", json!({})));
    let params = worktree(&channel, "tree", repository.as_str().expect("an id"));
    let code = app.code("project.create", params);
    assert_eq!(code, "repository_missing");
    let after = (counts(&mut app), app.call("project.list", json!({})));
    assert_eq!(after, before);

    // A workspace is said in full or not at all.
    for workspace in [
        Value::Null,
        json!({}),
        json!({"kind": "folder"}),
        json!({"kind": "cloud", "path": real}),
    ] {
        let mut params = folder_params(&channel, "Bad", &real);
        params["workspace"] = workspace;
        assert_eq!(app.code("project.create", params), "bad_params");
    }
}

/// The way that whoever makes worktrees will go.
#[test]
fn project_worktree_provisioner() {
    let (_dir, real) = folders();
    let root = real.join("worktrees");
    let engine = start_with(temp_dir(), |command| {
        command.env(WORKTREES, &root);
    });
    let mut app = Follower::enter(&engine);
    let channel = app.channel(&[]);
    let repository = app.call("test.seed", json!({"texts": {}}));
    let repository = repository.as_str().expect("an id");

    let project = app.value("project.create", worktree(&channel, "tree", repository));
    let path = root.join("tree");
    assert!(path.is_dir());
    let workspace = &project["workspace"];
    assert_eq!(workspace["kind"], "worktree");
    assert_eq!(workspace["state"], "ready");
    assert_eq!(workspace["path"], json!({"text": path}));
    assert_eq!(workspace["branch"], json!({"text": "goober/tree"}));
    assert_eq!(workspace["repository_id"], repository);

    // One that cannot be made leaves nothing: no row, no text, no claim.
    let before = counts(&mut app);
    let canary = Canary::new();
    let mut taken = worktree(&channel, &canary.0, repository);
    taken["workspace"]["branch"] = json!("taken");
    assert_eq!(app.code("project.create", taken), "branch_exists");
    let mut gone = worktree(&channel, &canary.0, repository);
    gone["workspace"]["base_ref"] = json!("gone");
    assert_eq!(app.code("project.create", gone), "base_ref_gone");
    let twice = worktree(&channel, "tree", repository);
    assert_eq!(app.code("project.create", twice), "folder_in_workspace");
    assert_eq!(counts(&mut app), before);
    assert_eq!(files_with(&engine.data_dir(), &[&canary]), [""; 0]);

    // Folder projects stay out of the place for worktrees.
    fs::create_dir(root.join("stray")).expect("create");
    let mut refused = |path: &Path| app.code("project.create", folder_params(&channel, "x", path));
    assert_eq!(refused(&root.join("stray")), "folder_in_workspaces_root");
    assert_eq!(refused(&root), "folder_contains_workspaces_root");
    assert_eq!(refused(&real), "folder_contains_workspaces_root");

    assert_eq!(app.query(WORKSPACES_EACH), [["1", "1", "0"]]);
    let id = id(&project);
    app.value("project.close", json!({"id": id}));
    let purged = app.value("project.purge", json!({"id": id}));
    assert_eq!(purged["finished"], true);
    let purged = app.value("project.get", json!({"id": id}));
    assert_eq!(purged["workspace"]["branch"], "purged");
    assert_eq!(purged["workspace"]["state"], "forgotten");
    assert!(path.is_dir(), "Goober deletes no files");
    assert_eq!(app.call("test.rebuild", json!({})), true);
}
