//! Closing a terminal only if nothing would be lost by it: what counts as idle,
//! as busy and as neither, with real shells and real programs.

mod common;
mod terminal;

use std::fs;
use std::io::Write;
use std::path::PathBuf;
use std::time::{Duration, Instant};

use common::{Engine, temp_dir, wait_for};
use nix::sys::signal::{Signal, kill};
use nix::unistd::Pid;
use serde_json::{Value, json};
use terminal::{App, MUCH, Seen, home, start_with};

/// Every Mac has these two, and nearly everybody uses one of them.
const SHELLS: [&str; 2] = ["/bin/zsh", "/bin/bash"];

/// An engine whose user has this shell, and nothing of their own in its files.
fn engine(shell: &str) -> (Engine, PathBuf) {
    let dir = temp_dir();
    let home = home(&dir);
    fs::create_dir_all(&home).expect("makes a home");
    for (file, prompt) in [
        (".zshrc", "PS1='ready> '"),
        (".bash_profile", "PS1='ready> '"),
    ] {
        fs::write(home.join(file), format!("{prompt}\n")).expect("writes");
    }
    let engine = start_with(dir, |command| {
        command.env("SHELL", shell);
    });
    (engine, home)
}

struct Shell {
    id: String,
    view: u32,
}

fn activity(app: &mut App, id: &str) -> Value {
    let found = app.call("terminal.get", json!({ "id": id }));
    found["value"]["screen"]["activity"].clone()
}

/// Wait until something is so. It must not have been so before.
#[track_caller]
fn becomes(app: &mut App, id: &str, what: &str) {
    wait_for(what, || (activity(app, id) == what).then_some(()));
}

fn open(app: &mut App) -> Shell {
    let id = app.spawn_with(json!({"cols": 200, "rows": 24}));
    let view = app.attach(&id, MUCH);
    becomes(app, &id, "idle");
    Shell { id, view }
}

fn close_if_idle(app: &mut App, id: &str) -> Value {
    app.ask("terminal.close", json!({"id": id, "only_if_idle": true}))
}

#[track_caller]
fn is_refused(app: &mut App, id: &str, why: &str) {
    let answer = close_if_idle(app, id);
    assert_eq!(answer["result"], json!({ "refused": why }), "{answer}");
    let now = app.call("terminal.get", json!({ "id": id }));
    assert_eq!(now["value"]["state"], "running", "{now}");
}

#[track_caller]
fn closes(app: &mut App, id: &str) {
    // On a slow machine a shell can still be on its way to its rest.
    let answer = wait_for("an answer that is certain", || {
        let answer = close_if_idle(app, id);
        (answer["result"]["refused"] != "unknown").then_some(answer)
    });
    assert_eq!(answer["result"], json!({ "refused": null }), "{answer}");
    let now = app.call("terminal.get", json!({ "id": id }));
    assert_ne!(now["value"]["state"], "running", "{now}");
    assert_eq!(now["value"]["screen"], Value::Null, "{now}");
    assert_eq!(app.look(id), Value::Null, "it can still be looked at");
}

/// A program that a test has started, which must not stay behind.
struct Job(Pid);

impl Job {
    /// The one whose pid a shell says as `name=`, the pid and `=`.
    fn said(app: &mut App, view: u32, name: &str) -> Self {
        let name = format!("{name}=");
        let find = |seen: &Seen| {
            let text = String::from_utf8_lossy(&seen.bytes).into_owned();
            let mut parts = text.split(&name).skip(1);
            let found = parts.find_map(|part| part.split_once('=')?.0.parse::<i32>().ok());
            found.map(Pid::from_raw)
        };
        let seen = app.read_until(view, |seen| find(seen).is_some());
        Self(find(seen).expect("a pid"))
    }

    fn runs(&self) -> bool {
        kill(self.0, None).is_ok()
    }

    fn end(&self) {
        let _ = kill(self.0, Signal::SIGKILL);
    }
}

impl Drop for Job {
    fn drop(&mut self) {
        self.end();
    }
}

#[test]
fn terminal_quiet_idle_shell_closes_at_once() {
    for shell in SHELLS {
        let (engine, home) = engine(shell);
        let mut app = App::enter(&engine);
        // One that nobody has used, and one with commands that are over.
        let fresh = open(&mut app);
        closes(&mut app, &fresh.id);
        let used = open(&mut app);
        app.input(
            &used.id,
            "sleep 0; (sleep 0 &); echo do\"\"ne; touch made\r",
        );
        app.read_to(used.view, "done");
        wait_for("the file", || home.join("made").exists().then_some(()));
        becomes(&mut app, &used.id, "idle");
        // Return alone changes nothing.
        app.input(&used.id, "\r");
        becomes(&mut app, &used.id, "idle");
        // The list does not look at what goes on.
        let list = app.call("terminal.list", json!({}));
        assert_eq!(list["items"][0]["id"], used.id);
        assert_eq!(list["items"][0]["screen"]["activity"], Value::Null);
        closes(&mut app, &used.id);
        // The shell heard that the terminal goes, and nobody had to kill it.
        let signals = app.query(
            "SELECT DISTINCT coalesce(json_extract(payload, '$.data.signal'), '') FROM events
             WHERE kind = 'terminal.exited'",
        );
        assert!(
            !signals.contains(&vec!["SIGKILL".to_owned()]),
            "{signals:?}"
        );
        // It is gone, so there is nothing to close.
        let again = close_if_idle(&mut app, &used.id);
        assert_eq!(again["error"]["code"], "terminal_not_found");
    }
}

/// The engine takes these for a prompt, since it does not read the screen. So the
/// least there is to say is that the shell does nothing of it.
#[test]
fn terminal_quiet_what_is_not_finished_is_not_run() {
    for shell in SHELLS {
        let (engine, home) = engine(shell);
        let made = home.join("made");
        let mut app = App::enter(&engine);
        for line in ["touch made \\\r", "for i in 1; do touch made\r"] {
            let shell = open(&mut app);
            // In two parts, so that it is not found where it is typed.
            app.input(&shell.id, "PS2='mo''re> '\r");
            app.input(&shell.id, line);
            app.read_to(shell.view, "more> ");
            closes(&mut app, &shell.id);
            assert!(!made.exists(), "{line:?}");
        }
        if shell == "/bin/zsh" {
            fs::write(&made, "").expect("writes");
            let shell = open(&mut app);
            app.input(&shell.id, "rm *\r");
            app.read_to(shell.view, "sure you want to delete");
            closes(&mut app, &shell.id);
            assert!(made.exists(), "nobody has said yes");
        }
    }
}

/// A command that starts something, and what ends that again.
struct Case {
    line: &'static str,
    /// Only the job itself can be ended.
    by_pid: bool,
}

/// It fills the screen and reads each key, as an editor does.
const FULL_SCREEN: &str =
    r#"$| = 1; system "stty raw -echo"; print "\e[?1049h", "full"; sleep 100;"#;

#[test]
fn terminal_quiet_busy_cases() {
    for shell in SHELLS {
        let (engine, home) = engine(shell);
        fs::write(home.join("full.pl"), FULL_SCREEN).expect("writes");
        let mut app = App::enter(&engine);
        for case in [
            // A job in the background.
            Case {
                line: "sleep 100 & echo job=$!=",
                by_pid: true,
            },
            // Some that the shell does not count among its jobs any more, or
            // never has. They may live on without the terminal, but nobody can
            // tell whether they do.
            Case {
                line: "nohup sleep 100 >/dev/null 2>&1 & echo job=$!=",
                by_pid: true,
            },
            Case {
                line: "sleep 100 & echo job=$!=; disown",
                by_pid: true,
            },
            Case {
                line: "(sleep 100 & echo job=$!=)",
                by_pid: true,
            },
            // A program in front, one that fills the screen, and another shell.
            Case {
                line: "/bin/sh -c 'echo job=$$=; exec sleep 100'",
                by_pid: false,
            },
            Case {
                line: "/bin/sh -c 'echo job=$$=; exec perl full.pl'",
                by_pid: true,
            },
            Case {
                line: "/bin/sh -c 'echo job=$$=; PS1=inner exec /bin/bash --norc --noprofile'",
                by_pid: true,
            },
        ] {
            let Shell { id, view } = open(&mut app);
            app.input(&id, &format!("{}\r", case.line));
            let job = Job::said(&mut app, view, "job");
            if case.line.contains("full.pl") {
                app.read_to(view, "full");
            }
            if case.line.contains("inner") {
                // It waits for a command as well, and is not the one that counts.
                app.read_to(view, "inner");
            }
            becomes(&mut app, &id, "busy");
            is_refused(&mut app, &id, "busy");
            assert!(job.runs(), "{}", case.line);
            assert_eq!(activity(&mut app, &id), "busy", "{}", case.line);

            if case.by_pid {
                job.end();
            } else {
                app.input(&id, "\x03");
            }
            // What it had done to the terminal is put right by the shell, and
            // Return clears what the shell has to say.
            wait_for("the job to end", || (!job.runs()).then_some(()));
            app.input(&id, "\r");
            becomes(&mut app, &id, "idle");
            closes(&mut app, &id);
        }

        // Ctrl-Z stops one, and the shell is in front again.
        let Shell { id, view } = open(&mut app);
        app.input(&id, "/bin/sh -c 'echo job=$$=; exec sleep 100'\r");
        let job = Job::said(&mut app, view, "job");
        app.input(&id, "\x1a");
        wait_for("the job to stop", || {
            let state = ps("stat=", job.0);
            state.starts_with('T').then_some(())
        });
        // The shell says so, and waits for a command.
        app.read_until(view, |seen| {
            let text = String::from_utf8_lossy(&seen.bytes).into_owned();
            let stopped = text.rfind("suspended").or(text.rfind("Stopped"));
            stopped.is_some_and(|at| text[at..].contains("ready> "))
        });
        assert_eq!(activity(&mut app, &id), "busy");
        is_refused(&mut app, &id, "busy");
        assert!(job.runs());
        // With the user's word it is closed all the same.
        app.call("terminal.close", json!({ "id": id }));
        wait_for("the job to end", || (!job.runs()).then_some(()));
    }
}

fn ps(what: &str, pid: Pid) -> String {
    let ps = std::process::Command::new("/bin/ps")
        .args(["-o", what, "-p", &pid.to_string()])
        .output()
        .expect("runs ps");
    String::from_utf8_lossy(&ps.stdout).trim().to_owned()
}

/// A terminal that was started for one program is busy as long as that runs.
#[test]
fn terminal_quiet_one_program_is_busy() {
    let (engine, _) = engine("/bin/zsh");
    let mut app = App::enter(&engine);
    let id = app.spawn(&["/bin/sh", "-c", "echo up; read line; exit 3"]);
    let view = app.attach(&id, MUCH);
    app.read_to(view, "up");
    assert_eq!(activity(&mut app, &id), "busy");
    is_refused(&mut app, &id, "busy");
    app.input(&id, "\r");
    let over = app.wait_for_state(&id, "exited");
    // Nothing goes on in it now, and closing it takes nothing but the screen.
    assert_eq!(over["screen"]["activity"], Value::Null, "{over}");
    closes(&mut app, &id);
}

#[test]
fn terminal_quiet_unknown_is_refused() {
    for shell in SHELLS {
        let (engine, home) = engine(shell);
        let mut app = App::enter(&engine);

        // Something was typed at the prompt and not sent.
        let Shell { id, view } = open(&mut app);
        app.input(&id, "half a com");
        app.read_to(view, "half a com");
        is_refused(&mut app, &id, "unknown");
        assert_eq!(activity(&mut app, &id), "unknown");
        // It is given up, and then there is nothing to lose.
        app.input(&id, "\x03");
        becomes(&mut app, &id, "idle");

        // The shell itself is at work, without any other program.
        app.input(&id, "echo lo\"\"op; while :; do :; done\r");
        app.read_to(view, "loop");
        assert_eq!(activity(&mut app, &id), "unknown");
        is_refused(&mut app, &id, "unknown");
        app.input(&id, "\x03");
        becomes(&mut app, &id, "idle");

        // It waits for an answer to `read`, and no command line is there.
        app.input(&id, "echo as\"\"ks; read answer; echo got $answer\r");
        app.read_to(view, "asks");
        assert_eq!(activity(&mut app, &id), "unknown");
        is_refused(&mut app, &id, "unknown");
        app.input(&id, "yes\r");
        app.read_to(view, "got yes");
        becomes(&mut app, &id, "idle");

        // The same shell in the place of the first one is a shell.
        app.input(&id, &format!("exec {shell} -i\r"));
        becomes(&mut app, &id, "idle");
        // Something else in the place of it is not, though it waits for a key
        // all alone, as an editor does.
        fs::write(home.join("full.pl"), FULL_SCREEN).expect("writes");
        app.input(&id, "exec perl full.pl\r");
        app.read_to(view, "\u{1b}[?1049hfull");
        // The time in which it is unknown after every key is over.
        std::thread::sleep(Duration::from_millis(400));
        assert_eq!(activity(&mut app, &id), "unknown");
        is_refused(&mut app, &id, "unknown");
        app.call("terminal.close", json!({ "id": id }));
    }
}

/// A shell that still reads its startup files is not at its prompt yet.
#[test]
fn terminal_quiet_startup_is_unknown() {
    let (engine, home) = engine("/bin/zsh");
    let gate = home.join("gate");
    nix::unistd::mkfifo(&gate, nix::sys::stat::Mode::S_IRWXU).expect("makes a fifo");
    let files = "PS1='ready> '\necho reads\nread line < \"$HOME/gate\"\n";
    fs::write(home.join(".zshrc"), files).expect("writes");
    // For both ends, or this would wait for ever if the shell was gone.
    let mut gate = fs::OpenOptions::new()
        .read(true)
        .write(true)
        .open(&gate)
        .expect("opens the fifo");
    let mut app = App::enter(&engine);
    let id = app.spawn_with(json!({"cols": 80, "rows": 24}));
    let view = app.attach(&id, MUCH);
    app.read_to(view, "reads");
    assert_eq!(activity(&mut app, &id), "unknown");
    is_refused(&mut app, &id, "unknown");
    gate.write_all(b"go\n").expect("opens the gate");
    app.read_to(view, "ready> ");
    becomes(&mut app, &id, "idle");
    closes(&mut app, &id);
}

/// A command that was sent a moment before is never lost, however far the shell
/// has come with it: it has not read it, or read it and not started it yet.
#[test]
fn terminal_quiet_what_was_just_sent_is_not_lost() {
    for shell in SHELLS {
        let (engine, _) = engine(shell);
        let mut app = App::enter(&engine);
        let Shell { id, view } = open(&mut app);
        for round in 0..24_u64 {
            let name = format!("job{round}x");
            let line = format!("/bin/sh -c 'echo {name}=$$=; exec sleep 100'\r");
            // Nobody waits for the answer to the first one.
            let typed = app.send("terminal.input", json!({"id": id, "data": line}));
            std::thread::sleep(Duration::from_micros(round * round * 100));
            let asked = app.send("terminal.close", json!({"id": id, "only_if_idle": true}));
            for _ in 0..2 {
                let answer = app.control.receive().expect("an answer");
                assert!(answer["error"].is_null(), "{answer}");
                if answer["id"] != typed {
                    assert_eq!(answer["id"], asked);
                    // Which of the two it is depends on how far the shell was.
                    let why = &answer["result"]["refused"];
                    assert!(why == "busy" || why == "unknown", "{round}: {answer}");
                }
            }
            let job = Job::said(&mut app, view, &name);
            assert!(job.runs());
            app.input(&id, "\x03");
            wait_for("the job to end", || (!job.runs()).then_some(()));
            becomes(&mut app, &id, "idle");
        }
        closes(&mut app, &id);
    }
}

/// For a moment after a key nobody knows what comes of it, also when the shell
/// waits again already.
#[test]
fn terminal_quiet_a_key_gets_its_time() {
    let (engine, _) = engine("/bin/zsh");
    let mut app = App::enter(&engine);
    let Shell { id, .. } = open(&mut app);
    let before = Instant::now();
    app.input(&id, "\r");
    loop {
        let found = activity(&mut app, &id);
        // Measured after the answer, so it was not later than this.
        if before.elapsed() >= Duration::from_millis(300) {
            break;
        }
        assert_eq!(found, "unknown");
    }
    becomes(&mut app, &id, "idle");
}

/// What is sent while a terminal is being closed is either refused, or the
/// terminal stays.
#[test]
fn terminal_quiet_typing_stops_the_close() {
    let (engine, home) = engine("/bin/zsh");
    let mut app = App::enter(&engine);
    for round in 0..16_u64 {
        let Shell { id, view } = open(&mut app);
        // Or the engine takes nobody to be at the other end. A snapshot has no
        // blank at the end of a line.
        app.read_to(view, "ready>");
        let file = format!("made{round}");
        // After a key the engine takes longer. What is typed at the beginning of
        // that has long been done at its end, and was typed all the same.
        if round % 2 == 0 {
            app.input(&id, "\r");
        }
        let asked = app.send("terminal.close", json!({"id": id, "only_if_idle": true}));
        std::thread::sleep(Duration::from_millis(round * 4));
        let line = format!("touch {file}\r");
        let typed = app.send("terminal.input", json!({"id": id, "data": line}));
        let mut answers = [Value::Null, Value::Null];
        for _ in 0..2 {
            let answer = app.control.receive().expect("an answer");
            let at = usize::from(answer["id"] == typed);
            assert!(at == 1 || answer["id"] == asked, "{answer}");
            answers[at] = answer;
        }
        let [closed, written] = answers;
        assert!(closed["error"].is_null(), "{closed}");
        if closed["result"]["refused"].is_null() {
            let code = written["error"]["code"].as_str().unwrap_or("written");
            assert!(
                ["terminal_ended", "terminal_not_found"].contains(&code),
                "{written}"
            );
        } else {
            assert_eq!(written["result"], json!({}), "{written}");
            wait_for("the file", || home.join(&file).exists().then_some(()));
            app.call("terminal.close", json!({ "id": id }));
        }
    }
}

/// Once a shell was told to end it takes no more commands, however long it needs
/// for that. Whoever types one hears that it was not taken.
#[test]
fn terminal_quiet_a_shell_that_leaves_takes_nothing() {
    let (engine, home) = engine("/bin/zsh");
    let slow = "PS1='ready> '\ntrap 'touch leaves; sleep 1; exit' HUP\n";
    fs::write(home.join(".zshrc"), slow).expect("writes");
    let mut app = App::enter(&engine);
    let Shell { id, .. } = open(&mut app);
    let asked = app.send("terminal.close", json!({"id": id, "only_if_idle": true}));
    wait_for("the shell to leave", || {
        home.join("leaves").exists().then_some(())
    });
    let typed = app.send("terminal.input", json!({"id": id, "data": "make\r"}));
    for _ in 0..2 {
        let answer = app.control.receive().expect("an answer");
        if answer["id"] == asked {
            assert_eq!(answer["result"], json!({ "refused": null }), "{answer}");
        } else {
            assert_eq!(answer["id"], typed);
            let code = answer["error"]["code"].as_str().unwrap_or("written");
            assert!(
                ["terminal_ended", "terminal_not_found"].contains(&code),
                "{answer}"
            );
        }
    }
}

/// Another window that uses a terminal is asked nothing, and loses nothing.
#[test]
fn terminal_quiet_of_another_window_is_left_alone() {
    let (engine, _) = engine("/bin/zsh");
    let mut app = App::enter(&engine);
    let shell = open(&mut app);
    let mut other = App::enter(&engine);
    let answer = close_if_idle(&mut other, &shell.id);
    assert_eq!(answer["error"]["code"], "terminal_in_use");
    closes(&mut app, &shell.id);
}
