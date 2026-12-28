//! Running the user's setup command, and what becomes of it when it fails, is
//! cancelled, takes too long, or when the engine ends.

mod common;
mod delivery;
mod projws;
mod workspace;

use std::fs;
use std::os::unix::fs::MetadataExt;
use std::process::Command;
use std::time::Instant;

use common::{PATIENCE, wait_for};
use nix::sys::signal::kill;
use nix::unistd::Pid;
use projws::{Scene, git, path, state, write};
use serde_json::{Value, json};
use workspace::{App, id};

/// The processes of a group, by number.
fn group(pid: &str) -> Vec<String> {
    let listed = Command::new("/bin/ps")
        .args(["-o", "pid=", "-g", pid])
        .output();
    let listed = String::from_utf8(listed.expect("runs").stdout).expect("text");
    listed.split_whitespace().map(str::to_owned).collect()
}

/// Wait until a file in the workspace has a line, and return that.
fn line(project: &Value, file: &str) -> String {
    let file = path(project).join(file);
    wait_for("the command to get so far", || {
        let text = fs::read_to_string(&file).ok()?;
        text.ends_with('\n').then(|| text.trim().to_owned())
    })
}

impl Scene {
    fn start(&mut self, repository: &str, name: &str) -> Value {
        let params = self.params(repository, name, json!({}));
        self.app.value("project.create", params)
    }

    fn ask(&mut self, method: &str, project: &Value, more: Value) -> Value {
        let mut params = more;
        params["id"] = project["workspace"]["id"].clone();
        self.app.ask(method, params)
    }

    fn again(&mut self, project: &Value) -> Value {
        let retry = self.retry(project);
        self.app.ask("workspace.setup_retry", retry)
    }
}

#[test]
fn setup_runner() {
    let mut scene = Scene::new();
    let (main, repository) = scene.repository("shop");
    let command = "pwd; echo \"to $((1 + 1)) streams\"; echo error >&2; [[ -t 0 ]] || echo none";
    scene.set_setup(&repository, Some(command), &[]);
    let made = scene.project(&repository, "one", json!({}));
    assert_eq!(state(&made), "ready");
    let log = scene.log(&made);
    let expected = format!("{}\nto 2 streams\nerror\nnone\n", path(&made).display());
    assert_eq!(log["text"], expected);
    assert_eq!(log["failure"], Value::Null);
    assert_eq!(
        (&log["next"], &log["size"]),
        (&json!(expected.len()), &json!(expected.len()))
    );
    assert_eq!(log["state"], "ready");

    // Only when it is wanted.
    let skipped = scene.project(&repository, "two", json!({"setup": "skip"}));
    assert_eq!(state(&skipped), "ready");
    assert_eq!(scene.log(&skipped)["text"], "");

    // A failure keeps everything, and can be tried again with another command.
    scene.set_setup(&repository, Some("echo trying >work; exit 7"), &[]);
    let failed = scene.project(&repository, "three", json!({}));
    assert_eq!(state(&failed), "setup_failed");
    let failure = json!({"code": "setup_command_failed", "exit_code": 7, "file": null});
    assert_eq!(scene.failure(&failed), failure);
    assert_eq!(
        fs::read_to_string(path(&failed).join("work")).expect("kept"),
        "trying\n"
    );
    assert!(git(&main, &["branch", "--list"]).contains("goober/three"));
    scene.set_setup(&repository, Some("cat work; echo fixed"), &[]);
    let again = scene.again(&failed);
    assert_eq!(again["result"], json!({}), "{again}");
    let fixed = scene.settled(&id(&failed));
    assert_eq!(state(&fixed), "ready");
    let log = scene.log(&fixed);
    assert_eq!(
        (&log["text"], &log["failure"]),
        (&json!("trying\nfixed\n"), &Value::Null)
    );
    let again = scene.again(&fixed);
    assert_eq!(again["error"]["code"], "setup_not_failed");
    assert_eq!(scene.app.call("test.rebuild", json!({})), true);
}

/// Whoever reads that it failed can try again at once, also in the moment in
/// which the engine is still putting it away.
#[test]
fn setup_retry_at_once() {
    let mut scene = Scene::new();
    let (_, repository) = scene.repository("shop");
    scene.set_setup(&repository, Some("exit 7"), &[]);
    let project = scene.project(&repository, "one", json!({}));
    let get = json!({"id": project["id"]});
    // Asked for before, so that nothing comes between the state and the retry.
    let retry = scene.retry(&project);
    for round in 0..100 {
        // Without a rest between two looks, or the moment is always over.
        let started = Instant::now();
        while state(&scene.app.value("project.get", get.clone())) != "setup_failed" {
            assert!(started.elapsed() < PATIENCE, "{round}: it never ends");
        }
        let again = scene.app.ask("workspace.setup_retry", retry.clone());
        assert_eq!(again["result"], json!({}), "{round}: {again}");
    }
}

#[test]
fn setup_cancelled() {
    let mut scene = Scene::new();
    let (main, repository) = scene.repository("shop");
    // A family: a child that ignores what can be ignored, and one after the
    // other in the shell, which must not go on with the next.
    let command = "echo $$ >pid; sh -c 'trap \"\" HUP INT TERM; echo $$ >child; \
                   while :; do sleep 0.1; done' & sleep 600; echo next >next; wait";
    scene.set_setup(&repository, Some(command), &[]);
    let running = scene.start(&repository, "one");
    assert_eq!(state(&running), "setup_running");
    let (shell, child) = (line(&running, "pid"), line(&running, "child"));
    assert!(group(&shell).len() >= 3, "{:?}", group(&shell));
    let again = scene.again(&running);
    assert_eq!(again["error"]["code"], "setup_running");

    let cancelled = scene.ask("workspace.setup_cancel", &running, json!({}));
    assert_eq!(cancelled["result"], json!({}));
    // It is over when the answer comes.
    let now = scene.app.value("project.get", json!({"id": running["id"]}));
    assert_eq!(state(&now), "setup_failed");
    assert_eq!(scene.failure(&now)["code"], "setup_cancelled");
    // All of them were killed by then, and the system takes a moment to remove them.
    wait_for("the group to be gone", || {
        group(&shell).is_empty().then_some(())
    });
    let child = Pid::from_raw(child.parse().expect("a pid"));
    wait_for("the child to be gone", || {
        kill(child, None).is_err().then_some(())
    });
    assert!(!path(&now).join("next").exists());
    assert!(git(&main, &["branch", "--list"]).contains("goober/one"));
    // Once more does no harm.
    let cancelled = scene.ask("workspace.setup_cancel", &running, json!({}));
    assert_eq!(cancelled["result"], json!({}));
}

#[test]
fn setup_that_takes_too_long() {
    let mut scene = Scene::new();
    let (_, repository) = scene.repository("shop");
    scene.set_setup(&repository, Some("sleep 600"), &[]);
    // Thirty of these, unless the user says otherwise.
    scene
        .app
        .call("test.limits", json!({"setup_minute_ms": 20}));
    let made = scene.project(&repository, "one", json!({}));
    assert_eq!(scene.failure(&made)["code"], "setup_timed_out");

    let set = |minutes: i64| json!({"key": "workspaces.setup_minutes", "value": minutes});
    for wrong in [0, 1441] {
        let code = scene.app.code("settings.set", set(wrong));
        assert_eq!(code, "setting_out_of_range");
    }
    scene.app.value("settings.set", set(1440));
    scene.set_setup(&repository, Some("sleep 1; echo done"), &[]);
    let made = scene.project(&repository, "two", json!({}));
    assert_eq!(state(&made), "ready");
}

/// As when the app starts the engine from the Dock: without a `PATH`, a shell
/// or a user in the environment. The user's own files for the shell are read.
#[test]
fn setup_login_env() {
    let mut scene = Scene::with(|command, _| {
        let home = command.get_envs().find(|it| it.0 == "HOME");
        let home = home.and_then(|it| it.1).expect("a home").to_owned();
        write(
            &std::path::Path::new(&home).join(".zshrc"),
            "export FROM_RC=yes\n",
        );
        command
            .env_clear()
            .env("HOME", home)
            .env("SHELL", "/bin/zsh");
    });
    let (_, repository) = scene.repository("shop");
    let command = "command -v git && git --version >/dev/null && echo ok $FROM_RC";
    scene.set_setup(&repository, Some(command), &[]);
    let made = scene.project(&repository, "one", json!({}));
    let log = scene.log(&made);
    assert_eq!(state(&made), "ready", "{log}");
    // Nothing but what the command prints: no complaint about the terminal.
    assert_eq!(log["text"], "/usr/bin/git\nok yes\n");
}

/// Without `SHELL` it is the one of the account, whichever that is.
#[test]
fn setup_without_a_shell_in_the_environment() {
    let mut scene = Scene::with(|command, _| {
        let home = command.get_envs().find(|it| it.0 == "HOME");
        let home = home.and_then(|it| it.1).expect("a home").to_owned();
        command.env_clear().env("HOME", home);
    });
    let (_, repository) = scene.repository("shop");
    scene.set_setup(&repository, Some("echo ok"), &[]);
    let made = scene.project(&repository, "one", json!({}));
    assert_eq!(state(&made), "ready");
    let log = scene.log(&made)["text"].to_string();
    assert!(log.contains("ok"), "{log}");
}

/// What a repository brings along is never looked at for something to run.
#[test]
fn setup_command_origin() {
    let mut scene = Scene::new();
    let main = projws::repository(&scene.real.join("shop"));
    let marker = scene.real.join("marker");
    let touch = format!("touch {}", marker.display());
    let package = json!({"scripts": {
        "preinstall": touch, "postinstall": touch, "prepare": touch, "setup": touch,
    }});
    write(&main.join("package.json"), &package.to_string());
    write(&main.join("Makefile"), &format!("all:\n\t{touch}\n"));
    write(&main.join("orca.yaml"), &format!("setup:\n  - {touch}\n"));
    write(&main.join("setup.sh"), &format!("{touch}\n"));
    write(&main.join(".envrc"), &format!("{touch}\n"));
    projws::commit(&main, "things to run");
    let repository = scene.add(&main);
    let details = scene.app.value("repository.get", json!({"id": repository}));
    assert_eq!(details["setup_command"], Value::Null);
    assert_eq!(details["repository"]["has_setup"], false);
    let made = scene.project(&repository, "one", json!({}));
    assert_eq!(state(&made), "ready");
    assert!(!marker.exists());

    // Exactly the text that was typed, with everything a shell makes of it.
    let typed = "  printf '%s|' \"$0\" a\\ b 'c  d'; echo \"~ $HOME\" | wc -l\n\techo \"last\"  ";
    scene.set_setup(&repository, Some(typed), &[]);
    let details = scene.app.value("repository.get", json!({"id": repository}));
    assert_eq!(details["setup_command"], typed);
    let made = scene.project(&repository, "two", json!({}));
    let log = scene.log(&made)["text"].as_str().expect("text").to_owned();
    assert_eq!(log.split_whitespace().last(), Some("last"));
    assert!(log.contains("|a b|c  d|") && log.contains('1'), "{log}");
    assert!(!marker.exists());

    // Text that shows something else than it does.
    for hidden in [
        "echo \u{202e}x",
        "echo a\u{200b}b",
        "echo \r x",
        "echo \u{1b}[8m",
        "a\0b",
    ] {
        let params = json!({"id": repository, "setup_command": hidden});
        let code = scene.app.code("repository.set_setup", params);
        assert_eq!(code, "command_characters", "{hidden:?}");
    }
    let long = json!({"id": repository, "setup_command": "x".repeat(10_001)});
    assert_eq!(
        scene.app.code("repository.set_setup", long),
        "text_too_long"
    );
}

#[test]
fn setup_log_mode() {
    use std::os::unix::process::CommandExt;
    let mut scene = Scene::with(|command, _| {
        // As a user without any mask would start it.
        let program = command.get_program().to_owned();
        let envs: Vec<_> = command
            .get_envs()
            .map(|(name, value)| (name.to_owned(), value.map(ToOwned::to_owned)))
            .collect();
        *command = Command::new("/bin/sh");
        command
            .args(["-c", "umask 000; exec \"$0\" \"$@\""])
            .arg(program);
        for (name, value) in envs {
            match value {
                Some(value) => command.env(name, value),
                None => command.env_remove(name),
            };
        }
        command.process_group(0);
    });
    let (main, repository) = scene.repository("shop");
    write(&main.join(".env"), "x");
    let command = "umask; echo x >file; mkdir folder";
    scene.set_setup(&repository, Some(command), &[".env"]);
    let made = scene.project(&repository, "one", json!({}));
    assert_eq!(state(&made), "ready");
    let mode = |path: &std::path::Path| fs::metadata(path).expect("is there").mode() & 0o777;
    let logs = scene.engine.data_dir().join("logs/workspace-setup");
    assert_eq!(mode(&logs), 0o700);
    let log = logs.join(format!("{}.log", id(&made["workspace"])));
    assert_eq!(mode(&log), 0o600);
    let tree = path(&made);
    assert_eq!(mode(&tree), 0o700);
    assert_eq!(mode(tree.parent().expect("a parent")), 0o700);
    assert_eq!(mode(&tree.join(".env")), 0o600);
    // What the command makes is as open as the user wants it.
    assert_eq!(scene.log(&made)["text"], "000\n");
    assert_eq!(mode(&tree.join("file")), 0o666);
    assert_eq!(mode(&tree.join("folder")), 0o777);
}

/// A log has an end, and is read in parts.
#[test]
fn a_long_log() {
    let mut scene = Scene::new();
    let (_, repository) = scene.repository("shop");
    let command = "echo first; yes 0123456789 | head -c 3000000; echo last";
    scene.set_setup(&repository, Some(command), &[]);
    let made = scene.project(&repository, "one", json!({}));
    assert_eq!(state(&made), "ready");
    let (mut text, mut from) = (String::new(), 0);
    loop {
        let params = json!({"id": made["workspace"]["id"], "from": from});
        let part = scene.app.call("workspace.setup_log", params);
        text.push_str(part["text"].as_str().expect("text"));
        from = part["next"].as_u64().expect("a number");
        assert!(part["size"].as_u64() <= Some(1024 * 1024));
        if part["next"] == part["size"] {
            break;
        }
    }
    assert!(text.starts_with("first\n") && text.ends_with("last\n"));
    assert!(text.contains("bytes are left out here"));
}

/// The engine is asked to end while a setup runs, and ends it.
#[test]
fn the_engine_stops_its_setups() {
    let mut scene = Scene::new();
    let (_, repository) = scene.repository("shop");
    scene.set_setup(&repository, Some("echo $$ >pid; sleep 600"), &[]);
    let running = scene.start(&repository, "one");
    let shell = line(&running, "pid");
    let mut scene = scene.after_a_stop();
    assert_eq!(group(&shell), [""; 0]);
    let now = scene.settled(&id(&running));
    assert_eq!(state(&now), "setup_failed");
    assert_eq!(scene.failure(&now)["code"], "engine_stopped");
}

/// The engine is asked to end while git fills a worktree. Git is stopped and
/// takes away what it has made.
#[test]
fn the_engine_stops_git() {
    let mut scene = Scene::new();
    let (main, repository) = scene.repository("shop");
    let started = scene.real.join("started");
    let filter = format!("echo >{}; sleep 600", started.display());
    git(&main, &["config", "filter.odd.smudge", &filter]);
    write(&main.join(".gitattributes"), "main.txt filter=odd\n");
    projws::commit(&main, "a filter");
    scene.set_setup(&repository, Some("echo no >no"), &[]);
    let params = scene.params(&repository, "one", json!({}));
    scene.app.send("project.create", params);
    wait_for("the filter to run", || started.exists().then_some(()));
    let mut scene = scene.after_a_stop();
    let log = scene.engine.log();
    assert!(!scene.root().join("shop/one").exists(), "{log}");
    assert_eq!(git(&main, &["branch", "--list", "goober/*"]), "", "{log}");
    assert!(!git(&main, &["worktree", "list"]).contains("shop/one"));
    // The project is gone too, unless the engine had no time left to say so.
    let listed = scene.app.call("project.list", json!({}));
    for project in listed["items"].as_array().expect("a list") {
        assert_eq!(state(&scene.settled(&id(project))), "missing");
    }
}

/// Nobody works in a workspace that is not done yet.
#[test]
fn no_terminal_before_the_workspace_is_ready() {
    let mut scene = Scene::new();
    let (_, repository) = scene.repository("shop");
    scene.set_setup(&repository, Some("echo $$ >pid; sleep 600"), &[]);
    let running = scene.start(&repository, "one");
    line(&running, "pid");
    let spawn = |more: Value| {
        let mut params = json!({"argv": ["true"], "cols": 80, "rows": 24});
        for (field, value) in more.as_object().expect("an object") {
            params[field] = value.clone();
        }
        params
    };
    let in_project = spawn(json!({"project_id": running["id"]}));
    let in_folder = spawn(json!({"cwd": path(&running).join("src")}));
    for params in [&in_project, &in_folder] {
        let code = scene.app.code("terminal.spawn", params.clone());
        assert_eq!(code, "workspace_not_ready", "while the setup runs");
    }
    scene.ask("workspace.setup_cancel", &running, json!({}));
    for params in [&in_project, &in_folder] {
        let (code, message) = scene.app.refusal("terminal.spawn", params.clone());
        assert_eq!(code, "workspace_not_ready", "after it failed");
        // What the user can do about it.
        assert!(message.contains("go on without it"), "{message}");
    }
    // The way on without the setup.
    scene.ask("workspace.setup_retry", &running, json!({"setup": "skip"}));
    assert_eq!(state(&scene.settled(&id(&running))), "ready");
    for params in [in_project, in_folder] {
        scene.app.value("terminal.spawn", params);
    }
}

/// A purge of the project reaches the log, and ends what still writes to it.
#[test]
fn setup_log_deleted() {
    let mut scene = Scene::new();
    let (_, repository) = scene.repository("shop");
    scene.set_setup(
        &repository,
        Some("echo $$ >pid; echo canary; sleep 600"),
        &[],
    );
    let running = scene.start(&repository, "one");
    let shell = line(&running, "pid");
    let log = scene.engine.data_dir().join("logs/workspace-setup");
    let log = log.join(format!("{}.log", id(&running["workspace"])));
    let project = json!({"id": running["id"]});
    // Only a closed project is purged, and nothing is stopped for the question.
    assert_eq!(
        scene.app.code("project.purge", project.clone()),
        "project_open"
    );
    assert!(!group(&shell).is_empty() && log.exists());
    scene.app.value("project.close", project.clone());
    let purged = scene.app.value("project.purge", project.clone());
    assert_eq!(purged["finished"], true);
    assert_eq!(group(&shell), [""; 0]);
    assert!(!log.exists());
    let now = scene.app.value("project.get", project);
    assert_eq!(now["workspace"]["state"], "forgotten");
    let again = scene.again(&running);
    assert_eq!(again["error"]["code"], "project_closed");
    assert!(
        path(&running).join("pid").exists(),
        "no file of the workspace is deleted"
    );
}
