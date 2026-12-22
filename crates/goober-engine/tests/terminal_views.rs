//! What a view gets to see: the snapshot, live output, credit, and the end.

mod common;
mod terminal;

use std::fs;
use std::path::Path;
use std::time::{Duration, Instant};

use common::{Engine, PATIENCE, temp_dir, wait_for};
use goober_engine::spawn::{Environment, Program};
use goober_pty::{GridMode, HIGH_WATERMARK, Pty, Screen, TermSize};
use serde_json::json;
use terminal::{App, MUCH, perl, start, start_with};

/// Longer than the 0.6 seconds for which macOS keeps the last output of a
/// program that nobody reads. On a slow machine waiting too short can only miss
/// a bug, not fail.
const LATE: Duration = Duration::from_secs(3);

/// An engine whose user has the shell that macOS gives to everybody. It matters
/// for the last output: when `sh` has started a program, macOS does not throw
/// it away, so a test with that one would prove nothing.
fn start_with_zsh() -> Engine {
    start_with(temp_dir(), |command| {
        command.env("SHELL", "/bin/zsh");
    })
}

/// Hand-written output. Each leaves the terminal in a state that is easy to
/// get wrong.
const FIXTURES: [(&str, &str); 5] = [
    (
        "colors",
        "\x1b[31mred\x1b[0m \x1b[1;92mbright\x1b[22;39m \x1b[38;5;208mindexed\x1b[0m\r\n\
         \x1b[48;2;10;20;30mtruecolor bg\x1b[K\x1b[0m\r\n\
         \x1b[4:3;58;2;255;0;0mcurly\x1b[0m \x1b[7minverse\x1b[27m \x1b[9mstrike\x1b[0m\r\n\
         \x1b[44m\x1b[2Kblue row\r\n\r\n\x1b[2;3mdim italic",
    ),
    (
        "cursor_moves",
        "\x1b[2J\x1b[5;10Hfive-ten\x1b[1;1Htop\x1b[24;78Hend\x1b[6;1Hsix\x1b[3A\x1b[4Cup\
         \x1b[B\x1b[10Dleft\x1b[8;5H\x1b7\x1b[1mbold\x1b8back\x1b[10;1Habcdef\x1b[10;3H\
         \x1b[2P\x1b[4@\x1b[11;40H!",
    ),
    (
        "alt_screen",
        "$ edit notes\r\nshell line two\r\n\x1b[33m$ \x1b[?1049h\x1b[2J\x1b[H\x1b[7m status \
         \x1b[0m\x1b[4;1Halt body\x1b[24;1H\x1b[32m:wq",
    ),
    (
        "wide_chars",
        "\u{4f60}\u{597d} wide\r\n\x1b[1;79H\u{754c}\r\ne\u{301}a\u{308} combining \u{1f680}\r\n\
         \x1b[41m\u{6f22}\u{5b57}\x1b[0m|",
    ),
    (
        "scroll_region",
        "row1\r\nrow2\r\nrow3\r\nrow4\r\nrow5\r\nrow6\x1b[2;5r\x1b[5;1H\nscrolled\r\nagain\
         \x1b[2;1H\x1bMinserted\x1b[3;1H\x1b[L\x1b[4;1H\x1b[M\x1b[?6h\x1b[2;3Horigin",
    ),
];

/// What a terminal of its own shows after `bytes`.
fn rendered(dir: &Path, bytes: &[u8]) -> Screen {
    let file = dir.join("bytes");
    fs::write(&file, bytes).expect("writes");
    let env = Environment::new()
        .set("PATH", "/usr/bin:/bin")
        .expect("plain");
    let pty = Pty::open(TermSize::new(80, 24)).expect("a terminal");
    let shown = Program::new("/bin/sh", env)
        .args(["-c", "stty raw -echo; cat \"$0\"; exec sleep 600"])
        .args([&file])
        .host(pty, GridMode::ScreenOnly)
        .expect("starts");
    wait_for("all of it", || {
        (shown.stats().output_bytes >= bytes.len() as u64).then_some(())
    });
    shown.screen().expect("a screen")
}

#[test]
fn terminal_reattach() {
    let engine = start();
    let mut app = App::enter(&engine);
    let dir = temp_dir();
    for (name, fixture) in FIXTURES {
        let file = dir.path().join(name);
        fs::write(&file, format!("{fixture}\x1b[0c")).expect("writes");
        let script = "stty raw -echo; cat \"$0\"; exec sleep 600";
        let id = app.spawn(&["sh", "-c", script, file.to_str().expect("text")]);
        // The question at the end was answered, so all of it has arrived.
        let first = app.attach(&id, MUCH);
        wait_for("the fixture", || {
            (app.look(&id)["input_bytes"] != 0).then_some(())
        });
        app.call("terminal.detach", json!({ "view": first }));

        let again = app.attach(&id, 0);
        let size = app.views[&again].snapshot;
        app.read_until(again, |seen| seen.bytes.len() >= size);
        let live = app.call("test.screen", json!({ "id": id }));
        let view = rendered(dir.path(), &app.views[&again].bytes);
        assert_eq!(json!(view.text()), live["text"], "{name}");
        assert_eq!(json!(format!("{view:?}")), live["all"], "{name}");
        app.call("terminal.close", json!({ "id": id }));
    }
}

/// Questions a program can ask. Each gets an answer from the engine, or none.
const QUERIES: &str = "\x1b[c\x1b[>c\x1b[5n\x1b[6n\x1b[?2026$p\x1bP$qm\x1b\\\x1bP+q544e\x1b\\\
                       \x1b]11;?\x07\x1b[14t\x1b[18t\x1b[21t\x05";

#[test]
fn terminal_replay_no_input() {
    let engine = start();
    let mut app = App::enter(&engine);
    let dir = temp_dir();
    let file = dir.path().join("queries");
    fs::write(&file, QUERIES.repeat(20)).expect("writes");
    let script = "stty raw -echo; cat \"$0\"; exec sleep 600";
    let id = app.spawn(&["sh", "-c", script, file.to_str().expect("text")]);
    let mut last = json!(0);
    let answered = wait_for("the live answers", || {
        std::thread::sleep(Duration::from_millis(200));
        let sent = app.look(&id)["input_bytes"].clone();
        let before = std::mem::replace(&mut last, sent.clone());
        (sent != 0 && sent == before).then_some(sent)
    });

    for _ in 0..10 {
        let view = app.attach(&id, MUCH);
        let size = app.views[&view].snapshot;
        let seen = app.read_until(view, |seen| seen.bytes.len() >= size);
        // Nothing in it would make a view ask or answer either.
        let vt = String::from_utf8_lossy(&seen.bytes);
        for query in ["\x1b[c", "\x1b[6n", "\x1bP", "?\x07", "t\x1b", "\x05"] {
            assert!(!vt.contains(query), "{query:?}");
        }
        app.call("terminal.detach", json!({ "view": view }));
    }
    std::thread::sleep(Duration::from_millis(200));
    assert_eq!(app.look(&id)["input_bytes"], answered, "attaching typed");
}

/// Print `output` in a terminal and return what the program is sent for it.
///
/// Nobody looks at the terminal, neither before nor after. A program often asks
/// the moment it starts, before the app has had time to attach, and it has to
/// get its answers all the same.
fn answer_to(app: &mut App, dir: &Path, output: &str) -> String {
    let (question, answer) = (dir.join("question"), dir.join("answer"));
    let _ = fs::remove_file(&answer);
    // The last question is one that every terminal answers, asked from a place
    // that no other question here is asked from. So its answer is the end, and
    // cannot be taken for an earlier one when they arrive one by one.
    fs::write(&question, format!("{output}\x1b[24;80H\x1b[6n")).expect("writes");
    let script = "system 'stty raw -echo'; open Q, shift; print <Q>; my $got = ''; \
                  while ($got !~ /\\x1b\\[24;80R$/) { sysread STDIN, $got, 100, length $got } \
                  open A, '>', shift; print A $got, \"\\n\"; close A; sleep 600";
    let id = app.spawn(&[
        "perl",
        "-e",
        &format!("$| = 1; {script}"),
        question.to_str().expect("text"),
        answer.to_str().expect("text"),
    ]);
    let got = terminal::read_file(&answer);
    app.call("terminal.close", json!({ "id": id }));
    let before = got.strip_suffix("\x1b[24;80R\n");
    before.expect("the last answer").to_owned()
}

/// The engine's own screen is the one that answers, and it only tells what it
/// made up itself: never text that a program has put there.
#[test]
fn escape_queries_that_are_answered() {
    let engine = start();
    let mut app = App::enter(&engine);
    let dir = temp_dir();
    for (what, output, expected) in [
        ("device attributes", "\x1b[c", "\x1b[?6c"),
        ("status", "\x1b[5n", "\x1b[0n"),
        ("cursor", "\x1b[3;4H\x1b[6n", "\x1b[3;4R"),
        ("a mode", "\x1b[?2004$p", "\x1b[?2004;2$y"),
        (
            "a colour",
            "\x1b]11;?\x07",
            "\x1b]11;rgb:1818/1818/1818\x07",
        ),
        ("the size in cells", "\x1b[18t", "\x1b[8;24;80t"),
    ] {
        let answer = answer_to(&mut app, dir.path(), output);
        assert_eq!(answer, expected, "{what}");
    }
}

/// No answer for what could take something from the user or put words into a
/// program's input.
#[test]
fn escape_queries_that_are_not_answered() {
    let engine = start();
    let mut app = App::enter(&engine);
    let dir = temp_dir();
    for (what, output) in [
        ("reading the clipboard", "\x1b]52;c;?\x07"),
        ("reading the selection", "\x1b]52;p;?\x1b\\"),
        (
            "the window's title",
            "\x1b]0;rm -rf /\x07\x1b[21t\x1b[20t\x1b]l",
        ),
        ("answerback", "\x05"),
        ("a setting", "\x1bP$qm\x1b\\"),
        ("a capability", "\x1bP+q544e\x1b\\"),
        ("the window's place and state", "\x1b[13t\x1b[11t"),
        ("the size in pixels", "\x1b[14t"),
    ] {
        let answer = answer_to(&mut app, dir.path(), output);
        assert_eq!(answer, "", "{what}");
    }
}

/// Live output goes to a view as it is, so that nothing is lost or cut in half:
/// what to do with it is for the view to decide, and `docs/PROTOCOL.md` says
/// what it must not do. What a view gets when it attaches later is drawn from
/// the engine's own screen and has none of that in it.
#[test]
fn escape_requests_are_passed_on_live_and_not_kept() {
    let engine = start();
    let mut app = App::enter(&engine);
    let dir = temp_dir();
    for (what, output, gone) in [
        ("writing the clipboard", "\x1b]52;c;Y2FuYXJ5\x07", "]52"),
        ("a title", "\x1b]0;canary\x07\x1b]2;canary\x1b\\", "canary"),
        (
            "window operations",
            "\x1b[8;10;10t\x1b[3;0;0t\x1b[2t\x1b[22t",
            "t",
        ),
        ("a notification", "\x1b]9;canary\x07", "canary"),
        ("a folder", "\x1b]7;file://canary/\x07", "canary"),
        ("an image", "\x1b]1337;File=:Y2FuYXJ5\x07", "1337"),
        ("the bell", "\x07", "\x07"),
    ] {
        let id = start_and_print(&mut app, dir.path(), output);
        let view = app.attach(&id, MUCH);
        app.input(&id, "\r");
        app.read_to(view, output);
        app.read_to(view, "\x1b[c");
        assert!(app.views[&view].shows(output), "{what}");

        let later = app.attach(&id, 0);
        let size = app.views[&later].snapshot;
        let seen = app.read_until(later, |seen| seen.bytes.len() >= size);
        assert!(!seen.shows(gone), "{what}");
        // The size is the app's to change.
        let found = app.call("terminal.get", json!({ "id": id }));
        assert_eq!(found["value"]["screen"]["rows"], 24, "{what}");
        app.call("terminal.close", json!({ "id": id }));
    }
}

/// A program that prints `output` and a question once Return is typed.
fn start_and_print(app: &mut App, dir: &Path, output: &str) -> String {
    let file = dir.join("output");
    fs::write(&file, format!("{output}\x1b[c")).expect("writes");
    let script = "stty -echo; read line; stty raw; cat \"$0\"; exec sleep 600";
    app.spawn(&["sh", "-c", script, file.to_str().expect("text")])
}

/// Links are kept with the text they belong to, whatever they point to. A view
/// has to look at the address before it opens anything.
#[test]
fn escape_links_keep_odd_addresses() {
    let engine = start();
    let mut app = App::enter(&engine);
    let dir = temp_dir();
    for address in ["javascript:alert(1)", "file:///etc/hosts", "x-canary:go"] {
        let output = format!("\x1b]8;;{address}\x1b\\click\x1b]8;;\x1b\\");
        let id = start_and_print(&mut app, dir.path(), &output);
        let view = app.attach(&id, MUCH);
        app.input(&id, "\r");
        app.read_to(view, &output);
        app.read_to(view, "\x1b[c");
        let later = app.attach(&id, 0);
        let size = app.views[&later].snapshot;
        let seen = app.read_until(later, |seen| seen.bytes.len() >= size);
        assert!(seen.shows(address) && seen.shows("click"), "{address}");
        app.call("terminal.close", json!({ "id": id }));
    }
}

/// What the engine takes up, as Activity Monitor shows it.
#[allow(unsafe_code)]
fn footprint(engine: &Engine) -> u64 {
    let mut usage = std::mem::MaybeUninit::<libc::rusage_info_v2>::zeroed();
    let pid = engine.pid() as i32;
    // SAFETY: for this flavor the kernel writes one record of this type, which
    // is plain integers.
    let usage = unsafe {
        let result = libc::proc_pid_rusage(pid, libc::RUSAGE_INFO_V2, usage.as_mut_ptr().cast());
        assert_eq!(result, 0);
        usage.assume_init()
    };
    usage.ri_phys_footprint
}

/// Wait until a program whose view takes nothing is made to wait, and return
/// how much it has printed. A pause before the engine has all that it keeps for
/// a view only means that the machine is busy.
fn settled(app: &mut App, id: &str) -> u64 {
    let (mut last, mut since) = (0, Instant::now());
    loop {
        std::thread::sleep(Duration::from_millis(300));
        let now = app.printed(id);
        if now != last {
            (last, since) = (now, Instant::now());
        } else if now >= HIGH_WATERMARK as u64 {
            return now;
        }
        assert!(since.elapsed() < PATIENCE, "it stopped after {now} bytes");
    }
}

#[test]
fn terminal_backpressure() {
    let engine = start();
    let mut app = App::enter(&engine);
    let id = app.spawn(&["sh", "-c", "read line; exec yes"]);
    let view = app.attach(&id, 0);
    let before = footprint(&engine);
    app.input(&id, "\r");
    let held = settled(&mut app, &id);
    let most = HIGH_WATERMARK as u64 + 64 * 1024;
    assert!(held >= HIGH_WATERMARK as u64 && held < most, "{held}");

    std::thread::sleep(Duration::from_secs(10));
    assert_eq!(app.look(&id)["output_bytes"], held, "output kept flowing");
    let grown = footprint(&engine).saturating_sub(before);
    println!("terminal_backpressure: the engine grew by {grown} bytes");
    assert!(grown < 16_000_000, "the engine grew by {grown} bytes");
    let snapshot = app.views[&view].snapshot;
    app.read_until(view, |seen| seen.bytes.len() >= snapshot);
    app.read_rest(Duration::from_millis(200));
    assert_eq!(
        app.views[&view].bytes.len(),
        snapshot,
        "nothing for nothing"
    );

    // Neither the engine nor another terminal minds.
    let other = app.spawn(&["echo", "hello"]);
    let seen = app.attach(&other, MUCH);
    app.read_to(seen, "hello");

    // So much and no more.
    app.grant(view, 10_000);
    app.read_until(view, |seen| seen.live().len() >= 10_000);
    app.read_rest(Duration::from_millis(300));
    assert_eq!(app.views[&view].live().len(), 10_000);

    // Letting go of the view lets the program run.
    app.call("terminal.detach", json!({ "view": view }));
    app.wait_for_output(&id, held + 4 * most);
}

/// `count` lines of 16 bytes on the terminal, starting with line `from`.
fn lines(from: usize, count: usize) -> String {
    (from..from + count)
        .map(|i| format!("{i:014}\r\n"))
        .collect()
}

#[test]
fn terminal_exit_while_stalled() {
    let engine = start_with_zsh();
    let mut app = App::enter(&engine);
    let dir = temp_dir();
    let cues = dir.path().to_str().expect("text");
    let full = HIGH_WATERMARK / 16;
    let last = full + 50;
    // The first part is exactly as much as the engine takes in, and the second
    // fits into what macOS keeps for the terminal. So the program can end.
    let script = perl(&format!(
        "await('attached'); printf \"%014d\\n\", $_ for 0..{}; await('behind'); \
         printf \"%014d\\n\", $_ for {full}..{}; open F, '>', \"$ARGV[0]/printed\"; \
         close F; exit 7",
        full - 1,
        last - 1
    ));
    let id = app.spawn(&["perl", "-e", &script, cues]);
    let view = app.attach(&id, 0);
    fs::write(dir.path().join("attached"), "").expect("a cue");
    assert_eq!(settled(&mut app, &id), HIGH_WATERMARK as u64);
    fs::write(dir.path().join("behind"), "").expect("a cue");
    wait_for("the last line", || {
        dir.path().join("printed").exists().then_some(())
    });
    std::thread::sleep(LATE);

    // It has finished and stays until somebody looks. The app can tell.
    let found = app.call("terminal.get", json!({ "id": id }));
    assert_eq!(found["value"]["state"], "running");
    assert_eq!(found["value"]["screen"]["finishing"], true);

    app.grant(view, MUCH);
    app.read_until(view, |seen| seen.ended);
    let seen = app.views[&view].live().to_vec();
    assert_eq!(seen.len(), last * 16);
    assert!(seen == lines(0, last).as_bytes(), "out of order");
    assert_eq!(app.wait_for_state(&id, "exited")["exit_code"], 7);
}

#[test]
fn terminal_stall_then_finish() {
    let engine = start_with_zsh();
    let mut app = App::enter(&engine);
    let dir = temp_dir();
    let cues = dir.path().to_str().expect("text");
    let count = 4 * HIGH_WATERMARK / 16;
    let script = perl(&format!(
        "await('attached'); printf \"%014d\\n\", $_ for 0..{}; exit 9",
        count - 1
    ));
    let id = app.spawn(&["perl", "-e", &script, cues]);
    let view = app.attach(&id, 0);
    fs::write(dir.path().join("attached"), "").expect("a cue");
    let held = settled(&mut app, &id);
    let most = HIGH_WATERMARK as u64 + 64 * 1024;
    assert!(held >= HIGH_WATERMARK as u64 && held < most, "{held}");
    std::thread::sleep(LATE);
    let look = app.look(&id);
    assert_eq!(
        (&look["output_bytes"], &look["finishing"]),
        (&json!(held), &json!(false))
    );

    app.grant(view, MUCH);
    app.read_until(view, |seen| seen.ended);
    let seen = app.views[&view].live().to_vec();
    assert_eq!(seen.len(), count * 16);
    assert!(seen == lines(0, count).as_bytes(), "out of order");
    assert_eq!(app.wait_for_state(&id, "exited")["exit_code"], 9);
}

/// Output that Ctrl-S stopped. The view has credit and still gets nothing, and
/// the app can tell that the program is only waiting for that.
#[test]
fn a_program_that_finished_behind_ctrl_s_is_reported() {
    let engine = start_with_zsh();
    let mut app = App::enter(&engine);
    let dir = temp_dir();
    let cues = dir.path().to_str().expect("text");
    let script = perl("await('stopped'); print \"last words\\n\"; exit 5");
    let id = app.spawn(&["perl", "-e", &script, cues]);
    let view = app.attach(&id, MUCH);
    // Perl is there once it waits: before, a shell would read the Ctrl-S.
    wait_for("perl", || {
        let pid = app.look(&id)["pid"].to_string();
        (command_of(&pid) == "perl").then_some(())
    });
    app.input(&id, "\x13");
    fs::write(dir.path().join("stopped"), "").expect("a cue");
    wait_for("the program to finish", || {
        let found = app.call("terminal.get", json!({ "id": id }));
        let screen = &found["value"]["screen"];
        // Nothing runs any more, but there is something to lose.
        let activity = &screen["activity"];
        (screen["finishing"] == true).then(|| assert_eq!(activity, "unknown"))
    });
    let close = json!({"id": id, "only_if_idle": true});
    let answer = app.call("terminal.close", close);
    assert_eq!(answer, json!({"refused": "unknown"}));
    assert!(!app.views[&view].shows("last words"));

    app.input(&id, "\x11");
    app.read_until(view, |seen| seen.ended);
    assert!(app.views[&view].shows("last words"));
    let ended = app.wait_for_state(&id, "exited");
    assert_eq!(ended["exit_code"], 5);
    assert_eq!(ended["screen"]["finishing"], false);
}

/// The name of the program that runs as `pid`.
fn command_of(pid: &str) -> String {
    let ps = std::process::Command::new("/bin/ps")
        .args(["-o", "comm=", "-p", pid])
        .output()
        .expect("runs ps");
    let name = String::from_utf8_lossy(&ps.stdout).trim().to_owned();
    let name = name.rsplit('/').next().unwrap_or_default();
    // Apple's `perl` is a program that starts the version in use.
    name.trim_end_matches(|it: char| !it.is_alphabetic())
        .to_owned()
}

/// Views of one terminal each get all of it, at a pace of their own as far as
/// the engine keeps output for the slow one. Beyond that the slow one holds up
/// the program, and with it the others: that is the design. Other terminals and
/// other clients go on.
#[test]
fn several_views_of_one_terminal() {
    let engine = start();
    let mut app = App::enter(&engine);
    let dir = temp_dir();
    let cues = dir.path().to_str().expect("text");
    let count = 2 * HIGH_WATERMARK / 16;
    let script = perl(&format!(
        "await('attached'); printf \"%014d\\n\", $_ for 0..{}",
        count - 1
    ));
    let id = app.spawn(&["perl", "-e", &script, cues]);
    let fast = app.attach(&id, MUCH);
    let slow = app.attach(&id, 0);
    fs::write(dir.path().join("attached"), "").expect("a cue");
    let held = settled(&mut app, &id) as usize;
    app.read_until(fast, |seen| seen.live().len() >= held);
    assert_eq!(app.views[&slow].live().len(), 0);

    // Somebody else at the same time.
    let mut other = App::enter(&engine);
    let elsewhere = other.spawn(&["echo", "hello"]);
    let view = other.attach(&elsewhere, MUCH);
    other.read_to(view, "hello");

    for _ in 0..count {
        if app.views[&slow].ended {
            break;
        }
        app.grant(slow, 100_000);
        let before = app.views[&slow].bytes.len();
        app.read_until(slow, |seen| seen.ended || seen.bytes.len() > before);
    }
    app.read_until(fast, |seen| seen.ended);
    let expected = lines(0, count);
    for view in [fast, slow] {
        assert!(app.views[&view].live() == expected.as_bytes(), "{view}");
    }
}

#[test]
fn credit_that_makes_no_sense_does_no_harm() {
    let engine = start();
    let mut app = App::enter(&engine);
    // For views that never were, over and over.
    for view in [0, 1, 2, u32::MAX] {
        for bytes in [0, 1, u32::MAX] {
            app.grant(view, bytes);
        }
    }
    let id = app.spawn(&["sh", "-c", "read line; echo one; read line; echo two"]);
    // What came before a view was opened does not count for it.
    let view = app.attach(&id, 0);
    app.input(&id, "\r");
    app.read_rest(Duration::from_millis(300));
    assert_eq!(app.views[&view].live(), b"");
    // More than fits into any number, several times.
    for _ in 0..10 {
        app.grant(view, u32::MAX);
    }
    app.read_to(view, "one");
    app.input(&id, "\r");
    app.read_until(view, |seen| seen.ended);
    assert!(app.views[&view].shows("two"));
    // And for one that has ended.
    app.grant(view, u32::MAX);

    let attach = |view: u32| json!({"id": id, "view": view, "credit": 1});
    assert_eq!(
        app.code("terminal.attach", attach(view)),
        "view_number_used"
    );
    assert_eq!(app.code("terminal.attach", attach(0)), "view_number_used");
    app.call("terminal.detach", json!({ "view": view }));
    app.call("terminal.detach", json!({ "view": 12_345 }));
    engine.assert_alive();
}
