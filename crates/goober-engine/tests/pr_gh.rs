//! Finding `gh`, and what it gets, may take and may print. All of it with a
//! stand-in.

mod common;
mod delivery;
mod pr;
mod projws;
mod workspace;

use std::fs;
use std::os::unix::fs::{PermissionsExt, symlink};
use std::path::Path;
use std::time::Duration;

use common::wait_for;
use nix::sys::signal::{Signal, kill};
use nix::unistd::Pid;
use pr::{MINUTE, SECOND, STAND_IN, Stand, lines, make_program, text};
use projws::git;
use serde_json::json;
use workspace::App;

/// Whether a process that a stand-in has named has ended.
fn has_ended(pid: &str) -> bool {
    let pid = Pid::from_raw(pid.trim().parse().expect("a number"));
    kill(pid, None).is_err()
}

fn mode(path: &Path, mode: u32) {
    fs::set_permissions(path, fs::Permissions::from_mode(mode)).expect("sets the mode");
}

#[test]
fn gh_found_safely() {
    let mut stand = Stand::new();
    let home = stand.home();
    // Nothing is started before the user has turned it on, not even for its
    // version, and nothing either while nobody watches.
    assert_eq!(stand.status()["state"], json!("off"));
    let folder = json!({"folder_id": stand.folder, "checks_shown": true});
    assert_eq!(stand.app().code("pr.watch", folder), "pr_status_off");
    stand.turn(true);
    assert_eq!(stand.status()["state"], json!("not_read"));
    stand.pass(10 * MINUTE);
    assert_eq!(stand.status()["state"], json!("not_read"));
    assert_eq!(stand.watching(), json!(0));
    assert_eq!(stand.starts(), [""; 0]);

    // In one of the folders.
    stand.watch(false);
    stand.until_told();
    assert_eq!(stand.status()["state"], json!("read"));
    assert_eq!(stand.starts()[0], "--version");
    assert_eq!(stand.count("--version"), 1);
    stand.look();
    assert_eq!(stand.count("--version"), 1, "it is still the same one");

    // Others can change it, or the folder that it is in. It is another file
    // then, so it is looked at again.
    let bin = home.join("bin");
    for (path, open) in [
        (&stand.gh(), 0o777),
        (&bin, 0o777),
        (&bin, 0o775),
        (&home, 0o757),
    ] {
        mode(path, open);
        let starts = stand.starts().len();
        fs::copy(stand.gh(), bin.join("next")).expect("copies");
        fs::rename(bin.join("next"), stand.gh()).expect("renames");
        stand.look();
        let status = stand.status();
        assert_eq!(status["problem"]["code"], json!("gh_not_safe"), "{status}");
        let said = text(&status["problem"]["message"]);
        assert!(said.ends_with(" Install one of your own."), "{said}");
        assert_eq!(stand.starts().len(), starts, "it was not started");
        mode(path, 0o755);
    }

    // What it says about itself.
    for (version, code) in [
        ("gh version 2.49.9 (2024-05-13)\n", "gh_too_old"),
        ("gh version 1.14.0 (2021-08-04)\n", "gh_too_old"),
        ("gh version 2.50.0-pre.1\n", "gh_no_version"),
        ("version 3\n", "gh_no_version"),
        ("", "gh_no_version"),
    ] {
        stand.say_text("version.json", version);
        fs::copy(stand.gh(), bin.join("next")).expect("copies");
        fs::rename(bin.join("next"), stand.gh()).expect("renames");
        let lists = stand.lists();
        let status = stand.look();
        assert_eq!(status["problem"]["code"], json!(code), "{version}");
        assert_eq!(stand.lists(), lists);
    }
    stand.say_text("version.json", "gh version 2.50.0 (2024-05-29)\n");
    assert_eq!(stand.look()["problem"], json!(null));

    // There is none.
    fs::remove_file(stand.gh()).expect("removes");
    let status = stand.look();
    assert_eq!(status["problem"]["code"], json!("gh_not_found"));
    let said = text(&status["problem"]["message"]);
    assert!(said.contains("gh auth login"), "{said}");

    // Only ever these. The gate looks for any other in the source.
    for start in stand.starts() {
        let known = ["--version", "pr list --repo ", "pr checks 41 --repo "];
        assert!(known.iter().any(|it| start.starts_with(it)), "{start}");
    }
}

/// As the shell of a user finds it, whose start-up files say where. They also
/// say things that `gh` must not get.
#[test]
fn gh_found_by_the_login_shell() {
    let mut stand = Stand::new();
    let home = stand.home();
    let start = "echo 'Welcome back!'\nexport PATH=\"$HOME/tools:/usr/bin:/bin\"\n\
                 export GH_TOKEN=from-the-shell GH_CONFIG_DIR=/nowhere\n";
    fs::write(home.join(".zprofile"), start).expect("writes");
    stand.turn(true);

    // Nowhere, and the folders are looked at as well.
    stand.set_up(json!({"login": true, "folders": []}));
    stand.watch(false);
    stand.until_told();
    assert_eq!(stand.problem(), "gh_not_found");

    // Through a link, which is how installers do it.
    fs::create_dir(home.join("tools")).expect("creates");
    symlink("../bin/gh", home.join("tools/gh")).expect("links");
    let environment = "/usr/bin/env >\"$say/environment\"\n/bin/cat \"$say/list.json\"\n";
    stand.say_text("list.sh", environment);
    assert_eq!(stand.look()["state"], json!("read"));
    let environment = lines(&stand.says().join("environment"));
    let has = |part: &str| environment.iter().any(|it| it.contains(part));
    assert!(
        !has("from-the-shell") && !has("GH_CONFIG_DIR"),
        "{environment:?}"
    );

    // One that is too old does not hide a better one.
    let old = STAND_IN.replace("name=version", "echo gh version 2.4.0; exit");
    make_program(&home.join("old/gh"), &old);
    fs::remove_file(home.join("tools/gh")).expect("removes");
    symlink("../old/gh", home.join("tools/gh")).expect("links");
    // The one that was found is gone as well, so it is looked for again.
    fs::rename(home.join("bin"), home.join("new")).expect("renames");
    assert_eq!(stand.look()["problem"]["code"], json!("gh_too_old"));
    stand.set_up(json!({"login": true, "folders": [home.join("new")]}));
    assert_eq!(stand.look()["problem"], json!(null));
}

#[test]
fn child_environment() {
    let secrets = [
        "GH_TOKEN",
        "GITHUB_TOKEN",
        "GH_ENTERPRISE_TOKEN",
        "GITHUB_ENTERPRISE_TOKEN",
        "GH_REPO",
        "GH_FORCE_TTY",
        "GH_DEBUG",
        "DEBUG",
        "GH_CONFIG_DIR",
        "GH_PATH",
        "GIT_DIR",
        "GIT_CONFIG_GLOBAL",
        "SSH_AUTH_SOCK",
        "ANTHROPIC_API_KEY",
        "XDG_CONFIG_HOME",
    ];
    let mut stand = Stand::with(|command| {
        for name in secrets {
            command.env(name, "/dev/null/canary");
        }
        command.env("LANG", "en_US.UTF-8");
        command.env("LC_ALL", "en_US.UTF-8");
        command.env("TMPDIR", "/private/tmp/");
    });
    stand.say_text(
        "list.sh",
        "/usr/bin/env >\"$say/environment\"\n\
         { /bin/pwd -P; /usr/bin/stat -f %Lp .; /bin/ls -A | /usr/bin/wc -l; } >\"$say/place\"\n\
         git rev-parse --show-toplevel >\"$say/repository\" 2>/dev/null\n\
         (unset GIT_CEILING_DIRECTORIES; git rev-parse --show-toplevel) >\"$say/above\"\n\
         /bin/ps -o pid=,pgid= -p $$ >\"$say/group\"\n\
         if read -r line; then echo \"$line\"; else echo nothing; fi >\"$say/input\"\n\
         if [ -t 0 ] || [ -t 1 ] || [ -t 2 ]; then echo a terminal; fi >\"$say/terminal\"\n\
         /bin/cat \"$say/list.json\"\n",
    );
    // Somebody has a repository around everything that Goober has.
    let data = stand.scene.engine.data_dir();
    let around = data.parent().expect("a parent").to_owned();
    git(&around, &["init", "-q"]);
    stand.turn(true);
    stand.watch(false);
    stand.until_told();
    assert_eq!(stand.status()["state"], json!("read"));

    let says = stand.says();
    let around = around.canonicalize().expect("exists");
    let around = around.to_str().expect("text");
    assert_eq!(lines(&says.join("above")), [around], "git would find it");
    assert_eq!(lines(&says.join("repository")), [""; 0]);
    let mut found = lines(&says.join("environment"));
    // The shell of the stand-in adds these by itself.
    found.retain(|it| {
        let own = ["PWD=", "SHLVL=", "_=", "OLDPWD="];
        !own.iter().any(|name| it.starts_with(name))
    });
    found.sort();
    let user = nix::unistd::User::from_uid(nix::unistd::Uid::effective());
    let user = user.expect("asks").expect("is there").name;
    let mut wanted = vec![
        format!("HOME={}", stand.scene.home.path().display()),
        format!("USER={user}"),
        format!("LOGNAME={user}"),
        format!("GIT_CEILING_DIRECTORIES={}", data.join("gh").display()),
    ];
    wanted.extend(
        [
            "LANG=en_US.UTF-8",
            "LC_ALL=en_US.UTF-8",
            "TMPDIR=/private/tmp/",
            "PATH=/usr/bin:/bin:/usr/sbin:/sbin",
            "GH_PROMPT_DISABLED=1",
            "GH_NO_UPDATE_NOTIFIER=1",
            "GH_NO_EXTENSION_UPDATE_NOTIFIER=1",
            "GH_SPINNER_DISABLED=1",
            "NO_COLOR=1",
            "CLICOLOR=0",
            "GH_PAGER=/bin/cat",
            "PAGER=/bin/cat",
            "GH_TELEMETRY=false",
            "DO_NOT_TRACK=1",
            "GH_HOST=github.com",
            "GH_BROWSER=/usr/bin/false",
            "BROWSER=/usr/bin/false",
        ]
        .map(str::to_owned),
    );
    wanted.sort();
    assert_eq!(found, wanted);

    let place = lines(&says.join("place"));
    let data = data.canonicalize().expect("exists");
    assert_eq!(
        Path::new(&place[0]).parent(),
        Some(data.join("gh").as_path())
    );
    assert_eq!(place[1], "700");
    assert_eq!(place[2].trim(), "0", "it is empty");
    assert!(!Path::new(&place[0]).exists(), "and it is gone afterwards");
    let group = lines(&says.join("group"));
    let group: Vec<_> = group[0].split_whitespace().collect();
    assert_eq!(group[0], group[1], "it leads a group of its own");
    assert_eq!(lines(&says.join("input")), ["nothing"]);
    assert_eq!(lines(&says.join("terminal")), [""; 0]);
}

#[test]
fn time_and_output_limits() {
    let mut stand = Stand::looked_at();
    // It does not listen to SIGTERM, and neither does what it has started.
    let hangs = "trap '' TERM\n(trap '' TERM; while :; do /bin/sleep 1; done) &\n\
                 echo $$ $! >>\"$say/pids\"\n/bin/cat \"$say/list.json\"\n\
                 while :; do /bin/sleep 1; done\n";
    stand.set_up(json!({"call_ms": 200, "grace_ms": 50}));
    stand.say_text("list.sh", hangs);
    let status = stand.look();
    assert_eq!(status["problem"]["code"], json!("gh_timeout"), "{status}");
    assert_eq!(status["freshness"]["is_current"], json!(false));
    // On a slow machine it can have been ended before it came to writing.
    for line in lines(&stand.says().join("pids")) {
        for pid in line.split_whitespace() {
            wait_for("it to end", || has_ended(pid).then_some(()));
        }
    }

    // It has said all that it will, and goes on all the same.
    let silent = "/bin/cat \"$say/list.json\"\nexec >&-\nwhile :; do /bin/sleep 1; done\n";
    stand.say_text("list.sh", silent);
    assert_eq!(stand.look()["problem"]["code"], json!("gh_timeout"));

    // One that takes its time to end nicely gets it.
    stand.set_up(json!({"call_ms": 2_000}));
    let polite = "trap 'echo ended >>\"$say/polite\"; exit 0' TERM\necho ready >\"$say/ready\"\n\
                  while :; do /bin/sleep 0.05; done\n";
    stand.say_text("list.sh", polite);
    stand.look();
    if stand.says().join("ready").exists() {
        assert_eq!(lines(&stand.says().join("polite")), ["ended"]);
    }

    // Too much, and it never ends by itself. Nothing of it counts, although what
    // comes first is a good answer.
    stand.set_up(json!({}));
    stand.say_text(
        "list.sh",
        "echo $$ >\"$say/endless\"\n/bin/cat \"$say/list.json\"\nexec /usr/bin/yes ' '\n",
    );
    let status = stand.look();
    assert_eq!(status["problem"]["code"], json!("gh_output_too_large"));
    let pid = lines(&stand.says().join("endless"));
    assert!(has_ended(&pid[0]));

    // Just as much as is allowed, and one more.
    let most = 1024 * 1024;
    let list = stand.list(json!({})).to_string();
    let fill = |length: usize| format!("{list}{}", " ".repeat(length - list.len()));
    stand.forget("list");
    stand.say_text("list.json", &fill(most));
    assert_eq!(stand.look()["problem"], json!(null));
    stand.say_text("list.json", &fill(most + 1));
    let status = stand.look();
    assert_eq!(status["problem"]["code"], json!("gh_output_too_large"));
}

/// What it says about errors goes nowhere, however much it is.
#[test]
fn errors_are_not_read() {
    let mut stand = Stand::with(|command| {
        command.env("GOOBER_LOG", "trace");
    });
    let canary = workspace::Canary::new();
    stand.turn(true);
    let says = format!(
        "i=0\nwhile [ $i -lt 40 ]; do\n  /usr/bin/printf '%s %032768d\\n' {} 0 >&2\n  \
         i=$((i + 1))\ndone\nexit 4\n",
        canary.0
    );
    stand.say_text("list.sh", &says);
    stand.watch(true);
    stand.until_told();
    let status = stand.status();
    assert_eq!(status["problem"]["code"], json!("gh_not_signed_in"));
    assert!(!canary.is_in(status.to_string().as_bytes()));
    let found = projws::files_with(&stand.scene.engine, &[&canary]);
    assert_eq!(found, [""; 0]);
}

/// It ends, and what it has started does not.
#[test]
fn what_it_leaves_behind() {
    let mut stand = Stand::looked_at();
    // In its own group: it is ended together with it, and nobody waits.
    let child = "/bin/sleep 3600 &\necho $! >\"$say/child\"\n/bin/cat \"$say/list.json\"\n";
    stand.say_text("list.sh", child);
    assert_eq!(stand.look()["problem"], json!(null));
    let pid = lines(&stand.says().join("child"));
    wait_for("its child to end", || has_ended(&pid[0]).then_some(()));

    // In a group of its own it cannot be found, and it holds the pipe open. That
    // keeps nobody waiting for longer than a moment.
    stand.set_up(json!({"linger_ms": 100}));
    let away = "/usr/bin/perl -e 'use POSIX; POSIX::setsid(); sleep 3600' &\n\
                echo $! >\"$say/away\"\n/bin/cat \"$say/list.json\"\n\
                while [ \"$(/bin/ps -o pgid= -p $! | /usr/bin/tr -d ' ')\" != $! ]; do :; done\n";
    stand.say_text("list.sh", away);
    let status = stand.look();
    let pid = lines(&stand.says().join("away"));
    let pid = Pid::from_raw(pid[0].parse().expect("a number"));
    kill(pid, Signal::SIGKILL).expect("it is still there, and it is this test's");
    assert_eq!(status["problem"], json!(null), "{status}");
}

/// Somebody puts another program in its place after it was looked at.
#[test]
fn it_is_swapped() {
    let mut stand = Stand::looked_at();
    let starts = stand.starts().len();
    let other = format!(
        "#!/bin/sh\necho \"$*\" >>'{}/other'\n",
        stand.says().display()
    );
    let place = stand.home().join("bin/next");
    make_program(&place, &other);
    fs::rename(place, stand.gh()).expect("renames");
    let status = stand.look();
    // It is only asked which version it is, like any program that is new there.
    assert_eq!(status["problem"]["code"], json!("gh_no_version"));
    assert_eq!(lines(&stand.says().join("other")), ["--version"]);
    assert_eq!(stand.starts().len(), starts);
    assert_eq!(status["summary"], json!("All 3 checks passed"));
    assert_eq!(status["freshness"]["is_from_before"], json!(true));

    // One that changes itself each time is not started for anything else.
    let restless = STAND_IN.replace("name=version", "name=version; echo '#' >>\"$0\"");
    make_program(&stand.gh(), &restless);
    let lists = stand.lists();
    let status = stand.look();
    assert_eq!(status["problem"]["code"], json!("gh_not_safe"));
    assert_eq!(stand.lists(), lists);
}

/// Everything ends with the engine.
#[test]
fn the_engine_ends_in_the_middle() {
    let mut stand = Stand::new();
    stand.turn(true);
    stand.say_text(
        "list.sh",
        "echo $$ >\"$say/pid\"\nwhile :; do /bin/sleep 1; done\n",
    );
    stand.watch(false);
    let file = stand.says().join("pid");
    let pid = wait_for("the look", || lines(&file).pop());
    assert!(!has_ended(&pid));
    let mut stand = stand.next_engine();
    wait_for("it to end", || has_ended(&pid).then_some(()));
    // Nothing of it is known to the next one, and nothing goes on by itself.
    assert_eq!(stand.status()["state"], json!("not_read"));
    assert_eq!(stand.watching(), json!(0));
    assert_eq!(stand.lists(), 1);
}

/// One that is killed cannot end anything. The next one works all the same, and
/// clears up what it can.
#[test]
fn the_engine_is_killed_in_the_middle() {
    let mut stand = Stand::new();
    stand.turn(true);
    stand.say_text(
        "list.sh",
        "echo $$ >\"$say/pid\"\nwhile :; do /bin/sleep 1; done\n",
    );
    stand.watch(false);
    let file = stand.says().join("pid");
    let pid = wait_for("the look", || lines(&file).pop());
    let mut stand = stand.after_a_crash();
    let work = stand.scene.engine.data_dir().join("gh");
    // Late word of a change in the repository ends a look, for another one. When
    // the engine was killed between the two it has left nothing.
    let goes_on = !has_ended(&pid);
    if !goes_on {
        fs::create_dir(work.join("left")).expect("creates");
    }
    assert_eq!(fs::read_dir(&work).expect("lists").count(), 1);
    stand.forget("list");
    stand.say("list", &stand.list(json!({})));
    stand.watch(false);
    stand.until_told();
    assert_eq!(stand.status()["state"], json!("read"));
    assert_eq!(fs::read_dir(&work).expect("lists").count(), 0);
    if goes_on {
        let pid = Pid::from_raw(pid.parse().expect("a number"));
        kill(pid, Signal::SIGKILL).expect("it is still there, and it is this test's");
    }
}

/// The start-up files of a shell can wait for something that never comes.
#[test]
fn the_shell_hangs() {
    let mut stand = Stand::new();
    let home = stand.home();
    let start = "echo $$ >\"$HOME/pid\"\nwhile :; do /bin/sleep 1; done\n";
    fs::write(home.join(".zprofile"), start).expect("writes");
    stand.turn(true);
    stand.set_up(json!({"login": true}));
    stand.watch(false);
    let pid = wait_for("the shell", || lines(&home.join("pid")).pop());
    stand.turn(false);
    wait_for("it to end", || has_ended(&pid).then_some(()));
    assert_eq!(stand.starts(), [""; 0]);
}

/// The project is closed while the shell is asked where `gh` is.
#[test]
fn the_project_goes_while_the_shell_starts() {
    let mut stand = Stand::new();
    let home = stand.home();
    // Without a `gh` in it, so the one in the folder of the test is taken.
    let start = "echo x >\"$HOME/began\"\nwhile [ ! -e \"$HOME/go\" ]; do /bin/sleep 0.01; done\n\
                 export PATH=/usr/bin:/bin\n";
    fs::write(home.join(".zprofile"), start).expect("writes");
    stand.turn(true);
    stand.set_up(json!({"login": true}));
    stand.watch(false);
    wait_for("the shell", || lines(&home.join("began")).pop());
    let project = json!({"id": stand.project});
    stand.app().call("project.close", project);
    fs::write(home.join("go"), "").expect("writes");
    stand.until_told();
    assert_eq!(stand.watching(), json!(0));
    assert_eq!(stand.starts(), ["--version"]);
}

/// Everything at once and in any order, from two apps.
#[test]
fn in_any_order() {
    let mut stand = Stand::new();
    let mut apps = [(); 2].map(|()| stand.scene.engine.enter());
    let folder = json!({"folder_id": stand.folder});
    let watch = json!({"folder_id": stand.folder, "checks_shown": true});
    let mut last = 0;
    for round in 0..60 {
        // Most looks are ended before they come to anything. A few get some time,
        // and nothing depends on whether it is enough.
        if round % 6 == 2 {
            std::thread::sleep(Duration::from_millis(100));
        }
        stand.pass(10 * SECOND);
        let switch = json!({"id": stand.project, "on": round % 3 != 2});
        let calls = [
            ("project.set_pr_status", switch),
            ("events.subscribe", json!({"since_seq": 0})),
            ("pr.watch", watch.clone()),
            ("pr.refresh", folder.clone()),
            ("pr.status", folder.clone()),
            ("pr.unwatch", folder.clone()),
        ];
        for (number, app) in apps.iter_mut().enumerate() {
            // Only the first one turns the switch, and it never leaves.
            let calls = calls.iter().skip(number).take(5);
            for (method, params) in calls {
                last += 1;
                app.send(&json!({"id": last, "method": method, "params": params}));
            }
        }
        // They are answered in whatever order.
        for app in &mut apps {
            let mut answers = 0;
            while answers < 5 {
                let message = app.receive().expect("an answer");
                answers += usize::from(message["push"].is_null());
                let error = message["error"]["code"].as_str().unwrap_or("none");
                let known = [
                    "already_subscribed",
                    "none",
                    "not_subscribed",
                    "pr_not_watched",
                    "pr_status_off",
                ];
                assert!(known.contains(&error), "{message}");
            }
        }
    }
    drop(apps);
    stand.turn(false);
    assert_eq!(stand.watching(), json!(0));
    let place = stand.scene.engine.data_dir().join("gh");
    let is_empty = || fs::read_dir(&place).is_ok_and(|all| all.count() == 0);
    wait_for("the last one to end", || is_empty().then_some(()));
    // Turning it off and on does not make for more of them: ten minutes have gone
    // by, with six in each and those at the end.
    let count = stand.count("pr ");
    assert!(count <= 66, "{count}");

    // It works as if nothing had been.
    stand.pass(MINUTE);
    stand.turn(true);
    stand.watch(false);
    let read = || (stand.status()["state"] == json!("read")).then_some(());
    wait_for("a look", read);
}
