//! Making worktrees: what is made, what is refused, and that nothing else
//! changes.

mod common;
mod delivery;
mod projws;
mod workspace;

use std::fs;
use std::os::unix::fs::{MetadataExt, symlink};
use std::path::Path;
use std::sync::Barrier;
use std::thread;

use delivery::Follower;
use projws::{Scene, commit, differences, git, path, repository, snapshot, state, try_git, write};
use serde_json::{Value, json};
use workspace::{App, Canary, folder_params, id};

/// What a worktree on `goober/<name>` adds to the directory of git.
fn is_expected(changed: &str, names: &[&str]) -> bool {
    changed == ".git/worktrees"
        || changed == ".git/refs/heads/goober"
        || changed == ".git/logs/refs/heads/goober"
        || names.iter().any(|name| {
            let record = format!(".git/worktrees/{name}");
            changed == record
                || changed.starts_with(&format!("{record}/"))
                || changed == format!(".git/refs/heads/goober/{name}")
                || changed == format!(".git/logs/refs/heads/goober/{name}")
        })
}

#[test]
fn projws_main_untouched() {
    let mut scene = Scene::new();
    let main = repository(&scene.real.join("shop"));
    // As after a clone, with a branch that another one follows.
    let upstream = scene.real.join("upstream");
    git(
        &main,
        &[
            "clone",
            "-q",
            "--bare",
            ".",
            upstream.to_str().expect("text"),
        ],
    );
    git(
        &main,
        &["remote", "add", "origin", upstream.to_str().expect("text")],
    );
    git(&main, &["fetch", "-q", "origin"]);
    git(&main, &["config", "branch.autoSetupMerge", "always"]);
    git(&main, &["config", "worktree.useRelativePaths", "true"]);
    // Work that nobody has committed, and an index that is out of date.
    write(&main.join("src/main.txt"), "edited\n");
    write(&main.join("staged.txt"), "staged\n");
    git(&main, &["add", "staged.txt"]);
    write(&main.join("untracked.txt"), "x");
    write(&main.join(".env"), "SECRET=1");
    filetime_back(&main.join(".gitignore"));
    let repository = scene.add(&main);
    scene.set_setup(&repository, Some("echo ready > made.txt"), &[".env"]);

    let seen = |main: &Path| {
        ["status --porcelain", "rev-parse HEAD", "symbolic-ref HEAD"].map(|question| {
            let question: Vec<_> = question.split(' ').collect();
            git(main, &question)
        })
    };
    let (before, said) = (snapshot(&main), seen(&main));
    let unchanged = |names: &[&str]| {
        for changed in differences(&main, &before) {
            assert!(is_expected(&changed, names), "{changed} has changed");
        }
        assert_eq!(seen(&main), said);
    };

    let base = json!({"base_ref": "origin/main"});
    let made = scene.project(&repository, "one", base.clone());
    assert_eq!(state(&made), "ready");
    assert_eq!(
        fs::read(path(&made).join(".env")).expect("copied"),
        b"SECRET=1"
    );
    assert!(path(&made).join("made.txt").exists());
    unchanged(&["one"]);

    scene.set_setup(&repository, Some("echo no > made.txt; exit 3"), &[".env"]);
    let failed = scene.project(&repository, "two", base.clone());
    assert_eq!(state(&failed), "setup_failed");
    unchanged(&["one", "two"]);

    scene.set_setup(&repository, Some("sleep 60"), &[".env"]);
    let params = scene.params(&repository, "three", base);
    let running = scene.app.value("project.create", params);
    let cancel = json!({"id": running["workspace"]["id"]});
    scene.app.call("workspace.setup_cancel", cancel);
    assert_eq!(state(&scene.settled(&id(&running))), "setup_failed");
    unchanged(&["one", "two", "three"]);

    // Looking at it changes nothing either.
    scene.app.call("repository.refs", json!({"id": repository}));
    scene.app.call("workspace.check", json!({}));
    unchanged(&["one", "two", "three"]);
    git(&main, &["fsck"]);
}

/// Give a file another time, so that git would want to write down the new one
/// the next time it compares it with its index.
fn filetime_back(path: &Path) {
    let long_ago = std::time::SystemTime::UNIX_EPOCH + std::time::Duration::from_secs(1_000_000);
    let file = fs::File::options().write(true).open(path).expect("opens");
    file.set_modified(long_ago).expect("sets the time");
}

#[test]
fn base_ref_resolved() {
    let mut scene = Scene::new();
    let (main, repository) = scene.repository("shop");
    let first = git(&main, &["rev-parse", "HEAD"]);
    git(&main, &["branch", "develop"]);
    git(&main, &["tag", "-a", "v1", "-m", "one"]);
    write(&main.join("second.txt"), "2");
    let second = commit(&main, "two");
    git(&main, &["update-ref", "refs/remotes/origin/main", &first]);
    // A tag with the name of a branch. The branch is what people mean.
    git(&main, &["tag", "main", &first]);
    let config = fs::read(main.join(".git/config")).expect("reads");

    let mut number = 0;
    for (base, full, commit) in [
        (Value::Null, "refs/heads/main", &second),
        (json!("main"), "refs/heads/main", &second),
        (json!("refs/tags/main"), "refs/tags/main", &first),
        (json!("develop"), "refs/heads/develop", &first),
        (json!("origin/main"), "refs/remotes/origin/main", &first),
        (json!("v1"), "refs/tags/v1", &first),
        (json!(first), first.as_str(), &first),
        (json!(first[..10]), &first[..10], &first),
    ] {
        number += 1;
        let made = scene.project(
            &repository,
            &format!("p{number}"),
            json!({"base_ref": base}),
        );
        let workspace = id(&made["workspace"]);
        let stored =
            format!("SELECT base_ref, base_commit FROM workspace WHERE id = '{workspace}'");
        assert_eq!(scene.app.query(&stored), [[full, commit]], "{base}");
        assert_eq!(&git(&path(&made), &["rev-parse", "HEAD"]), commit, "{base}");
    }
    // The branches follow nothing, and nothing was written down about them.
    assert_eq!(fs::read(main.join(".git/config")).expect("reads"), config);

    for (base, why) in [
        ("-x", "base_ref_invalid"),
        ("--upload-pack=touch marker", "base_ref_invalid"),
        ("main~1", "base_ref_invalid"),
        ("main^{tree}", "base_ref_invalid"),
        ("HEAD@{0}", "base_ref_invalid"),
        (":/two", "base_ref_invalid"),
        ("", "base_ref_invalid"),
        ("gone", "base_ref_not_found"),
        ("HEAD", "base_ref_not_found"),
        ("refs/heads/gone", "base_ref_not_found"),
        ("0123456789", "base_ref_not_found"),
    ] {
        let code = scene.refused(&repository, "no", json!({"base_ref": base}));
        assert_eq!(code, why, "{base}");
    }

    // Submodules count where the worktree starts, not where the checkout is.
    git(&main, &["checkout", "-q", "develop"]);
    write(
        &main.join(".gitmodules"),
        "[submodule \"x\"]\n\tpath = x\n\turl = ./x\n",
    );
    let with = commit(&main, "a submodule");
    git(&main, &["checkout", "-q", "main", "--"]);
    let code = scene.refused(&repository, "no", json!({"base_ref": with}));
    assert_eq!(code, "submodules_unsupported");
    git(&main, &["checkout", "-q", "develop"]);
    let made = scene.project(&repository, "fine", json!({"base_ref": "main"}));
    assert_eq!(state(&made), "ready");
}

#[test]
fn exists_errors() {
    let mut scene = Scene::new();
    let (main, repository) = scene.repository("shop");
    git(&main, &["branch", "goober/one"]);
    git(&main, &["branch", "goober/Two"]);
    git(&main, &["branch", "Mine/other"]);
    let root = scene.root();
    fs::create_dir_all(root.join("shop/three")).expect("create");
    write(&root.join("shop/three/mine.txt"), "mine");
    symlink(root.join("nowhere"), root.join("shop/four")).expect("link");
    let (before, places) = (snapshot(&main), snapshot(&root));
    let counts = "SELECT (SELECT count(*) FROM project), (SELECT count(*) FROM content)";
    let rows = scene.app.query(counts);

    for (name, more, why) in [
        ("one", json!({}), "branch_exists"),
        ("x", json!({"branch": "main"}), "branch_exists"),
        // On this drive it is the same file.
        ("two", json!({}), "branch_exists"),
        ("x", json!({"branch": "goober"}), "branch_blocked"),
        ("x", json!({"branch": "goober/one/more"}), "branch_blocked"),
        ("x", json!({"branch": "mine/x"}), "branch_blocked"),
        ("x", json!({"branch": "-x"}), "branch_invalid"),
        ("x", json!({"branch": "a..b"}), "branch_invalid"),
        ("x", json!({"branch": ""}), "branch_invalid"),
        ("x", json!({"branch": "a\u{202e}b"}), "name_characters"),
        ("three", json!({}), "path_exists"),
        ("four", json!({}), "path_exists"),
    ] {
        assert_eq!(
            scene.refused(&repository, name, more.clone()),
            why,
            "{name} {more}"
        );
    }
    assert_eq!(differences(&main, &before), [""; 0]);
    assert_eq!(differences(&root, &places), [""; 0]);
    assert_eq!(scene.app.query(counts), rows);

    // Git has a record of one that is gone for now.
    let made = scene.project(&repository, "five", json!({}));
    let away = scene.real.join("away");
    fs::rename(path(&made), &away).expect("rename");
    let more = json!({"branch": "other"});
    assert_eq!(
        scene.refused(&repository, "five", more.clone()),
        "path_exists"
    );
    for method in ["project.close", "project.purge"] {
        scene.app.value(method, json!({"id": made["id"]}));
    }
    assert_eq!(scene.refused(&repository, "five", more), "path_exists");
    assert!(away.join(".gitignore").exists());
}

#[test]
fn submodules_detached() {
    let mut scene = Scene::new();
    let (main, repository) = scene.repository("shop");
    let commit_id = git(&main, &["rev-parse", "HEAD"]);
    git(&main, &["tag", "v1"]);
    git(&main, &["checkout", "-q", "--detach"]);
    assert_eq!(
        scene.refused(&repository, "a", json!({})),
        "base_ref_detached"
    );
    for (name, base) in [("b", "main"), ("c", "v1"), ("d", commit_id.as_str())] {
        let made = scene.project(&repository, name, json!({"base_ref": base}));
        assert_eq!(state(&made), "ready", "{base}");
    }
    // Said once for the repository, it is said.
    let base = json!({"id": repository, "default_base_ref": "main"});
    let updated = scene.app.value("repository.update", base);
    let stored = json!({"text": "refs/heads/main"});
    assert_eq!(updated["repository"]["default_base_ref"], stored);
    assert_eq!(state(&scene.project(&repository, "a", json!({}))), "ready");

    git(&main, &["checkout", "-q", "main"]);
    write(&main.join(".gitmodules"), "");
    commit(&main, "a submodule");
    assert_eq!(
        scene.refused(&repository, "e", json!({})),
        "submodules_unsupported"
    );

    // What is no checkout.
    let plain = scene.real.join("plain");
    fs::create_dir(&plain).expect("create");
    let bare = scene.real.join("bare");
    git(
        &main,
        &["clone", "-q", "--bare", ".", bare.to_str().expect("text")],
    );
    for path in [&plain, &bare, &main.join(".git"), &main.join("src")] {
        let code = scene.app.code("repository.add", json!({"main_path": path}));
        assert_eq!(code, "not_a_work_tree", "{path:?}");
    }
    // Before the first commit there is nothing to start from.
    let empty = scene.real.join("empty");
    fs::create_dir(&empty).expect("create");
    git(&empty, &["init", "-q", "-b", "main"]);
    let empty = scene.add(&empty);
    assert_eq!(scene.refused(&empty, "f", json!({})), "base_ref_not_found");
}

/// Ask for projects at the same moment. Returns the codes of the answers.
fn at_once(scene: &Scene, all: &[Value]) -> Vec<Option<String>> {
    let together = Barrier::new(all.len());
    thread::scope(|scope| {
        let running: Vec<_> = all
            .iter()
            .map(|params| {
                let (engine, together) = (&scene.engine, &together);
                scope.spawn(move || {
                    let mut app = Follower::enter(engine);
                    together.wait();
                    let answer = app.ask("project.create", params.clone());
                    answer["error"]["code"].as_str().map(str::to_owned)
                })
            })
            .collect();
        let done = running.into_iter().map(|it| it.join().expect("no panic"));
        done.collect()
    })
}

#[test]
fn concurrent_create() {
    let mut scene = Scene::new();
    let (main, repository) = scene.repository("shop");
    for round in 0..5 {
        let (a, b) = (format!("a{round}"), format!("b{round}"));
        let both = [&a, &b].map(|name| scene.params(&repository, name, json!({})));
        assert_eq!(at_once(&scene, &both), [None, None]);
        let same = scene.params(&repository, &format!("same{round}"), json!({}));
        let mut codes = at_once(&scene, &[same.clone(), same.clone(), same]);
        codes.sort();
        assert_eq!(codes[0], None, "{codes:?}");
        for code in &codes[1..] {
            let code = code.as_deref().expect("only one gets it");
            assert!(["branch_exists", "path_exists"].contains(&code), "{code}");
        }
        let listed = git(&main, &["worktree", "list", "--porcelain"]);
        for name in [&a, &b] {
            let path = scene.root().join("shop").join(name);
            assert!(listed.contains(&format!("worktree {}\n", path.display())));
            assert!(listed.contains(&format!("branch refs/heads/goober/{name}")));
        }
    }
    assert_eq!(scene.app.query("SELECT count(*) FROM workspace"), [["15"]]);
    git(&main, &["fsck"]);
}

#[test]
fn projws_names() {
    let mut scene = Scene::new();
    let (main, repository) = scene.repository("My Shop");
    let root = scene.root();
    for name in ["..", ".", "-x", "a--b", "\u{2014}"] {
        let code = scene.refused(&repository, name, json!({}));
        assert_eq!(code, "workspace_name_invalid", "{name}");
        let params = json!({"id": repository, "name": name});
        let code = scene.app.code("repository.update", params);
        assert_eq!(code, "workspace_name_invalid", "{name}");
    }
    assert_eq!(scene.refused(&repository, "", json!({})), "name_empty");
    assert!(!root.exists(), "nothing was made");

    let mut folders = Vec::new();
    for (name, folder) in [
        ("x.lock", "x-lock"),
        ("../../../etc", "etc"),
        ("Fix the Caf\u{e9}", "fix-the-cafe"),
        ("..a", "a"),
        ("/", ""),
    ] {
        if folder.is_empty() {
            let code = scene.refused(&repository, name, json!({}));
            assert_eq!(code, "workspace_name_invalid");
            continue;
        }
        let made = scene.project(&repository, name, json!({}));
        assert_eq!(made["name"], json!({"text": name}));
        assert_eq!(path(&made), root.join("my-shop").join(folder));
        let real = path(&made).canonicalize().expect("exists");
        assert_eq!(real.parent(), Some(root.join("my-shop").as_path()));
        assert_eq!(
            made["workspace"]["branch"],
            json!({"text": format!("goober/{folder}")})
        );
        folders.push(real);
    }
    // Letters that a plain name cannot have still give a folder of their own.
    for name in ["\u{30d7}\u{30ed}", "\u{30af}\u{30c8}"] {
        let made = scene.project(&repository, name, json!({}));
        let folder = path(&made);
        let folder = folder.file_name().expect("a name").to_str().expect("text");
        assert!(folder.starts_with("project-"), "{folder}");
        folders.push(path(&made));
    }
    folders.sort();
    folders.dedup();
    assert_eq!(folders.len(), 6);

    // A link where the folder of the repository should be.
    let outside = scene.real.join("outside");
    fs::create_dir(&outside).expect("create");
    symlink(&outside, root.join("linked")).expect("link");
    let rename = json!({"id": repository, "name": "Linked"});
    scene.app.value("repository.update", rename);
    let code = scene.refused(&repository, "y", json!({}));
    assert_eq!(code, "workspace_root_changed");
    assert_eq!(fs::read_dir(&outside).expect("lists").count(), 0);
    assert!(!git(&main, &["branch", "--list"]).contains("goober/y"));
}

#[test]
fn projws_two_projects() {
    let mut scene = Scene::new();
    let (main, repository) = scene.repository("shop");
    let one = scene.project(&repository, "one", json!({}));
    let two = scene.project(&repository, "two", json!({"branch": "feature/two"}));
    assert_ne!(path(&one), path(&two));
    assert_eq!(
        git(&path(&one), &["branch", "--show-current"]),
        "goober/one"
    );
    assert_eq!(
        git(&path(&two), &["branch", "--show-current"]),
        "feature/two"
    );
    write(&path(&one).join("src/main.txt"), "mine\n");
    assert_eq!(git(&path(&two), &["status", "--porcelain"]), "");
    for project in [&one, &two] {
        let mode = fs::metadata(path(project)).expect("is there").mode();
        assert_eq!(mode & 0o777, 0o700);
    }

    // Two repositories whose folders have the same name.
    let other = projws::repository(&scene.real.join("other/shop"));
    let other = scene.add(&other);
    assert_eq!(scene.refused(&other, "one", json!({})), "path_exists");
    scene.project(&other, "three", json!({}));

    // Folder projects stay out of all that.
    let root = scene.root();
    let channel = scene.channel.clone();
    for folder in [
        root.clone(),
        root.join("shop"),
        path(&one),
        path(&one).join("src"),
    ] {
        let params = folder_params(&channel, "x", &folder);
        let code = scene.app.code("project.create", params);
        assert!(
            ["folder_reserved", "folder_in_workspace"].contains(&&*code),
            "{code} for {folder:?}"
        );
    }
    // One that uses the main checkout itself is the user's own affair.
    let params = folder_params(&channel, "x", &main);
    scene.app.value("project.create", params);
}

/// A worktree never goes into the folder of a project or into a checkout.
#[test]
fn worktrees_stay_out_of_other_folders() {
    let mut scene = Scene::new();
    let data = scene.engine.data_dir().canonicalize().expect("exists");
    // A development build makes them only in its data directory, so this is
    // where the repository has to be for the test.
    let inside = data.join("trees/shop");
    let main = repository(&inside);
    let repository = scene.add(&main);
    for root in ["trees", "trees/shop", "trees/shop/deep"] {
        let set = json!({"path": data.join(root)});
        scene.app.call("workspace.set_root", set);
        let code = scene.refused(&repository, "one", json!({}));
        // Beside the checkout there would be a folder with its name, which is
        // the checkout.
        let expected = ["workspace_root_in_repository", "path_exists"];
        assert!(expected.contains(&&*code), "{code} for {root}");
    }
    assert_eq!(git(&main, &["status", "--porcelain"]), "");
    assert_eq!(git(&main, &["branch", "--list", "goober/*"]), "");
}

#[test]
fn events_ids_only() {
    let mut scene = Scene::with(|command, _| {
        command.env("GOOBER_LOG", "trace");
    });
    let all: Vec<_> = (0..6).map(|_| Canary::new()).collect();
    let [folder, name, project, branch, base, renamed] = &all[..] else {
        panic!("six");
    };
    let main = repository(&scene.real.join(&folder.0));
    git(&main, &["branch", &base.0]);
    let add = json!({"main_path": main, "name": name.0, "default_base_ref": base.0});
    let added = scene.app.value("repository.add", add);
    let repository = id(&added["repository"]);
    let update = json!({"id": repository, "name": renamed.0, "default_base_ref": ""});
    scene.app.value("repository.update", update);
    let more = json!({"branch": branch.0, "base_ref": base.0});
    let made = scene.project(&repository, &project.0, more);
    assert_eq!(state(&made), "ready");
    scene.refused(&repository, &project.0, json!({}));

    let events = scene
        .app
        .query("SELECT kind, entity_id, payload FROM events");
    for event in &events {
        for canary in &all {
            assert!(!canary.is_in(event.join(" ").as_bytes()), "{event:?}");
        }
    }
    let created = events.iter().find(|it| it[0] == "workspace.created");
    let created: Value = serde_json::from_str(&created.expect("there is one")[2]).expect("JSON");
    let commit = git(&main, &["rev-parse", "HEAD"]);
    assert_eq!(created["data"]["base_commit"], json!(commit));
    assert_eq!(created["data"]["created_by_goober"], true);
    assert_eq!(created["data"]["project_id"], made["id"]);
    let kinds: Vec<_> = events.iter().map(|it| it[0].as_str()).collect();
    for kind in ["repository.added", "repository.updated", "workspace.ready"] {
        assert!(kinds.contains(&kind), "{kind}: {kinds:?}");
    }
    let log = scene.engine.log();
    assert!(log.contains("DEBUG"));
    for canary in &all {
        assert!(!canary.is_in(log.as_bytes()), "{log}");
    }
    assert_eq!(scene.app.call("test.rebuild", json!({})), true);
}

/// A checkout that breaks off, for example because of a filter or because the
/// disk is full. Git removes its part, and Goober the branch and the rows.
#[test]
fn a_failed_checkout_leaves_nothing() {
    let mut scene = Scene::new();
    let (main, repository) = scene.repository("shop");
    write(&main.join(".gitattributes"), "*.txt filter=odd\n");
    commit(&main, "a filter");
    git(&main, &["config", "filter.odd.smudge", "exit 1"]);
    git(&main, &["config", "filter.odd.required", "true"]);
    let before = snapshot(&main);
    let counts = "SELECT (SELECT count(*) FROM project), (SELECT count(*) FROM workspace),
      (SELECT count(*) FROM content), (SELECT count(*) FROM path_claim)";
    let rows = scene.app.query(counts);
    let code = scene.refused(&repository, "one", json!({}));
    assert_eq!(code, "checkout_filter_failed");
    assert_eq!(scene.app.query(counts), rows);
    let changed = differences(&main, &before);
    let empty = [".git/logs/refs/heads", ".git/refs/heads", ".git/worktrees"];
    assert!(
        changed.iter().all(|it| empty.contains(&it.as_str())),
        "{changed:?}"
    );
    assert!(!scene.root().join("shop").exists());

    git(&main, &["config", "filter.odd.smudge", "cat"]);
    assert_eq!(
        state(&scene.project(&repository, "one", json!({}))),
        "ready"
    );
}

/// Somebody puts something into the folder while git fills it, and then the
/// checkout fails. Nobody can say whose it is, so it stays, and the project
/// says where.
#[test]
fn what_cannot_be_taken_back_stays() {
    let mut scene = Scene::new();
    let (main, repository) = scene.repository("shop");
    write(&main.join(".gitattributes"), "*.txt filter=odd\n");
    commit(&main, "a filter");
    // Ends git at once, so that it removes nothing.
    let deadly = "kill -KILL $(ps -o ppid= -p $PPID) $PPID";
    git(&main, &["config", "filter.odd.smudge", deadly]);
    git(&main, &["config", "filter.odd.required", "true"]);
    let made = scene.project(&repository, "one", json!({}));
    assert_eq!(state(&made), "setup_failed");
    assert_eq!(scene.failure(&made)["code"], "worktree_not_made");
    assert!(path(&made).join(".git").exists());
    assert!(git(&main, &["branch", "--list"]).contains("goober/one"));

    // Nothing is run in half a checkout.
    let retry = json!({"id": made["workspace"]["id"], "setup": "run"});
    let code = scene.app.code("workspace.setup_retry", retry);
    assert_eq!(code, "workspace_incomplete");
    // The user can let go of it, and the folder still stays.
    for method in ["project.close", "project.purge"] {
        scene.app.value(method, json!({"id": made["id"]}));
    }
    assert!(path(&made).join(".git").exists());
}

/// The folder that was added is no repository any more, and there is one above
/// it. Nothing is done to that one.
#[test]
fn another_repository_is_never_used_instead() {
    let mut scene = Scene::new();
    let outer = repository(&scene.real.join("outer"));
    let (inner, repository) = scene.repository("outer/inner");
    let outer_before = snapshot(&outer.join(".git"));
    fs::rename(inner.join(".git"), scene.real.join("away")).expect("rename");
    let code = scene.refused(&repository, "one", json!({}));
    assert_eq!(code, "not_a_work_tree");
    // Another one in the same place.
    git(&inner, &["init", "-q", "--separate-git-dir", "../../other"]);
    assert_eq!(
        scene.refused(&repository, "one", json!({})),
        "repository_changed"
    );
    // And a link to another one.
    let other = projws::repository(&scene.real.join("third"));
    fs::rename(&inner, scene.real.join("inner-away")).expect("rename");
    symlink(&other, &inner).expect("link");
    assert_eq!(
        scene.refused(&repository, "one", json!({})),
        "repository_missing"
    );
    assert_eq!(differences(&outer.join(".git"), &outer_before), [""; 0]);
    assert!(try_git(&other, &["rev-parse", "goober/one"]).is_err());
}
