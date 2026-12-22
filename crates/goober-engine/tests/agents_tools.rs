//! Which coding tools are there, where, and what the user has to do about them.
//! With stand-ins in a made-up home folder; see `agents/mod.rs`.

mod agents;
mod codex;
mod common;
mod delivery;
mod projws;
mod workspace;

use std::fs;
use std::os::unix::fs::{PermissionsExt, symlink};
use std::path::{Path, PathBuf};

use agents::Yard;
use goober_agents::codex::{EVENTS, hook_command};
use serde_json::{Value, json};
use workspace::App;

fn check(yard: &mut Yard, tool: &str) -> Value {
    yard.scene
        .app
        .call("coding_tool.check", json!({"tool": tool}))
}

fn check_refused(yard: &mut Yard, tool: &str) -> String {
    yard.scene
        .app
        .code("coding_tool.check", json!({"tool": tool}))
}

/// The code of the refusal. Null when it was taken.
fn set_path(yard: &mut Yard, tool: &str, path: impl Into<Value>) -> Value {
    let params = json!({"tool": tool, "path": path.into()});
    let answer = yard.scene.app.ask("coding_tool.set_path", params);
    answer["error"]["code"].clone()
}

fn stored(yard: &mut Yard, tool: &str) -> Value {
    let key = format!("tools.{tool}.path");
    let settings = yard
        .scene
        .app
        .value("settings.get", json!({ "keys": [key] }));
    settings[&key].clone()
}

fn text(path: &Path) -> String {
    path.to_str().expect("text").to_owned()
}

/// A program that says so in a file when somebody starts it.
fn telltale(yard: &Yard, path: &Path) -> PathBuf {
    let told = yard.home().join("it-was-started");
    fs::create_dir_all(path.parent().expect("a parent")).expect("creates");
    fs::write(path, format!("#!/bin/sh\necho x >> '{}'\n", text(&told))).expect("writes");
    fs::set_permissions(path, fs::Permissions::from_mode(0o755)).expect("may run");
    told
}

/// Each tool with where the shell finds it, and whether Goober can start it.
#[test]
fn a_tool_is_found_with_its_place_and_version() {
    let mut yard = Yard::new();
    codex::install(&yard.home().join("bin/codex"));
    // What start-up files print comes before the answers.
    let start = yard.home().join(".zprofile");
    let mut lines = fs::read_to_string(&start).expect("reads");
    lines.push_str("echo 'Good morning'\necho /somewhere/else/claude\n");
    // Somebody's short name for a command is no program.
    lines.push_str("alias codex='/nowhere/codex --fast'\n");
    fs::write(&start, lines).expect("writes");

    let home = yard.home();
    let expected = |tool: &str, version: &str, oldest: &str| {
        json!({
            "version": version, "too_old": false, "oldest": oldest, "unsupported": false,
            "path": home.join("bin").join(tool), "at_path": false,
        })
    };
    assert_eq!(
        check(&mut yard, "claude"),
        expected("claude", "2.1.348", "2.1.335")
    );
    assert_eq!(
        check(&mut yard, "codex"),
        expected("codex", "0.179.0", "0.179.0")
    );

    // One that is too old is not asked for more.
    let asked = |yard: &Yard| {
        let asked = fs::read_to_string(yard.home().join("asked-help"));
        asked.unwrap_or_default().lines().count()
    };
    assert_eq!(asked(&yard), 1);
    codex::say(&yard, "version", "codex-cli 0.150.0\n");
    let old = check(&mut yard, "codex");
    assert_eq!(
        (&old["version"], &old["too_old"], &old["unsupported"]),
        (&json!("0.150.0"), &json!(true), &json!(false))
    );
    assert_eq!(asked(&yard), 1);

    // One that is new and has let go of what Goober needs.
    codex::say(&yard, "version", "codex-cli 3.0.0\n");
    codex::say(&yard, "help", "Usage: codex <COMMAND>\n");
    let other = check(&mut yard, "codex");
    assert_eq!(
        (&other["too_old"], &other["unsupported"]),
        (&json!(false), &json!(true))
    );
    assert_eq!(codex::started(&yard), 0, "nothing was started for this");
}

/// `tools_screen_picker`: the setting takes the path of a program that can be the
/// tool, and says what is wrong with anything else. Nothing that is refused is
/// ever started.
#[test]
fn a_path_that_is_no_program_is_refused() {
    let mut yard = Yard::without_tool();
    let home = yard.home();
    let plain = home.join("claude.txt");
    fs::write(&plain, "not a program").expect("writes");
    let app = home.join("claude.app");
    fs::create_dir(&app).expect("creates");
    let gone = home.join("claude-link");
    symlink(home.join("nothing"), &gone).expect("links");
    let harmful = home.join("restart the Mac");
    let told = telltale(&yard, &harmful);
    let shouted = home.join("other").join("Claude");
    telltale(&yard, &shouted);
    for (path, code) in [
        (text(&home.join("claude-1")), "coding_tool_path_missing"),
        (text(&gone), "coding_tool_path_missing"),
        (format!("'{}'", text(&plain)), "coding_tool_path_invalid"),
        ("bin/claude".to_owned(), "coding_tool_path_invalid"),
        ("claude".to_owned(), "coding_tool_path_invalid"),
        ("~".to_owned(), "coding_tool_path_invalid"),
        ("~root/claude".to_owned(), "coding_tool_path_invalid"),
        (
            "/tmp/claude\n/bin/sh".to_owned(),
            "coding_tool_path_invalid",
        ),
        ("/tmp/claude\0".to_owned(), "coding_tool_path_invalid"),
        ("/claude".repeat(300), "coding_tool_path_invalid"),
        (text(&home), "coding_tool_path_folder"),
        (text(&app), "coding_tool_path_folder"),
        (text(&plain), "coding_tool_path_not_program"),
        ("/dev/null".to_owned(), "coding_tool_path_not_program"),
        (text(&harmful), "coding_tool_path_other_program"),
        (text(&shouted), "coding_tool_path_other_program"),
        ("/bin/sh".to_owned(), "coding_tool_path_other_program"),
        ("/sbin/reboot".to_owned(), "coding_tool_path_other_program"),
    ] {
        assert_eq!(set_path(&mut yard, "claude", &*path), code, "{path:?}");
        assert_eq!(stored(&mut yard, "claude"), Value::Null, "{path:?}");
        assert_eq!(check_refused(&mut yard, "claude"), "coding_tool_not_found");
    }
    assert!(!told.exists(), "what was refused was started");

    // Each tool has a path of its own, and one is not taken for the other.
    let path = home.join("else where/claude");
    yard.install(&path);
    assert_eq!(
        set_path(&mut yard, "codex", text(&path)),
        "coding_tool_path_other_program"
    );
}

/// Spaces, quotes, dollars and semicolons in a path are characters of a name. No
/// shell reads them.
#[test]
fn a_path_reaches_the_program_as_it_is() {
    let mut yard = Yard::without_tool();
    let told = telltale(&yard, &yard.home().join("bin/oops"));
    let odd = "it's \"my\" $(oops) `oops`; oops & $HOME";
    let path = yard.home().join(odd).join("claude");
    yard.install(&path);
    assert_eq!(set_path(&mut yard, "claude", text(&path)), Value::Null);
    let found = check(&mut yard, "claude");
    assert_eq!(found["path"], json!(path));
    assert_eq!(found["at_path"], true);
    let (run, _tool) = yard.start(json!({}));
    yard.until(&run, "idle");
    yard.park(&run);
    assert!(!told.exists(), "a shell read the path");

    // The home folder in its short form is written out when it is set.
    let short = format!("~/{odd}/claude");
    assert_eq!(set_path(&mut yard, "claude", Value::Null), Value::Null);
    assert_eq!(stored(&mut yard, "claude"), Value::Null);
    assert_eq!(set_path(&mut yard, "claude", short), Value::Null);
    let real = PathBuf::from(stored(&mut yard, "claude").as_str().expect("a path"));
    assert!(real.is_absolute());
    assert_eq!(
        fs::canonicalize(real).expect("there"),
        fs::canonicalize(&path).expect("there")
    );
}

/// The file is looked at again each time, whatever it was when it was set.
#[test]
fn a_path_that_leads_elsewhere_by_now() {
    let mut yard = Yard::without_tool();
    let real = yard.home().join("versions/2.1.348");
    yard.install(&real);
    // As installers do it: a link that stays, to a file that changes.
    let path = yard.home().join("apps/claude");
    fs::create_dir_all(path.parent().expect("a parent")).expect("creates");
    symlink(&real, &path).expect("links");
    assert_eq!(set_path(&mut yard, "claude", text(&path)), Value::Null);
    assert_eq!(check(&mut yard, "claude")["path"], json!(path));

    // It is not there, then a folder, and then no program.
    let is_gone = |yard: &mut Yard, what: &str| {
        assert_eq!(check_refused(yard, "claude"), "coding_tool_not_found");
        let code = yard.start_refused(json!({}));
        assert_eq!(code, "coding_tool_not_found", "{what}");
    };
    fs::remove_file(&real).expect("removes");
    is_gone(&mut yard, "nothing");
    fs::create_dir(&real).expect("creates");
    is_gone(&mut yard, "a folder");
    fs::remove_dir(&real).expect("removes");
    fs::write(&real, "text").expect("writes");
    is_gone(&mut yard, "no program");

    // Something else: it is asked for its version, and gets nothing to do.
    fs::remove_file(&real).expect("removes");
    fs::write(
        &real,
        "#!/bin/sh\necho \"$@\" >> \"$HOME/got\"\necho 9.9.9\n",
    )
    .expect("writes");
    fs::set_permissions(&real, fs::Permissions::from_mode(0o755)).expect("may run");
    assert_eq!(check_refused(&mut yard, "claude"), "coding_tool_silent");
    let code = yard.start_refused(json!({"brief": "secret plans"}));
    assert_eq!(code, "coding_tool_silent");
    let got = fs::read_to_string(yard.home().join("got")).expect("reads");
    assert_eq!(got, "--version\n--version\n");

    // The setting stays, so it works again when the file is back.
    fs::remove_file(&real).expect("removes");
    yard.install(&real);
    assert_eq!(check(&mut yard, "claude")["at_path"], true);
}

/// The two that can keep silent are told apart: the user's shell, which never
/// gets to look, and a tool that is there.
#[test]
fn a_shell_that_hangs_and_a_tool_that_says_nothing() {
    let mut yard = Yard::new();
    let tool = yard.home().join("bin/claude");
    // A program that it needs is missing, as with Node.
    fs::write(&tool, "#!/nowhere/node\n").expect("writes");
    assert_eq!(check_refused(&mut yard, "claude"), "coding_tool_silent");
    fs::write(&tool, "#!/usr/bin/env nothing-like-node\n").expect("writes");
    assert_eq!(check_refused(&mut yard, "claude"), "coding_tool_silent");
    // It does not stop.
    fs::write(&tool, "#!/bin/sh\nexec /usr/bin/yes 2.1.348\n").expect("writes");
    assert_eq!(check_refused(&mut yard, "claude"), "coding_tool_silent");

    // Whatever is there, a shell that never gets to it is the reason. It does
    // not end by itself, so it does not matter how long this waits.
    yard.install(&tool);
    let start = yard.home().join(".zprofile");
    let lines = fs::read_to_string(&start).expect("reads");
    fs::write(&start, format!("{lines}/bin/sleep 600\n")).expect("writes");
    yard.waits(json!({"version_ms": 300}));
    for tool in ["claude", "codex"] {
        assert_eq!(check_refused(&mut yard, tool), "login_shell_silent");
    }
    assert_eq!(yard.asked(), 0);
}

/// `codex_trust_guide`: what the user is shown to compare with is what the tool
/// got, and the answer says whether the last run has reported.
#[test]
fn the_hooks_to_trust_are_those_that_are_passed() {
    let mut yard = codex::yard();
    let ask = |yard: &mut Yard, tool: &str| {
        yard.scene
            .app
            .call("coding_tool.hooks", json!({"tool": tool}))
    };
    let nothing =
        json!({"to_trust": [], "begins": null, "by_hand": null, "last_run_reported": null});
    assert_eq!(ask(&mut yard, "claude"), nothing);
    let other = json!({"tool": "vim"});
    let code = yard.scene.app.code("coding_tool.hooks", other);
    assert_eq!(code, "coding_tool_unknown");

    let odd = yard.home().join("Ann's \"apps\"/goober-hook");
    fs::create_dir_all(odd.parent().expect("a parent")).expect("creates");
    fs::copy(agents::hook_program(), &odd).expect("copies");
    yard.waits(json!({}));
    yard.scene.app.call("test.agents", json!({"hook": odd}));

    let shown = ask(&mut yard, "codex");
    assert_eq!(shown["last_run_reported"], Value::Null);
    let commands = shown["to_trust"].as_array().expect("a list");
    assert_eq!(commands.len(), EVENTS.len());
    let begins = shown["begins"].as_str().expect("text");
    assert!(begins.ends_with("goober-hook' --tool codex"), "{begins}");

    let (run, mut tool) = yard.start(json!({}));
    for ((event, _), it) in EVENTS.into_iter().zip(commands) {
        assert_eq!(it["event"], event);
        assert_eq!(it["command"], hook_command(&odd, event));
        assert_eq!(it["command"], format!("{begins} {event}"));
        assert_eq!(it["command"], tool.call["hooks"][event], "what it got");
        let line = format!("[[hooks.{event}]]");
        assert!(
            shown["by_hand"]
                .as_str()
                .is_some_and(|it| it.contains(&line))
        );
    }
    // It has not reported: nobody has trusted anything.
    assert_eq!(ask(&mut yard, "codex")["last_run_reported"], false);
    codex::quit(&mut yard, &run, &mut tool);
    assert_eq!(ask(&mut yard, "codex")["last_run_reported"], false);

    codex::trust(&yard);
    let (run, mut tool) = yard.start(json!({}));
    codex::first_turn(&mut yard, &run, &mut tool);
    assert_eq!(ask(&mut yard, "codex")["last_run_reported"], true);
    codex::quit(&mut yard, &run, &mut tool);
    assert_eq!(ask(&mut yard, "codex")["last_run_reported"], true);

    // The next one says nothing again.
    fs::remove_file(yard.home().join("trusted")).expect("removes");
    let (run, mut tool) = yard.start(json!({}));
    codex::quit(&mut yard, &run, &mut tool);
    assert_eq!(ask(&mut yard, "codex")["last_run_reported"], false);
}
