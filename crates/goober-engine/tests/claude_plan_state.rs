//! Whether agents can answer with the user's Claude plan: what the app is told
//! about the program that they have, and how it is signed in.

mod chat;
mod claude_plan;
mod common;
mod delivery;
mod workspace;

use std::collections::{BTreeMap, BTreeSet};
use std::fs::{self, Permissions};
use std::os::unix::fs::PermissionsExt;

use claude_plan::{OLDEST, Stand, is_there, lines, make_program, signed_in};
use common::{is_of_the_claude_plan, wait_for};
use goober_engine::describe_protocol;
use serde_json::{Value, json};
use workspace::{App, Canary, files_with};

/// Goes on until somebody ends it, and does not mind being asked to.
const HANGS: &str = "trap '' TERM\nwhile :; do /bin/sleep 1; done\n";

fn tool(stand: &mut Stand) -> String {
    let state = stand.state();
    let tool = state["tool"].as_str().expect("a word");
    if tool != "ready" {
        assert_eq!([&state["sign_in"], &state["plan"]], [&Value::Null; 2]);
    }
    tool.to_owned()
}

#[test]
fn there_and_signed_in() {
    let mut stand = Stand::new();
    let expected = json!({
        "enabled": false, "tool": "ready", "version": OLDEST, "oldest": OLDEST,
        "sign_in": "plan", "plan": "max", "used_up": null,
    });
    assert_eq!(stand.state(), expected);
    assert_eq!(stand.starts(), ["--version", "auth status"]);
    // It is the same file, so its version is not asked again. The sign-in is.
    stand.say("status", &signed_in("pro").to_string());
    stand.turn(true);
    let state = stand.state();
    assert_eq!(
        (&state["enabled"], &state["plan"]),
        (&json!(true), &json!("pro"))
    );
    assert_eq!(stand.starts(), ["--version", "auth status", "auth status"]);
    stand.turn(false);
    assert_eq!(stand.state()["enabled"], false);
    let key = "providers.claude_plan.enabled";
    let of_key = json!({"key": key, "value": true});
    assert_eq!(stand.app.code("settings.set", of_key), "setting_user_only");
}

#[test]
fn how_it_is_signed_in() {
    let mut stand = Stand::new();
    let with = |name: &str, value: Value| {
        let mut said = signed_in("team");
        said[name] = value;
        said.to_string()
    };
    for (said, code, sign_in, plan) in [
        (
            signed_in("enterprise").to_string(),
            0,
            "plan",
            json!("enterprise"),
        ),
        (signed_in("ultra").to_string(), 0, "plan", json!("ultra")),
        // Goober can't name it, and agents answer with it all the same.
        (signed_in("mega").to_string(), 0, "plan", Value::Null),
        (
            with("subscriptionType", Value::Null),
            0,
            "plan",
            Value::Null,
        ),
        (with("loggedIn", json!(false)), 1, "none", Value::Null),
        (with("authMethod", json!("api_key")), 0, "key", Value::Null),
        (
            with("authMethod", json!("api_key_helper")),
            0,
            "key",
            Value::Null,
        ),
        (
            with("authMethod", json!("oauth_token")),
            0,
            "other",
            Value::Null,
        ),
        (
            with("authMethod", json!("third_party")),
            0,
            "other",
            Value::Null,
        ),
        (
            with("authMethod", json!("a_new_one")),
            0,
            "unknown",
            Value::Null,
        ),
        (
            "Signed in as someone@example.com".to_owned(),
            0,
            "unknown",
            Value::Null,
        ),
        ("{}".to_owned(), 0, "unknown", Value::Null),
        (String::new(), 0, "unknown", Value::Null),
        // Something went wrong, whatever it has printed.
        (signed_in("max").to_string(), 2, "unknown", Value::Null),
        ("x".repeat(20_000), 0, "unknown", Value::Null),
    ] {
        stand.say("status", &said);
        stand.say("status.exit", &code.to_string());
        let state = stand.state();
        assert_eq!(state["tool"], "ready");
        assert_eq!(
            (&state["sign_in"], &state["plan"]),
            (&json!(sign_in), &plan),
            "{said}"
        );
    }
    stand.say("status.sh", HANGS);
    stand.set_up(json!({"answer_ms": 300}));
    let state = stand.state();
    // Which of the two did not answer depends on how busy this Mac is.
    assert!(state["sign_in"] == "unknown" || state["tool"] == "silent");
    let last = *stand.pids().last().expect("one");
    wait_for("the end of it", || (!is_there(last)).then_some(()));
}

#[test]
fn which_one_is_used() {
    let mut stand = Stand::new();
    // Nowhere, and something with that name that cannot be started.
    stand.set_up(json!({"folders": []}));
    assert_eq!(tool(&mut stand), "missing");
    let [empty, other] = ["empty", "other"].map(|it| stand.path(it));
    make_program(&empty.join("claude"), "#!/bin/sh\n");
    fs::set_permissions(empty.join("claude"), Permissions::from_mode(0o644)).expect("sets");
    stand.set_up(json!({"folders": [&empty, stand.path("nowhere")]}));
    assert_eq!(tool(&mut stand), "missing");
    assert_eq!(stand.starts(), [""; 0]);

    stand.set_up(json!({}));
    for (said, tool, version) in [
        ("2.1.357 (Name)", "too_old", json!("2.1.357")),
        ("1.9.999", "too_old", json!("1.9.999")),
        ("2.1", "silent", Value::Null),
        ("Name 2.1.358", "silent", Value::Null),
        ("", "silent", Value::Null),
        ("2.2.0-beta.1", "ready", json!("2.2.0")),
    ] {
        stand.say("version", said);
        let state = stand.state();
        assert_eq!(
            (&state["tool"], &state["version"]),
            (&json!(tool), &version),
            "{said}"
        );
    }

    // The first that can be used, whatever is before it. Without one, what comes
    // closest counts.
    make_program(&other.join("claude"), "#!/bin/sh\necho 1.0.0\n");
    let bin = stand.path("bin");
    stand.set_up(json!({"folders": [&empty, &other, &bin]}));
    assert_eq!(stand.state()["version"], "2.2.0");
    fs::remove_file(bin.join("claude")).expect("is there");
    let state = stand.state();
    assert_eq!(
        (&state["tool"], &state["version"]),
        (&json!("too_old"), &json!("1.0.0"))
    );
}

#[test]
fn it_never_answers() {
    let mut stand = Stand::new();
    stand.say("version.sh", HANGS);
    stand.set_up(json!({"answer_ms": 300}));
    assert_eq!(tool(&mut stand), "silent");
    for pid in stand.pids() {
        wait_for("the end of it", || (!is_there(pid)).then_some(()));
    }
}

/// Whoever can change the program or a folder on the way to it decides what
/// Goober starts.
#[test]
fn somebody_else_can_change_it() {
    let mut stand = Stand::new();
    let program = stand.path("first/claude");
    for (path, mode) in [
        (program.clone(), 0o757),
        (program.clone(), 0o775),
        (stand.path("first"), 0o777),
    ] {
        let before = fs::metadata(&path).expect("is there").permissions();
        fs::set_permissions(&path, Permissions::from_mode(mode)).expect("sets");
        assert_eq!(tool(&mut stand), "not_safe", "{mode:o}");
        fs::set_permissions(&path, before).expect("sets");
    }
    assert_eq!(stand.starts(), [""; 0]);
    assert_eq!(tool(&mut stand), "ready");
}

/// The program of macOS decides that, and a script is not signed by anybody. It is
/// not even started to ask for its version.
#[test]
fn it_is_not_the_real_one() {
    let mut stand = Stand::new();
    stand.set_up(json!({"signed": true}));
    let state = stand.state();
    assert_eq!(
        (&state["tool"], &state["version"]),
        (&json!("not_original"), &Value::Null)
    );
    assert_eq!(stand.starts(), [""; 0]);
}

/// An update puts another file in another folder and changes the link.
#[test]
fn after_an_update() {
    let mut stand = Stand::new();
    assert_eq!(tool(&mut stand), "ready");
    stand.install("second");
    stand.say("version", "2.3.4 (Name)");
    assert_eq!(stand.state()["version"], "2.3.4");
    // The same place with something else in it.
    make_program(&stand.path("second/claude"), "#!/bin/sh\necho 1.0.0\n");
    let state = stand.state();
    assert_eq!(
        (&state["tool"], &state["version"]),
        (&json!("too_old"), &json!("1.0.0"))
    );
    let expected = ["--version", "auth status", "--version", "auth status"];
    assert_eq!(stand.starts(), expected);
}

/// It gets nothing of what the engine was started with, and knows nothing of the
/// user but who they are.
#[test]
fn what_it_is_given() {
    let canary = Canary::new();
    let traps = [
        "ANTHROPIC_API_KEY",
        "ANTHROPIC_BASE_URL",
        "ANTHROPIC_AUTH_TOKEN",
        "CLAUDE_CODE_OAUTH_TOKEN",
        "CLAUDE_CONFIG_DIR",
        "CLAUDE_CODE_USE_BEDROCK",
        "HTTPS_PROXY",
        "NODE_OPTIONS",
        "SSH_AUTH_SOCK",
    ];
    let mut stand = Stand::with(|command| {
        for name in traps {
            command.env(name, &canary.0);
        }
        command.env("LANG", "de_DE.UTF-8").env_remove("LC_ALL");
    });
    assert_eq!(tool(&mut stand), "ready");
    // The shell that runs the stand-in adds these itself.
    let of_the_shell = ["PWD", "SHLVL", "_"];
    for name in ["version", "status"] {
        let all = lines(&stand.says(&format!("env.{name}")));
        let all: BTreeMap<_, _> = all
            .iter()
            .map(|it| it.split_once('=').expect("="))
            .collect();
        let names: BTreeSet<_> = all.keys().copied().collect();
        let expected = [
            "CLAUDE_CODE_DISABLE_AUTO_MEMORY",
            "CLAUDE_CODE_DISABLE_CLAUDE_MDS",
            "CLAUDE_CODE_DISABLE_FILE_MENTIONS",
            "CLAUDE_CODE_DISABLE_NONESSENTIAL_TRAFFIC",
            "CLAUDE_CODE_SKIP_PROMPT_HISTORY",
            "DISABLE_AUTOUPDATER",
            "DISABLE_AUTO_COMPACT",
            "HOME",
            "LANG",
            "LOGNAME",
            "PATH",
            "TMPDIR",
            "USER",
        ];
        let mut expected = BTreeSet::from(expected);
        if std::env::var_os("TMPDIR").is_none() {
            expected.remove("TMPDIR");
        }
        let names: BTreeSet<_> = names
            .into_iter()
            .filter(|it| !of_the_shell.contains(it))
            .collect();
        assert_eq!(names, expected);
        assert_eq!(all["PATH"], "/usr/bin:/bin:/usr/sbin:/sbin");
        assert_eq!(all["LANG"], "de_DE.UTF-8");
        let switches = all
            .iter()
            .filter(|(name, _)| name.contains("DISABLE") || name.contains("SKIP"));
        assert!(switches.map(|(_, value)| *value).all(|it| it == "1"));
        assert!(all.values().all(|it| !canary.is_in(it.as_bytes())));
    }
    // It works in a folder of Goober's own that is empty and stays so.
    let folder = lines(&stand.says("folder"));
    let own = stand.engine.data_dir().canonicalize().expect("exists");
    assert_eq!(
        folder,
        [own.join("claude-plan/empty").to_str().expect("UTF-8")]
    );
    let mode = fs::metadata(&folder[0])
        .expect("is there")
        .permissions()
        .mode();
    assert_eq!(mode & 0o777, 0o500);
    let mode = fs::metadata(own.join("claude-plan")).expect("is there");
    assert_eq!(mode.permissions().mode() & 0o777, 0o700);
}

/// An engine that is killed ends nothing. The next one does, and only what it finds
/// a note about that is still true.
#[test]
fn what_a_crash_leaves() {
    let mut stand = Stand::new();
    stand.say("status.sh", HANGS);
    stand.app.send("claude_plan.state", json!({}));
    let running = stand.engine.data_dir().join("claude-plan/running");
    let notes = || {
        let all = fs::read_dir(&running).into_iter().flatten().flatten();
        let all = all.map(|it| it.file_name().into_string().expect("UTF-8"));
        all.collect::<Vec<_>>()
    };
    let hanging = wait_for("the question", || {
        let starts = stand.starts();
        let pids = stand.pids();
        let is_last = starts.last().is_some_and(|it| it == "auth status");
        let last = pids
            .last()
            .filter(|_| is_last && pids.len() == starts.len());
        last.copied()
            .filter(|pid| notes().iter().any(|it| it.starts_with(&format!("{pid}-"))))
    });
    // This very program has the number of one that Goober started long ago.
    let own = std::process::id();
    fs::write(running.join(format!("{own}-1")), "").expect("writes");
    fs::write(running.join("canary"), "").expect("writes");

    let mut stand = stand.after_a_crash();
    wait_for("the end of it", || (!is_there(hanging)).then_some(()));
    assert_eq!(notes(), [""; 0]);
    stand.forget("status.sh");
    assert_eq!(tool(&mut stand), "ready");
    assert_eq!(notes(), [""; 0]);
}

/// Who the user is and what the program says in words is in no answer, no event and
/// no log.
#[test]
fn nothing_of_it_is_told() {
    let mut stand = Stand::with(|command| {
        command.env("GOOBER_LOG", "trace");
    });
    let canary = Canary::new();
    let word = canary.0.as_str();
    let mut called = BTreeSet::new();
    let mut ask = |stand: &mut Stand, method: &str, params: Value| {
        called.insert(method.to_owned());
        let answer = stand.app.ask(method, params);
        assert!(!canary.is_in(answer.to_string().as_bytes()), "{answer}");
        assert_ne!(answer["error"]["code"], "internal");
    };
    let mut said = signed_in("max");
    for name in ["email", "orgId", "orgName", "somethingNew"] {
        said[name] = json!(word);
    }
    stand.say(
        "status.sh",
        &format!("echo {word} >&2\n/bin/cat \"$say/status\"\n"),
    );
    for name in [
        "",
        "subscriptionType",
        "authMethod",
        "apiProvider",
        "apiKeySource",
    ] {
        let mut said = said.clone();
        if !name.is_empty() {
            said[name] = json!(word);
        }
        stand.say("status", &said.to_string());
        ask(&mut stand, "claude_plan.state", json!({}));
    }
    ask(&mut stand, "claude_plan.state", json!({word: word}));
    for of in [json!({}), json!({"session_id": word}), json!({word: word})] {
        ask(&mut stand, "claude_plan.used_up", of);
    }
    ask(
        &mut stand,
        "claude_plan.set_enabled",
        json!({"enabled": word}),
    );
    ask(
        &mut stand,
        "claude_plan.set_enabled",
        json!({"enabled": true}),
    );
    for said in [
        word.to_owned(),
        format!("2.1.{word}"),
        format!("9.9.9-{word} ({word})"),
    ] {
        stand.say("version", &said);
        stand.install(&said);
        ask(&mut stand, "claude_plan.state", json!({}));
    }
    ask(
        &mut stand,
        "fake.claude_plan",
        json!({"folders": [word], "signed": word}),
    );

    let described = describe_protocol();
    let methods = described["methods"].as_array().expect("methods").iter();
    let names = methods.map(|method| method["name"].as_str().expect("a name").to_owned());
    let all: BTreeSet<_> = names.filter(|name| is_of_the_claude_plan(name)).collect();
    assert_eq!(called, all);

    for event in stand
        .app
        .query("SELECT kind || entity_id || payload FROM events")
    {
        assert!(!canary.is_in(event[0].as_bytes()), "{event:?}");
    }
    let log = stand.engine.log();
    assert!(log.contains("DEBUG") && log.contains("claude_plan.state"));
    assert!(!canary.is_in(log.as_bytes()), "{log}");
    assert!(!log.contains("canary-of-the-error-output"));
    assert_eq!(files_with(&stand.engine.data_dir(), &[&canary]), [""; 0]);
}
