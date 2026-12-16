//! Copying ignored files into a new worktree. The unit tests in
//! `goober-worktree` swap directories for links in the middle of it.

mod common;
mod delivery;
mod projws;
mod workspace;

use std::fs;
use std::os::unix::fs::{MetadataExt, PermissionsExt, symlink};

use projws::{Scene, commit, files_with, git, path, snapshot, state, write};
use serde_json::{Value, json};
use workspace::{App, Canary};

#[test]
fn copy_path_guard() {
    let mut scene = Scene::new();
    let outside = scene.real.join("outside");
    write(&outside.join("secret.env"), "outside");
    write(&outside.join(".env"), "outside");
    let (main, repository) = scene.repository("shop");
    let binary: Vec<u8> = (0..=255).cycle().take(100_000).collect();
    fs::write(main.join(".env"), &binary).expect("write");
    fs::set_permissions(main.join(".env"), fs::Permissions::from_mode(0o666)).expect("chmod");
    write(&main.join("app/read-only.secret"), "x");
    let read_only = fs::Permissions::from_mode(0o444);
    fs::set_permissions(main.join("app/read-only.secret"), read_only).expect("chmod");
    write(&main.join("node_modules/a/index.js"), "x");
    symlink(&outside, main.join("node_modules/link")).expect("link");
    symlink(main.join(".env"), main.join("alias.secret")).expect("link");
    nix::unistd::mkfifo(&main.join("pipe.secret"), nix::sys::stat::Mode::S_IRWXU).expect("a pipe");
    write(&main.join("untracked.txt"), "x");
    // Git stores this one although it ignores its name.
    write(&main.join("kept.secret"), "x");
    git(&main, &["add", "-f", "kept.secret"]);
    git(&main, &["commit", "-q", "-m", "kept"]);

    let bad = [
        ("../outside/secret.env", "copy_path_outside"),
        ("app/../../outside/.env", "copy_path_outside"),
        ("/etc/hosts", "copy_path_outside"),
        (
            outside.join(".env").to_str().expect("text"),
            "copy_path_outside",
        ),
        (".git/config", "copy_path_outside"),
        (".GIT/config", "copy_path_outside"),
        ("", "copy_path_outside"),
        ("node_modules/link/.env", "copy_symlink"),
        ("alias.secret", "copy_symlink"),
        ("node_modules", "copy_not_regular"),
        ("pipe.secret", "copy_not_regular"),
        ("*.env", "copy_not_regular"),
        ("src/main.txt", "copy_not_ignored"),
        ("untracked.txt", "copy_not_ignored"),
        ("kept.secret", "copy_not_ignored"),
        (".git", "copy_path_outside"),
        ("gone.secret", "copy_not_found"),
    ]
    .map(|(file, why)| (file.to_owned(), why));
    let good = [".env", "app/read-only.secret", "node_modules/a/index.js"];
    let before = snapshot(&main);
    for (file, why) in &bad {
        let params = json!({"id": repository, "copy_files": [".env", file]});
        let (code, message) = scene.app.refusal("repository.set_setup", params);
        assert_eq!(&code, why, "{file}");
        assert!(message.contains("number 2"), "{message}");
        // The sentence itself has `.git` in it.
        assert!(file.len() < 5 || !message.contains(file), "{message}");
    }
    let files: Vec<_> = bad.iter().map(|it| it.0.as_str()).chain(good).collect();
    let params = json!({"id": repository, "copy_files": files});
    let checked = scene.app.call("repository.check_copy_files", params);
    let codes: Vec<_> = bad.iter().map(|it| json!(it.1)).collect();
    let codes = [codes, vec![Value::Null; good.len()]].concat();
    assert_eq!(checked["codes"], json!(codes));
    let stored = scene.app.value("repository.get", json!({"id": repository}));
    assert_eq!(stored["copy_files"], json!([]));

    for (files, why) in [
        (vec![".env".to_owned(), ".env".to_owned()], "copy_twice"),
        (
            (0..51).map(|it| format!("{it}.secret")).collect(),
            "copy_too_many",
        ),
    ] {
        let params = json!({"id": repository, "copy_files": files});
        assert_eq!(scene.app.code("repository.set_setup", params), why);
    }

    scene.set_setup(&repository, None, &good);
    let made = scene.project(&repository, "one", json!({"setup": "skip"}));
    assert_eq!(state(&made), "ready");
    let tree = path(&made);
    for file in good {
        let (copy, original) = (tree.join(file), main.join(file));
        assert_eq!(
            fs::read(&copy).expect("copied"),
            fs::read(&original).expect("reads")
        );
        let mode = |path| fs::metadata(path).expect("is there").mode() & 0o7777;
        assert_eq!(mode(&copy) & !0o600, 0, "{file}");
        assert_ne!(
            fs::metadata(&copy).expect("is there").ino(),
            fs::metadata(&original).expect("is there").ino()
        );
    }
    let read_only = fs::metadata(tree.join("app/read-only.secret")).expect("is there");
    assert_eq!(read_only.mode() & 0o777, 0o400);
    assert_eq!(git(&tree, &["status", "--porcelain"]), "");
    let count = "SELECT json_extract(payload, '$.data.copied') FROM events
                 WHERE kind = 'workspace.ready'";
    assert_eq!(scene.app.query(count), [["3"]]);
    assert_eq!(
        projws::differences(&main, &before)
            .iter()
            .filter(|it| !it.starts_with(".git"))
            .count(),
        0
    );

    // It is looked at again each time. Nothing is copied when one is wrong.
    fs::remove_file(main.join("app/read-only.secret")).expect("remove");
    symlink(outside.join(".env"), main.join("app/read-only.secret")).expect("link");
    let made = scene.project(&repository, "two", json!({}));
    assert_eq!(state(&made), "setup_failed");
    let failure = scene.failure(&made);
    assert_eq!(
        (&failure["code"], &failure["file"]),
        (&json!("copy_symlink"), &json!(2))
    );
    assert!(!path(&made).join(".env").exists());
}

#[test]
fn copy_destination_guard() {
    let mut scene = Scene::new();
    let (main, repository) = scene.repository("shop");
    let outside = scene.real.join("outside");
    fs::create_dir(&outside).expect("create");
    // Branches that differ from the main checkout: one without the rule, one
    // with a link in place of a folder, also with another case, one with a file
    // there, and one that stores the file itself.
    let branch = |name: &str, change: &dyn Fn()| {
        git(&main, &["checkout", "-q", "-b", name, "main"]);
        change();
        commit(&main, name);
        git(&main, &["checkout", "-q", "main"]);
    };
    branch("no-rule", &|| {
        write(&main.join(".gitignore"), "node_modules/\n")
    });
    branch("link", &|| {
        symlink(&outside, main.join("config")).expect("link");
    });
    branch("file", &|| write(&main.join("config"), "x"));
    branch("stored", &|| {
        write(&main.join("config/.env"), "theirs");
        git(&main, &["add", "-f", "config/.env"]);
    });
    write(&main.join("config/.env"), "SECRET=1");
    scene.set_setup(&repository, Some("touch ran"), &["config/.env"]);

    for (base, why) in [
        ("no-rule", "copy_not_ignored_in_workspace"),
        ("link", "copy_symlink"),
        ("file", "copy_not_regular"),
        ("stored", "copy_not_ignored_in_workspace"),
    ] {
        let made = scene.project(&repository, base, json!({"base_ref": base}));
        assert_eq!(state(&made), "setup_failed", "{base}");
        let failure = scene.failure(&made);
        assert_eq!(failure["code"], why, "{base}");
        assert_eq!(failure["file"], 1);
        let tree = path(&made);
        assert_eq!(git(&tree, &["status", "--porcelain"]), "", "{base}");
        assert!(!tree.join("ran").exists(), "the command did not run");
        let found = fs::read_to_string(tree.join("config/.env")).unwrap_or_default();
        assert!(!found.contains("SECRET"), "{base}");
    }
    assert_eq!(fs::read_dir(&outside).expect("lists").count(), 0);

    // The user puts the rule in, and a file. It is not replaced.
    let projects = scene.app.call("project.list", json!({}));
    let first = projects["items"][0].clone();
    let tree = path(&first);
    write(&tree.join(".gitignore"), ".env\nran\n");
    write(&tree.join("config/.env"), "mine");
    let retry = json!({"id": first["workspace"]["id"], "setup": "run"});
    scene.app.call("workspace.setup_retry", retry);
    let done = scene.settled(&workspace::id(&first));
    assert_eq!(state(&done), "ready");
    assert_eq!(
        fs::read_to_string(tree.join("config/.env")).expect("reads"),
        "mine"
    );
    assert!(tree.join("ran").exists());
    // Nothing is left of the copying beside the worktrees.
    let around = fs::read_dir(tree.parent().expect("a parent")).expect("lists");
    assert_eq!(around.count(), 4);
}

#[test]
fn copy_not_logged() {
    let mut scene = Scene::with(|command, _| {
        command.env("GOOBER_LOG", "trace");
    });
    let (contents, name, output) = (Canary::new(), Canary::new(), Canary::new());
    let (main, repository) = scene.repository("shop");
    let file = format!("{}.secret", name.0);
    write(&main.join(&file), &contents.0);
    scene.set_setup(&repository, Some("echo done"), &[&file]);
    let made = scene.project(&repository, "one", json!({}));
    assert_eq!(state(&made), "ready");
    assert_eq!(
        fs::read_to_string(path(&made).join(&file)).expect("copied"),
        contents.0
    );
    // And when it does not work.
    let checkout = ["checkout", "-q", "-b", "no-rule"];
    git(&main, &checkout);
    write(&main.join(".gitignore"), "");
    git(&main, &["add", ".gitignore"]);
    git(&main, &["commit", "-q", "-m", "no rule"]);
    git(&main, &["checkout", "-q", "main"]);
    let failed = scene.project(&repository, "two", json!({"base_ref": "no-rule"}));
    assert_eq!(
        scene.failure(&failed)["code"],
        "copy_not_ignored_in_workspace"
    );
    let params = json!({"id": repository, "copy_files": [format!("{}.txt", name.0)]});
    let (_, message) = scene.app.refusal("repository.set_setup", params);
    assert!(!name.is_in(message.as_bytes()));

    // The name is in the list, so it is in the database and nowhere else.
    let everywhere = files_with(&scene.engine, &[&contents]);
    assert_eq!(everywhere, [""; 0]);
    let elsewhere = files_with(&scene.engine, &[&name]);
    assert!(
        elsewhere.iter().all(|it| it.contains("goober.db")),
        "{elsewhere:?}"
    );
    for event in scene.app.query("SELECT kind || payload FROM events") {
        for canary in [&contents, &name] {
            assert!(!canary.is_in(event[0].as_bytes()), "{event:?}");
        }
    }
    let log = scene.log(&made)["text"].to_string();
    assert!(log.contains("done") && !name.is_in(log.as_bytes()));

    // What a command prints is in the log of the setup only.
    let command = format!("echo {}", output.0.to_uppercase());
    let command = format!("{command} | tr A-Z a-z");
    scene.set_setup(&repository, Some(&command), &[]);
    let made = scene.project(&repository, "three", json!({}));
    let log = scene.log(&made)["text"].to_string();
    assert!(output.is_in(log.as_bytes()), "{log}");
    let found = files_with(&scene.engine, &[&output]);
    let allowed = |it: &&String| it.contains("goober.db") || it.contains(".log: ");
    assert_eq!(
        found.iter().filter(|it| !allowed(it)).count(),
        0,
        "{found:?}"
    );
    assert!(!output.is_in(scene.engine.log().as_bytes()));
}

/// Files that are too large, one alone and all together.
#[test]
fn copy_limits() {
    let mut scene = Scene::new();
    let (main, repository) = scene.repository("shop");
    let sized = |name: &str, megabytes: u64| {
        let file = fs::File::create(main.join(name)).expect("create");
        file.set_len(megabytes * 1024 * 1024).expect("grows");
    };
    sized("large.secret", 11);
    let params = json!({"id": repository, "copy_files": ["large.secret"]});
    assert_eq!(
        scene.app.code("repository.set_setup", params),
        "copy_too_large"
    );
    let names: Vec<_> = (0..6).map(|it| format!("{it}.secret")).collect();
    for name in &names {
        sized(name, 9);
    }
    let names: Vec<_> = names.iter().map(String::as_str).collect();
    scene.set_setup(&repository, None, &names);
    let made = scene.project(&repository, "one", json!({}));
    let failure = scene.failure(&made);
    assert_eq!(
        (&failure["code"], &failure["file"]),
        (&json!("copy_too_large"), &Value::Null)
    );
    assert!(!path(&made).join("0.secret").exists());
}
