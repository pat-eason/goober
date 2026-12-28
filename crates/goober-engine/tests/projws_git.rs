//! What a repository can make git do, and what it cannot: run programs, use
//! the network, write somewhere, or keep Goober waiting.

mod common;
mod delivery;
mod projws;
mod workspace;

use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::Path;

use projws::{Scene, commit, differences, git, path, repository, snapshot, state, write};
use serde_json::{Value, json};
use workspace::{App, id};

fn script(path: &Path, text: &str) {
    write(path, &format!("#!/bin/sh\n{text}\n"));
    fs::set_permissions(path, fs::Permissions::from_mode(0o755)).expect("chmod");
}

/// The engine was started with variables that point at another repository.
#[test]
fn git_env_clean() {
    let mut scene = Scene::with(|command, real| {
        let other = repository(&real.join("other"));
        command
            .env("GIT_DIR", other.join(".git"))
            .env("GIT_WORK_TREE", &other)
            .env("GIT_INDEX_FILE", other.join(".git/index"))
            .env("GIT_TRACE", real.join("trace"))
            .env("GIT_TRACE2_EVENT", real.join("trace2"))
            .env("GIT_CONFIG_COUNT", "1")
            .env("GIT_CONFIG_KEY_0", "core.hooksPath")
            .env("GIT_CONFIG_VALUE_0", real.join("hooks"));
    });
    let other = scene.real.join("other");
    let before = snapshot(&other);
    script(
        &scene.real.join("hooks/post-checkout"),
        &format!("touch {}/marker", scene.real.display()),
    );
    let (main, repository) = scene.repository("shop");
    write(&main.join(".env"), "x");
    let index = fs::read(main.join(".git/index")).expect("reads");
    scene.set_setup(&repository, None, &[".env"]);
    let refs = scene.app.call("repository.refs", json!({"id": repository}));
    assert_eq!(refs["names"], json!(["refs/heads/main"]));
    assert_eq!(refs["suggested"], "refs/heads/main");
    let made = scene.project(&repository, "one", json!({}));
    assert_eq!(state(&made), "ready");
    assert!(git(&main, &["branch", "--list"]).contains("goober/one"));
    assert_eq!(fs::read(main.join(".git/index")).expect("reads"), index);
    assert_eq!(differences(&other, &before), [""; 0]);
    for trace in ["trace", "trace2", "marker"] {
        assert!(!scene.real.join(trace).exists(), "{trace}");
    }
}

/// A clone without its files fetches each one when it is needed, with a command
/// that the repository names.
#[test]
fn git_env_clean_partial_clone() {
    let mut scene = Scene::new();
    let main = repository(&scene.real.join("server"));
    git(&main, &["config", "uploadpack.allowFilter", "true"]);
    let partial = scene.real.join("partial");
    let address = format!("file://{}", main.display());
    let clone = [
        "clone",
        "-q",
        "--filter=blob:none",
        "--no-checkout",
        &address,
        partial.to_str().expect("text"),
    ];
    git(&main, &clone);
    let marker = scene.real.join("marker");
    let touch = format!("touch {}; false", marker.display());
    for (name, value) in [
        ("core.sshCommand", touch.as_str()),
        ("core.gitProxy", &touch),
        ("core.askPass", &touch),
        ("credential.helper", &format!("!{touch}")),
        // The repository itself allows what is not allowed otherwise.
        ("protocol.allow", "always"),
        ("protocol.ext.allow", "always"),
    ] {
        git(&partial, &["config", name, value]);
    }
    for address in [
        "ssh://nowhere.invalid/x".to_owned(),
        format!("ext::sh -c '{touch}'"),
        "git://nowhere.invalid/x".to_owned(),
    ] {
        git(&partial, &["config", "remote.origin.url", &address]);
        let before = snapshot(&partial);
        let repository = scene.app.query("SELECT id FROM repository LIMIT 1");
        let repository = match repository.into_iter().flatten().next() {
            Some(repository) => repository,
            None => scene.add(&partial),
        };
        let code = scene.refused(&repository, "one", json!({}));
        assert_eq!(code, "repository_incomplete", "{address}");
        assert!(!marker.exists(), "{address}");
        assert_eq!(differences(&partial, &before), [""; 0]);
    }

    // With everything there it is as good as any other.
    git(&partial, &["config", "remote.origin.url", &address]);
    for name in ["core.sshCommand", "credential.helper"] {
        git(&partial, &["config", "--unset", name]);
    }
    git(&partial, &["checkout", "-q", "main"]);
    let repository = scene.app.query("SELECT id FROM repository")[0][0].clone();
    let made = scene.project(&repository, "one", json!({}));
    assert_eq!(state(&made), "ready");
    assert!(!marker.exists());
}

/// The second way out of the network, on its own: no protocol is allowed, not
/// even for a git that does not know `GIT_NO_LAZY_FETCH`.
#[test]
fn no_protocol_is_allowed() {
    let (_dir, real) = workspace::folders();
    let main = repository(&real.join("shop"));
    let address = main.to_str().expect("text");
    let ask = |allowed: Option<&str>| {
        let mut command = std::process::Command::new("/usr/bin/git");
        command
            .env_clear()
            .env("HOME", "/var/empty")
            .args(["-c", "protocol.allow=always", "ls-remote", address])
            .stderr(std::process::Stdio::null());
        if let Some(allowed) = allowed {
            command.env("GIT_ALLOW_PROTOCOL", allowed);
        }
        command.output().expect("runs git").status.success()
    };
    assert!(ask(None) && ask(Some("file")));
    assert!(!ask(Some("")));
}

/// Newer versions of git run hooks that are defined in the settings.
#[test]
fn git_env_clean_config_hooks() {
    let mut scene = Scene::new();
    let (main, repository) = scene.repository("shop");
    let marker = scene.real.join("marker");
    let touch = format!("touch {}", marker.display());
    let before = snapshot(&main.join(".git/refs"));
    git(&main, &["config", "hook.odd one.command", &touch]);
    git(&main, &["config", "hook.odd one.event", "post-checkout"]);
    let code = scene.refused(&repository, "one", json!({}));
    assert_eq!(code, "repository_has_config_hooks");
    // Also when they are in another file, or in the user's own settings.
    git(&main, &["config", "--unset", "hook.odd one.command"]);
    git(&main, &["config", "--unset", "hook.odd one.event"]);
    let more = scene.real.join("more");
    let hook = format!("[Hook \"x\"]\n\tCommand = {touch}\n");
    write(&more, &hook);
    git(
        &main,
        &["config", "include.path", more.to_str().expect("text")],
    );
    let code = scene.refused(&repository, "one", json!({}));
    assert_eq!(code, "repository_has_config_hooks");
    git(&main, &["config", "--unset", "include.path"]);
    write(&scene.home.path().join(".gitconfig"), &hook);
    let code = scene.refused(&repository, "one", json!({}));
    assert_eq!(code, "repository_has_config_hooks");
    assert_eq!(differences(&main.join(".git/refs"), &before), [""; 0]);

    write(&scene.home.path().join(".gitconfig"), "");
    let made = scene.project(&repository, "one", json!({}));
    assert_eq!(state(&made), "ready");
    assert!(!marker.exists());
}

#[test]
fn git_hooks_off() {
    let mut scene = Scene::new();
    let (main, repository) = scene.repository("shop");
    let marker = |name: &str| scene.real.join(format!("marker-{name}"));
    let hooks = [
        "post-checkout",
        "post-merge",
        "post-index-change",
        "reference-transaction",
        "pre-commit",
        "fsmonitor-watchman",
    ];
    for place in [main.join(".git/hooks"), scene.real.join("more-hooks")] {
        for hook in hooks {
            let touch = format!("touch {}", marker(hook).display());
            script(&place.join(hook), &touch);
        }
    }
    let monitor = main.join(".git/hooks/fsmonitor-watchman");
    git(
        &main,
        &["config", "core.fsmonitor", monitor.to_str().expect("text")],
    );
    // The test itself just ran one of them.
    for hook in hooks {
        let _ = fs::remove_file(marker(hook));
    }
    let made = scene.project(&repository, "one", json!({}));
    assert_eq!(state(&made), "ready");
    // Settings that name another place for hooks, in the repository and among
    // those that only its worktrees have.
    let more = scene.real.join("more-hooks");
    let config = fs::read_to_string(main.join(".git/config")).expect("reads");
    let with = format!("{config}[core]\n\thooksPath = {}\n", more.display());
    write(&main.join(".git/config"), &with);
    let made = scene.project(&repository, "two", json!({}));
    assert_eq!(state(&made), "ready");
    for hook in hooks {
        let marker = scene.real.join(format!("marker-{hook}"));
        assert!(!marker.exists(), "{hook}");
    }
}

/// The one thing that a repository can make git run here, because its files
/// would be wrong without it. It gets as little as possible.
#[test]
fn a_filter_gets_a_clean_environment() {
    let mut scene = Scene::with(|command, _| {
        command
            .env("SOME_SECRET_TOKEN", "canary")
            .env("SOMETHING_ELSE", "canary");
    });
    let (main, repository) = scene.repository("shop");
    let seen = scene.real.join("seen");
    // Names only. The values are nobody's business.
    let filter = format!("env | cut -d= -f1 | sort >{}; cat", seen.display());
    git(&main, &["config", "filter.odd.smudge", &filter]);
    write(&main.join(".gitattributes"), "main.txt filter=odd\n");
    commit(&main, "a filter");
    let made = scene.project(&repository, "one", json!({}));
    assert_eq!(state(&made), "ready");
    let seen = fs::read_to_string(&seen).expect("it ran");
    assert!(seen.contains("HOME\n") && seen.contains("PATH\n"), "{seen}");
    for name in ["SOME", "GOOBER", "SSH_AUTH_SOCK"] {
        assert!(!seen.contains(name), "{name}");
    }
}

/// Names in a commit that the drive takes for `.git`, though git is told by the
/// repository not to mind.
#[test]
fn a_commit_cannot_write_into_git() {
    let mut scene = Scene::new();
    let (main, repository) = scene.repository("shop");
    git(&main, &["config", "core.protectHFS", "false"]);
    git(&main, &["config", "core.protectNTFS", "false"]);
    let blob = git(&main, &["hash-object", "-w", "src/main.txt"]);
    let entry = format!("100644,{blob},.g\u{200c}it/hooks-file");
    git(&main, &["update-index", "--add", "--cacheinfo", &entry]);
    git(&main, &["commit", "-q", "-m", "odd"]);
    git(&main, &["reset", "-q", "--hard", "HEAD~1"]);
    let odd = git(&main, &["rev-parse", "ORIG_HEAD"]);
    let code = scene.refused(&repository, "one", json!({"base_ref": odd}));
    assert_eq!(code, "worktree_not_made");
    assert!(!scene.root().join("shop/one").exists());
}

/// Pipes where git expects files. It waits for somebody to write, until its
/// time is up. Nobody else waits with it.
#[test]
fn a_slow_repository_is_alone_with_it() {
    let mut scene = Scene::new();
    let (slow, slow_id) = scene.repository("slow");
    let (_, quick_id) = scene.repository("quick");
    let times = json!({"look_ms": 600_000, "repository_ms": 300});
    scene.app.call("test.limits", times);
    let pipe = scene.real.join("pipe");
    nix::unistd::mkfifo(&pipe, nix::sys::stat::Mode::S_IRWXU).expect("a pipe");
    let plain = fs::read_to_string(slow.join(".git/config")).expect("reads");
    let waits = format!("{plain}[include]\n\tpath = {}\n", pipe.display());
    write(&slow.join(".git/config"), &waits);

    let params = scene.params(&slow_id, "one", json!({}));
    let waiting = scene.app.send("project.create", params.clone());
    // Everybody else goes on, with another repository and with the rest.
    let made = scene.project(&quick_id, "one", json!({}));
    assert_eq!(state(&made), "ready");
    scene.app.value("profile.get", json!({}));
    // Who wants the same repository is told.
    assert_eq!(scene.app.code("project.create", params), "repository_busy");
    assert!(!slow.join(".git/worktrees").exists());

    // It was waiting all the time, and goes on once somebody writes.
    write(&slow.join(".git/config"), &plain);
    drop(fs::File::options().write(true).open(&pipe).expect("opens"));
    let answer = scene.app.answer(waiting);
    assert_eq!(answer["result"]["value"]["workspace"]["state"], "ready");

    // When nobody does, it is told so after a while.
    write(&slow.join(".git/config"), &waits);
    scene.app.call("test.limits", json!({"look_ms": 1_000}));
    let code = scene.refused(&slow_id, "two", json!({}));
    assert_eq!(code, "git_timed_out");
    assert!(!scene.root().join("slow/two").exists());
}

/// A filter that never ends. Git is stopped, and takes away what it has made.
#[test]
fn a_checkout_that_takes_too_long() {
    let mut scene = Scene::new();
    let (main, repository) = scene.repository("shop");
    let filter = format!("echo $$ >{}; sleep 600", scene.real.join("pid").display());
    git(&main, &["config", "filter.odd.smudge", &filter]);
    write(&main.join(".gitattributes"), "main.txt filter=odd\n");
    commit(&main, "a filter");
    scene.app.call("test.limits", json!({"work_ms": 2_000}));
    let code = scene.refused(&repository, "one", json!({}));
    assert_eq!(code, "git_timed_out");
    assert!(!scene.root().join("shop/one").exists());
    assert_eq!(git(&main, &["branch", "--list", "goober/*"]), "");
    assert!(!git(&main, &["worktree", "list"]).contains("shop/one"));
    // A slow machine may not have got to the filter in that time.
    if let Ok(pid) = fs::read_to_string(scene.real.join("pid")) {
        let pid = nix::unistd::Pid::from_raw(pid.trim().parse().expect("a pid"));
        common::wait_for("the filter to end", || {
            nix::sys::signal::kill(pid, None).is_err().then_some(())
        });
    }
}

#[test]
fn a_repository_with_more_than_goober_reads() {
    let mut scene = Scene::new();
    let (main, repository) = scene.repository("shop");
    let first = git(&main, &["rev-parse", "HEAD"]);
    let mut packed = String::from("# pack-refs with: peeled fully-peeled sorted \n");
    for number in 0..1_200 {
        packed.push_str(&format!("{first} refs/heads/b{number:05}\n"));
    }
    write(&main.join(".git/packed-refs"), &packed);
    let refs = scene.app.call("repository.refs", json!({"id": repository}));
    assert_eq!(refs["truncated"], true);
    assert_eq!(refs["names"].as_array().map(Vec::len), Some(1_000));
    // Those that are not in the list can be used.
    let made = scene.project(&repository, "one", json!({"base_ref": "b01199"}));
    assert_eq!(state(&made), "ready");

    scene.app.call("test.limits", json!({"output": 2_000}));
    let code = scene.app.code("repository.refs", json!({"id": repository}));
    assert_eq!(code, "repository_too_large");
}

/// Names that are not text, or that show something else than they are.
#[test]
fn odd_names() {
    let mut scene = Scene::new();
    let (main, repository) = scene.repository("shop");
    let commit = git(&main, &["rev-parse", "HEAD"]);
    let mut packed = b"# pack-refs with: peeled fully-peeled sorted \n".to_vec();
    packed.extend(format!("{commit} refs/heads/a\u{202e}b\n").bytes());
    packed.extend(format!("{commit} refs/heads/z").bytes());
    packed.extend(b"\xff\xfe\n");
    fs::write(main.join(".git/packed-refs"), packed).expect("write");
    let refs = scene.app.call("repository.refs", json!({"id": repository}));
    let expected = json!(["refs/heads/a\u{202e}b", "refs/heads/main"]);
    assert_eq!(refs["names"], expected);
    let made = scene.project(&repository, "one", json!({}));
    assert_eq!(state(&made), "ready");

    // A folder with a line break in its name.
    let odd = projws::repository(&scene.real.join("new\nline"));
    let code = scene.app.code("repository.add", json!({"main_path": odd}));
    assert_eq!(code, "folder_characters");
    // One that hides something is shown under a plain name.
    let odd = projws::repository(&scene.real.join("a\u{202e}b"));
    let added = scene.app.value("repository.add", json!({"main_path": odd}));
    assert_eq!(added["repository"]["name"], json!({"text": "a-b"}));
    let repository = id(&added["repository"]);
    let made = scene.project(&repository, "one", json!({}));
    assert!(path(&made).ends_with("a-b/one"));
}

#[test]
fn refs_to_choose_from() {
    let mut scene = Scene::new();
    let (main, repository) = scene.repository("shop");
    let commit = git(&main, &["rev-parse", "HEAD"]);
    git(&main, &["tag", "v1"]);
    git(
        &main,
        &["update-ref", "refs/remotes/origin/develop", &commit],
    );
    let head = [
        "symbolic-ref",
        "refs/remotes/origin/HEAD",
        "refs/remotes/origin/develop",
    ];
    git(&main, &head);
    let refs = scene.app.call("repository.refs", json!({"id": repository}));
    let names = [
        "refs/heads/main",
        "refs/remotes/origin/develop",
        "refs/tags/v1",
    ];
    let expected = json!({
        "names": names, "truncated": false, "current": "refs/heads/main",
        "suggested": "refs/remotes/origin/develop", "remotes": [], "hosts": [],
        "fetched_at": null,
        "checked_out": [{"name": "refs/heads/main", "path": main}],
    });
    assert_eq!(refs, expected);
    git(&main, &["checkout", "-q", "--detach"]);
    git(
        &main,
        &["symbolic-ref", "--delete", "refs/remotes/origin/HEAD"],
    );
    let refs = scene.app.call("repository.refs", json!({"id": repository}));
    assert_eq!(
        (&refs["current"], &refs["suggested"]),
        (&Value::Null, &Value::Null)
    );
}
