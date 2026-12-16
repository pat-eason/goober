//! The list of repositories, and the folder that worktrees go into.

mod common;
mod delivery;
mod projws;
mod workspace;

use std::fs;
use std::os::unix::fs::symlink;

use projws::{Scene, files_with, git, path, repository, snapshot, state, write};
use serde_json::{Value, json};
use workspace::{App, Canary, folder_params, id};

#[test]
fn repository_unique() {
    let mut scene = Scene::new();
    let (main, repository_id) = scene.repository("shop");
    let linked = scene.real.join("linked");
    let add = [
        "worktree",
        "add",
        "-q",
        "-b",
        "other",
        linked.to_str().expect("text"),
    ];
    git(&main, &add);
    symlink(&main, scene.real.join("link")).expect("link");
    for again in [&main, &linked, &scene.real.join("link"), &main.join("")] {
        let code = scene
            .app
            .code("repository.add", json!({"main_path": again}));
        assert_eq!(code, "repository_exists", "{again:?}");
    }
    let made = scene.project(&repository_id, "one", json!({}));
    let code = scene
        .app
        .code("repository.add", json!({"main_path": path(&made)}));
    assert_eq!(code, "repository_exists", "a workspace of Goober's own");

    // A worktree stands for its repository, also when it comes first.
    let second = repository(&scene.real.join("second"));
    let linked = scene.real.join("second-linked");
    let add = [
        "worktree",
        "add",
        "-q",
        "-b",
        "other",
        linked.to_str().expect("text"),
    ];
    git(&second, &add);
    let added = scene
        .app
        .value("repository.add", json!({"main_path": linked}));
    assert_eq!(added["repository"]["main_path"], json!({"text": second}));
    assert_eq!(added["repository"]["name"], json!({"text": "second"}));
    let code = scene
        .app
        .code("repository.add", json!({"main_path": second}));
    assert_eq!(code, "repository_exists");

    // One without a main checkout is used from the worktree it was found by.
    let bare = scene.real.join("bare.git");
    git(
        &main,
        &["clone", "-q", "--bare", ".", bare.to_str().expect("text")],
    );
    let only = scene.real.join("only");
    git(
        &bare,
        &[
            "worktree",
            "add",
            "-q",
            only.to_str().expect("text"),
            "main",
        ],
    );
    let added = scene
        .app
        .value("repository.add", json!({"main_path": only}));
    assert_eq!(added["repository"]["main_path"], json!({"text": only}));
    let made = scene.project(&id(&added["repository"]), "two", json!({}));
    assert_eq!(state(&made), "ready");

    let listed = scene.app.call("repository.list", json!({}));
    assert_eq!(listed["items"].as_array().map(Vec::len), Some(3));
    assert_eq!(listed["items"][0]["id"], repository_id);
    assert_eq!(scene.app.call("test.rebuild", json!({})), true);
}

#[test]
fn repository_update() {
    let mut scene = Scene::new();
    let (main, repository) = scene.repository("shop");
    git(&main, &["branch", "develop"]);
    let seq = scene.app.call("repository.get", json!({"id": repository}))["seq"].clone();
    let same = json!({"id": repository, "name": " shop ", "default_base_ref": ""});
    let same = scene.app.call("repository.update", same);
    assert_eq!(same["seq"], seq, "nothing was written");
    let new = json!({"id": repository, "name": "Store", "default_base_ref": "develop"});
    let new = scene.app.value("repository.update", new);
    assert_eq!(new["repository"]["name"], json!({"text": "Store"}));
    for (field, bad, why) in [
        ("name", "", "name_empty"),
        ("name", "a\u{202e}", "name_characters"),
        ("default_base_ref", "gone", "base_ref_not_found"),
        ("default_base_ref", "-x", "base_ref_invalid"),
    ] {
        let mut params = json!({"id": repository});
        params[field] = json!(bad);
        assert_eq!(scene.app.code("repository.update", params), why);
    }
    for id in ["", "x", "01J00000000000000000000000"] {
        for method in ["get", "refs", "remove", "update", "set_setup"] {
            let code = scene
                .app
                .code(&format!("repository.{method}"), json!({"id": id}));
            assert_eq!(code, "repository_not_found", "{method}");
        }
        assert_eq!(scene.refused(id, "x", json!({})), "repository_not_found");
    }
    // The next workspace goes into a folder with the new name.
    let made = scene.project(&repository, "one", json!({}));
    assert_eq!(path(&made), scene.root().join("store/one"));
}

#[test]
fn setup_text_replaced_purged() {
    let mut scene = Scene::new();
    let (main, repository) = scene.repository("shop");
    let all: Vec<_> = (0..4).map(|_| Canary::new()).collect();
    let [command, second, file, kept] = &all[..] else {
        panic!("four");
    };
    for name in [file, kept] {
        write(&main.join(format!("{}.secret", name.0)), "x");
    }
    let set = |fields: Value| {
        let mut params = fields;
        params["id"] = json!(repository);
        params
    };
    let list = |name: &Canary| json!([format!("{}.secret", name.0)]);
    let both = set(json!({"setup_command": command.0, "copy_files": list(file)}));
    scene.app.value("repository.set_setup", both);
    assert!(!files_with(&scene.engine, &[command]).is_empty());
    assert!(!files_with(&scene.engine, &[file]).is_empty());

    // One is replaced, and the other stays.
    let saved = scene.app.value(
        "repository.set_setup",
        set(json!({"setup_command": second.0})),
    );
    assert_eq!(
        saved["old_text"],
        json!({"finished": true, "blocked_by": null})
    );
    assert_eq!(saved["details"]["copy_files"], list(file));
    assert_eq!(files_with(&scene.engine, &[command]), [""; 0]);
    let replaced = set(json!({"copy_files": list(kept)}));
    scene.app.value("repository.set_setup", replaced);
    assert_eq!(files_with(&scene.engine, &[command, file]), [""; 0]);
    // Cleared.
    let cleared = set(json!({"setup_command": " \n", "copy_files": []}));
    let cleared = scene.app.value("repository.set_setup", cleared);
    assert_eq!(cleared["details"]["setup_command"], Value::Null);
    assert_eq!(cleared["details"]["copy_files"], json!([]));
    assert_eq!(
        files_with(&scene.engine, &[command, second, file, kept]),
        [""; 0]
    );
    assert_eq!(scene.app.call("test.rebuild", json!({})), true);
}

#[test]
fn repository_remove_readd() {
    let mut scene = Scene::new();
    let all: Vec<_> = (0..4).map(|_| Canary::new()).collect();
    let [folder, name, command, branch] = &all[..] else {
        panic!("four");
    };
    let main = repository(&scene.real.join(&folder.0));
    git(&main, &["branch", &branch.0]);
    let before = snapshot(&main.join("src"));
    let add = json!({
        "main_path": main, "name": name.0, "default_base_ref": branch.0,
    });
    let added = scene.app.value("repository.add", add.clone());
    let first = id(&added["repository"]);
    scene.set_setup(&first, Some(&format!(": {}", command.0)), &[]);
    let made = scene.project(&first, "one", json!({}));
    let gone = scene.project(&first, "two", json!({}));

    let remove = json!({"id": first});
    let code = scene.app.code("repository.remove", remove.clone());
    assert_eq!(code, "repository_in_use");
    for project in [&made, &gone] {
        scene
            .app
            .value("project.close", json!({"id": project["id"]}));
    }
    // The branch of a workspace and its path have the names of the repository
    // in them, but those belong to the project.
    scene.app.value("project.purge", json!({"id": gone["id"]}));
    let removed = scene.app.value("repository.remove", remove.clone());
    assert_eq!(removed, json!({"finished": true, "blocked_by": null}));
    assert_eq!(
        scene.app.value("repository.remove", remove.clone()),
        removed
    );
    let texts = "SELECT count(*) FROM content WHERE id IN (
      SELECT value FROM repository AS r, json_each(json_array(r.git_common_dir_content_id,
        r.main_path_content_id, r.name_content_id, r.setup_content_id,
        r.default_base_ref_content_id)))";
    assert_eq!(scene.app.query(texts), [["0"]]);
    let columns = "SELECT git_common_dir, main_path, default_base_ref, removed_seq > 0
                   FROM repository";
    assert_eq!(scene.app.query(columns), [["null", "null", "null", "1"]]);
    let details = scene.app.value("repository.get", remove.clone());
    assert_eq!(details["repository"]["name"], "purged");
    assert_eq!(details["repository"]["removed"], true);
    assert_eq!(
        scene.refused(&first, "x", json!({})),
        "repository_not_found"
    );

    // The workspace that is left has its path and its files, and still says
    // where it came from.
    let left = scene.app.value("project.get", json!({"id": made["id"]}));
    assert_eq!(left["workspace"], made["workspace"]);
    assert!(path(&left).join("src/main.txt").exists());
    let again = scene.app.value("repository.add", add);
    assert_ne!(id(&again["repository"]), first);
    assert_eq!(projws::differences(&main.join("src"), &before), [""; 0]);

    // Without the other workspace and the new row nothing has the names.
    let second = json!({"id": again["repository"]["id"]});
    scene.app.value("repository.remove", second);
    scene.app.value("project.purge", json!({"id": made["id"]}));
    assert_eq!(
        files_with(&scene.engine, &[folder, name, command, branch]),
        [""; 0]
    );
    assert_eq!(scene.app.call("test.rebuild", json!({})), true);
}

/// The folder of a workspace is gone, and its repository was removed.
#[test]
fn repository_removed_and_files_gone() {
    let mut scene = Scene::new();
    let (_, repository) = scene.repository("shop");
    scene.set_setup(&repository, Some("exit 1"), &[]);
    let made = scene.project(&repository, "one", json!({}));
    scene.app.value("project.close", json!({"id": made["id"]}));
    scene
        .app
        .value("repository.remove", json!({"id": repository}));
    scene.app.value("project.reopen", json!({"id": made["id"]}));
    let retry = json!({"id": made["workspace"]["id"], "setup": "run"});
    // The files are there, and there is nothing to run any more.
    let code = scene.app.code("workspace.setup_retry", retry.clone());
    assert_eq!(code, "setup_not_defined");
    fs::rename(path(&made), scene.real.join("away")).expect("rename");
    let (code, message) = scene.app.refusal("workspace.setup_retry", retry);
    assert_eq!(code, "repository_removed");
    assert!(message.contains("create a new project"), "{message}");
}

#[test]
fn repository_remove_keeps_trashed_work() {
    let mut scene = Scene::new();
    let (_, repository) = scene.repository("shop");
    let made = scene.project(&repository, "one", json!({}));
    write(&path(&made).join("work.txt"), "a day of work");
    // As the service that moves a workspace to the Trash will do it.
    let trash = scene.real.join("trash");
    fs::create_dir(&trash).expect("create");
    fs::rename(path(&made), trash.join("one")).expect("rename");
    let become_trashed = json!({
        "workspace": made["workspace"]["id"], "state": "trashed", "trash": trash.join("one"),
    });
    scene.app.call("test.become", become_trashed);
    scene.app.value("project.close", json!({"id": made["id"]}));

    let content = "SELECT count(*) FROM content";
    let (before, texts) = (snapshot(&trash), scene.app.query(content));
    let remove = json!({"id": repository});
    let (code, message) = scene.app.refusal("repository.remove", remove.clone());
    assert_eq!(code, "repository_has_trashed_workspaces");
    for part in ["1 of its workspaces", "restore", "delete them for good"] {
        assert!(message.contains(part), "{message}");
    }
    assert_eq!(scene.app.query(content), texts);
    let removed = scene.app.query("SELECT removed_seq FROM repository");
    assert_eq!(removed, [["null"]]);
    assert_eq!(projws::differences(&trash, &before), [""; 0]);
    // It can be put back, with the work in it.
    fs::rename(trash.join("one"), path(&made)).expect("rename");
    assert_eq!(git(&path(&made), &["status", "--porcelain"]), "?? work.txt");
    fs::rename(path(&made), trash.join("one")).expect("rename");

    // The other way out.
    scene.app.value("project.purge", json!({"id": made["id"]}));
    scene.app.value("repository.remove", remove);
    assert!(trash.join("one/work.txt").exists());
}

#[test]
fn workspaces_root() {
    let mut scene = Scene::new();
    let (_, repository) = scene.repository("shop");
    let data = scene.engine.data_dir();
    let root = scene.app.call("workspace.root", json!({}));
    assert_eq!(
        root,
        json!({"path": data.join("workspaces"), "chosen": false})
    );

    for (path, why) in [
        (data.join("my trees"), "workspace_root_invalid"),
        ("trees".into(), "workspace_root_invalid"),
        ("/".into(), "workspace_root_invalid"),
        (data.join("../x"), "workspace_root_invalid"),
        (scene.real.join("trees"), "workspace_root_outside"),
        (
            goober_paths::live_workspaces_root(scene.home.path()),
            "workspace_root_outside",
        ),
        (scene.home.path().join("Goober"), "workspace_root_outside"),
    ] {
        let (code, message) = scene
            .app
            .refusal("workspace.set_root", json!({"path": path}));
        assert_eq!(code, why, "{path:?}");
        let path = path.to_str().expect("text");
        assert!(path.len() < 3 || !message.contains(path), "{message}");
    }
    let one = scene.project(&repository, "one", json!({}));
    assert_eq!(path(&one), scene.root().join("shop/one"));
    let canary = Canary::new();
    let chosen = data.join(&canary.0);
    let root = scene
        .app
        .call("workspace.set_root", json!({"path": chosen}));
    assert_eq!(root, json!({"path": chosen, "chosen": true}));
    let two = scene.project(&repository, "two", json!({}));
    let real = data.canonicalize().expect("exists");
    assert_eq!(path(&two), real.join(&canary.0).join("shop/two"));
    assert!(path(&one).exists(), "the others stay where they are");
    for event in scene
        .app
        .query("SELECT payload FROM events WHERE kind = 'setting.changed'")
    {
        assert!(!canary.is_in(event[0].as_bytes()), "{event:?}");
    }

    // It is still so for the next engine.
    let mut scene = scene.after_a_stop();
    let root = scene.app.call("workspace.root", json!({}));
    assert_eq!(root["chosen"], true);
    let third = scene.project(&repository, "three", json!({}));
    assert!(path(&third).starts_with(real.join(&canary.0)));
    let root = scene.app.call("workspace.set_root", json!({}));
    assert_eq!(root["chosen"], false);
    let third = scene.project(&repository, "four", json!({}));
    assert!(path(&third).starts_with(scene.root()));

    // It is a setting like the others, with its history, and only this method
    // changes it.
    let key = "workspaces_root";
    let got = scene.app.value("settings.get", json!({"keys": [key]}));
    assert_eq!(got, json!({key: null}));
    let set = json!({"key": key, "value": chosen});
    assert_eq!(scene.app.code("settings.set", set), "setting_user_only");
    let changes = "SELECT count(*) FROM setting_change WHERE key = 'workspaces_root'";
    assert_eq!(scene.app.query(changes), [["2"]]);
    let old = "SELECT count(*) FROM content WHERE kind = 'setting'";
    assert_eq!(scene.app.query(old), [["1"]]);
    scene.app.value("settings.purge", json!({"key": key}));
    assert_eq!(scene.app.query(old), [["0"]]);
    assert_eq!(scene.app.call("test.rebuild", json!({})), true);
}

/// A data directory with a space in its path has no place for worktrees. Folder
/// projects go on.
#[test]
fn no_place_for_worktrees() {
    let data = tempfile::Builder::new().prefix("a b-").tempdir_in("/tmp");
    let mut scene = Scene::with_data(data.expect("temporary directory"));
    let main = repository(&scene.real.join("shop"));
    let repository = scene.add(&main);
    assert_eq!(
        scene.refused(&repository, "one", json!({})),
        "workspace_root_invalid"
    );
    assert_eq!(
        scene.app.code("workspace.root", json!({})),
        "workspace_root_invalid"
    );
    let plain = scene.real.join("plain");
    fs::create_dir(&plain).expect("create");
    let params = folder_params(&scene.channel, "plain", &plain);
    scene.app.value("project.create", params);
    assert!(!scene.engine.data_dir().join("workspaces").exists());
}
