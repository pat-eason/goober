//! API keys, and that nothing a user writes ends up in the log.

mod common;
mod delivery;
mod workspace;

use std::collections::BTreeSet;
use std::fs;
use std::io::Write;
use std::path::Path;
use std::process::Command;
use std::sync::Arc;

use common::{
    Engine, PLAY_THE_ENGINE, data_dir, is_of_litellm, is_of_the_chat, is_of_the_claude_plan,
    is_of_the_decisions, is_of_the_plan_documents, is_of_the_pull_requests, is_of_the_reading,
    is_of_the_removal, is_of_the_tasks, is_of_the_work_area, is_of_the_worktrees, temp_dir,
};
use delivery::Follower;
use goober_engine::{describe_protocol, run_with};
use goober_secrets::{MemoryStore, SecretError};
use serde_json::{Value, json};
use workspace::worktrees::WORKTREES;
use workspace::{App, Canary, files_with, folder_params, folders, id, start_with};

fn methods() -> Vec<String> {
    let described = describe_protocol();
    let methods = described["methods"].as_array().expect("methods").iter();
    let names = methods.map(|method| method["name"].as_str().expect("a name").to_owned());
    names.collect()
}

fn tracing_engine() -> Engine {
    start_with(temp_dir(), |command| {
        command.env("GOOBER_LOG", "trace");
    })
}

/// Everything the engine wrote: its data and its log.
fn everything(engine: &Engine, canaries: &[&Canary]) -> Vec<String> {
    files_with(engine.data_dir().parent().expect("a parent"), canaries)
}

#[test]
fn no_secret_get() {
    let methods = methods();
    let about_keys: Vec<_> = methods.iter().filter(|it| it.contains("secret")).collect();
    assert_eq!(
        about_keys,
        ["secrets.delete", "secrets.exists", "secrets.set"]
    );

    // Whatever a method is asked, no answer holds the key.
    let engine = tracing_engine();
    let mut app = Follower::enter(&engine);
    let key = Canary::new();
    let set = json!({"provider": "anthropic", "key": key.0});
    let sage = app.agent("sage");
    for method in &methods {
        for params in [
            json!({}),
            json!({"provider": "anthropic"}),
            json!({"id": "anthropic"}),
            json!({"id": sage}),
            json!({"name": "anthropic"}),
        ] {
            // Each time, because one of them deletes it.
            assert_eq!(app.call("secrets.set", set.clone()), json!({}));
            let answer = app.ask(method, params).to_string();
            assert!(!key.is_in(answer.as_bytes()), "{method}");
        }
    }
    app.call("secrets.set", set);
    let exists = app.call("secrets.exists", json!({"provider": "anthropic"}));
    assert_eq!(exists, json!({"exists": true}));
    let exists = app.call("secrets.exists", json!({"provider": "openai"}));
    assert_eq!(exists, json!({"exists": false}));
}

#[test]
fn secrets_set_not_logged() {
    let engine = tracing_engine();
    let mut app = Follower::enter(&engine);
    let key = Canary::new();
    let secret = |text: String| json!({"provider": "anthropic", "key": text});
    let mut answers = Vec::new();
    for (params, code) in [
        (secret(key.0.clone()), None),
        // Again, over the one that is there.
        (secret(format!("sk-{}", key.0)), None),
        (secret(format!("{} ", key.0)), Some("key_invalid")),
        (secret(format!("{}\n", key.0)), Some("key_invalid")),
        (secret(format!("\u{e9}{}", key.0)), Some("key_invalid")),
        (secret(key.0.repeat(200)), Some("key_invalid")),
        (secret(String::new()), Some("key_invalid")),
        (
            json!({"provider": key.0, "key": key.0}),
            Some("provider_unknown"),
        ),
        (json!({"provider": "openai"}), Some("bad_params")),
        (json!({"key": key.0}), Some("bad_params")),
        (json!({"provider": 7, "key": key.0}), Some("bad_params")),
        (
            json!({"provider": "openai", "key": [key.0]}),
            Some("bad_params"),
        ),
        (
            json!({"provider": "openai", "key": "x", "note": key.0}),
            Some("bad_params"),
        ),
        (json!(key.0), Some("bad_params")),
    ] {
        let answer = app.ask("secrets.set", params);
        assert_eq!(answer["error"]["code"].as_str(), code, "{answer}");
        answers.push(answer.to_string());
    }
    answers.push(
        app.ask("secrets.exists", json!({"provider": key.0}))
            .to_string(),
    );
    // As the name of a method, and in the model of an agent.
    answers.push(app.ask(&key.0, json!({})).to_string());
    let agent = json!({
        "handle": "sage", "name": "Sage", "provider": "anthropic", "model": format!("sk-{}", key.0),
    });
    answers.push(app.ask("agent.create", agent).to_string());
    for answer in answers {
        assert!(!key.is_in(answer.as_bytes()), "{answer}");
    }

    let stored = app.call("secrets.exists", json!({"provider": "anthropic"}));
    assert_eq!(stored, json!({"exists": true}));
    // The log did see these requests.
    let log = engine.log();
    assert!(
        log.contains("DEBUG") && log.contains("secrets.set"),
        "{log}"
    );
    assert_eq!(everything(&engine, &[&key]), [""; 0]);
}

#[test]
fn secrets_delete() {
    let engine = tracing_engine();
    let mut app = Follower::enter(&engine);
    let key = Canary::new();
    let of = |provider: &str| json!({"provider": provider});
    for provider in ["anthropic", "openai"] {
        let set = json!({"provider": provider, "key": key.0});
        app.call("secrets.set", set);
    }
    let seq = app.call("profile.get", json!({}))["seq"].clone();

    let mut deleted = |provider: &str| app.call("secrets.delete", of(provider));
    assert_eq!(deleted("anthropic"), json!({"deleted": true}));
    assert_eq!(deleted("anthropic"), json!({"deleted": false}));
    assert_eq!(deleted("fireworks"), json!({"deleted": false}));
    // That one is gone and the other is not.
    for (provider, exists) in [("anthropic", false), ("openai", true)] {
        let answer = app.call("secrets.exists", of(provider));
        assert_eq!(answer, json!({"exists": exists}), "{provider}");
    }
    for (params, why) in [
        (of(&key.0), "provider_unknown"),
        (of(""), "provider_unknown"),
        (json!({}), "bad_params"),
        (json!({"provider": "openai", "key": key.0}), "bad_params"),
    ] {
        let (code, message) = app.refusal("secrets.delete", params);
        assert_eq!(code, why);
        assert!(!key.is_in(message.as_bytes()), "{message}");
    }
    let answer = app.call("secrets.exists", of("openai"));
    assert_eq!(answer, json!({"exists": true}));

    // A key can come back, and none of this is in the log of events.
    app.call(
        "secrets.set",
        json!({"provider": "anthropic", "key": key.0}),
    );
    let answer = app.call("secrets.exists", of("anthropic"));
    assert_eq!(answer, json!({"exists": true}));
    assert_eq!(app.call("profile.get", json!({}))["seq"], seq);
    assert!(engine.log().contains("secrets.delete"));
    assert_eq!(everything(&engine, &[&key]), [""; 0]);
}

/// Every method of this service, when it works and when it does not.
#[test]
fn workspace_nothing_logged() {
    let (_dir, real) = folders();
    let engine = start_with(temp_dir(), |command| {
        command
            .env("GOOBER_LOG", "trace")
            .env(WORKTREES, real.join("worktrees"));
    });
    let mut app = Follower::enter(&engine);
    let canary = Canary::new();
    let word = &canary.0;
    let folder = real.join(word);
    fs::create_dir(&folder).expect("create");
    let repository = app.call("test.seed", json!({"texts": {}}));
    let hidden = format!("{word}\u{202e}");
    let long = word.repeat(1_000);

    let mut called = BTreeSet::new();
    let mut failures = Vec::new();
    let mut ask = |method: &str, params: Value| {
        called.insert(method.to_owned());
        let answer = app.ask(method, params);
        if answer["error"].is_object() {
            failures.push(answer.to_string());
        }
        answer["result"]["value"].clone()
    };

    let about = json!({"name": word, "call_me": word, "about": word});
    ask("profile.update", about);
    ask("profile.update", json!({"name": hidden}));
    ask("profile.update", json!({"about": long.repeat(2)}));
    ask("profile.update", json!({ word: word }));
    ask("profile.get", json!({}));

    let mut agent = json!({
        "handle": word, "name": word, "persona": word, "provider": "openai", "model": "gpt-5",
    });
    let made = ask("agent.create", agent.clone());
    let sage = id(&made["agent"]);
    ask("agent.create", agent.clone());
    for (field, bad) in [
        ("handle", &hidden),
        ("name", &hidden),
        ("persona", &long),
        ("provider", word),
        ("model", &hidden),
        ("id", word),
    ] {
        let mut agent = agent.clone();
        agent[field] = json!(bad);
        ask("agent.create", agent);
        ask("agent.update", json!({"id": sage, field: bad}));
    }
    agent["handle"] = json!("fern");
    ask("agent.create", agent);
    for method in ["get", "purge_persona", "restore", "archive"] {
        ask(&format!("agent.{method}"), json!({"id": word}));
        ask(&format!("agent.{method}"), json!({"id": sage}));
    }
    ask("agent.update", json!({"id": sage, "handle": "fern"}));
    ask(
        "agent.update",
        json!({"id": sage, "name": format!("{word} b")}),
    );
    ask("agent.list", json!({}));
    ask("agent.list", json!({"after": word}));

    let made = ask("channel.create", json!({"name": word, "purpose": word}));
    let channel = id(&made);
    for bad in [
        json!({"name": hidden}),
        json!({"name": word, "purpose": long}),
        json!({"name": word, "color": word}),
        json!({"name": word, "icon": word}),
        json!({"name": word, "agents": [word]}),
        json!({"name": word, "agents": [sage]}),
        json!({"name": word, "lead": word}),
    ] {
        ask("channel.create", bad);
    }
    let crew = json!({"id": channel, "agents": [word]});
    ask("channel.set_agents", crew);
    ask("channel.set_agents", json!({"id": word, "agents": []}));
    for params in [json!({"id": word}), json!({"id": channel})] {
        ask("channel.get", params);
    }
    ask("channel.list", json!({}));

    let made = ask("project.create", folder_params(&channel, word, &folder));
    let project = id(&made);
    let file = real.join(format!("{word}-file"));
    fs::write(&file, "x").expect("write");
    for path in [
        &folder,
        &folder.join("missing"),
        &file,
        &real,
        Path::new(word),
        Path::new(&format!("/{word}\n")),
        Path::new(&format!("/{long}")),
    ] {
        ask("project.create", folder_params(&channel, word, path));
    }
    let tree = |name: &str, more: Value| {
        let mut params = folder_params(&channel, name, &folder);
        params["workspace"] = json!({
            "kind": "worktree", "repository_id": repository, "setup": "skip", "branch": word,
        });
        for (field, value) in more.as_object().expect("an object") {
            params["workspace"][field] = value.clone();
        }
        params
    };
    ask("project.create", tree(&format!("{word}-tree"), json!({})));
    ask("project.create", tree(&format!("{word}-tree"), json!({})));
    ask("project.create", tree("x", json!({"branch": "taken"})));
    ask("project.create", tree("y", json!({"base_ref": "gone"})));
    ask("project.create", tree("z", json!({"repository_id": word})));
    ask("project.create", tree(word, json!({"setup": word})));
    for name in [word, &hidden, &format!("{word} b")] {
        ask("project.rename", json!({"id": project, "name": name}));
    }
    ask("project.rename", json!({"id": word, "name": word}));
    ask("project.list", json!({}));
    ask("project.list", json!({"channel_id": word}));

    let fern = app_agent(&mut ask, "moss");
    let session = json!({"project_id": project, "title": word, "agents": [fern]});
    let made = ask("session.create", session);
    let session = id(&made);
    for bad in [
        json!({"project_id": project, "title": hidden, "agents": [fern]}),
        json!({"project_id": word}),
        json!({"project_id": project, "agents": [word]}),
        json!({"project_id": project, "agents": [fern], "lead": word}),
        json!({"project_id": project}),
    ] {
        ask("session.create", bad);
    }
    let lichen = app_agent(&mut ask, "lichen");
    for params in [
        json!({"session_id": session, "agent_id": lichen}),
        json!({"session_id": session, "agent_id": lichen}),
        json!({"session_id": session, "agent_id": word}),
        json!({"session_id": word, "agent_id": lichen}),
        json!({"session_id": session, "agent_id": lichen, word: word}),
    ] {
        ask("session.add_agent", params);
    }
    for title in [&format!("{word} b"), &hidden, &long] {
        ask("session.rename", json!({"id": session, "title": title}));
    }
    ask("session.list", json!({"project_id": word}));
    ask("session.recent", json!({}));
    ask("session.recent", json!({ word: word }));
    for method in ["get", "close", "archive", "reopen", "close"] {
        ask(&format!("session.{method}"), json!({"id": word}));
        ask(&format!("session.{method}"), json!({"id": session}));
    }
    ask("project.purge", json!({"id": project}));
    ask("project.close", json!({"id": project}));
    ask("session.reopen", json!({"id": session}));
    // Its folder is gone, and then it is a link.
    let away = real.join(format!("{word}-away"));
    fs::rename(&folder, &away).expect("rename");
    ask("project.reopen", json!({"id": project}));
    std::os::unix::fs::symlink(&away, &folder).expect("link");
    ask("project.reopen", json!({"id": project}));
    fs::remove_file(&folder).expect("remove the link");
    fs::rename(&away, &folder).expect("rename");
    for method in ["get", "reopen", "close", "purge", "reopen"] {
        ask(&format!("project.{method}"), json!({"id": word}));
        ask(&format!("project.{method}"), json!({"id": project}));
    }
    for params in [
        json!({"id": channel, "name": format!("{word} c"), "purpose": format!("{word} d")}),
        json!({"id": channel, "name": hidden}),
        json!({"id": word, "purpose": word}),
        json!({"id": channel, "purpose": long}),
    ] {
        ask("channel.update", params.clone());
        ask("project.update", params);
    }
    ask(
        "project.update",
        json!({"id": project, "coding_tool": word}),
    );
    for look in [json!({"color": word}), json!({"icon": word}), json!({})] {
        for (what, id) in [("channel", &channel), ("project", &project)] {
            let look = json!({"id": id, "color": look["color"], "icon": look["icon"]});
            ask(&format!("{what}.set_look"), look);
        }
    }
    for id in [word, &channel] {
        ask("project.move", json!({"id": project, "channel_id": id}));
        ask("channel.archive", json!({ "id": id }));
        ask("channel.restore", json!({ "id": id }));
    }
    for params in [
        json!({"id": project, "agents": [fern]}),
        json!({"id": word, "agents": [word]}),
        json!({"id": project, "agents": [word], word: word}),
    ] {
        ask("project.set_agents", params);
    }
    for method in ["purge", "archive", "purge", "restore", "purge"] {
        ask(&format!("channel.{method}"), json!({"id": word}));
        ask(&format!("channel.{method}"), json!({"id": channel}));
    }
    let named = json!({"id": channel, "name": word, "purpose": word});
    ask("channel.update", named);

    let host = format!("{word}.example");
    for params in [
        json!({"key": "assistant.manner", "value": word}),
        json!({"key": "assistant.name", "value": hidden}),
        json!({"key": "assistant.name", "value": long}),
        json!({"key": "assistant.model", "value": word}),
        json!({"key": "look.palette", "value": word}),
        json!({"key": "look.own_base", "value": word}),
        json!({"key": "look.size", "value": word}),
        json!({"key": "ui.last_place", "value": word}),
        json!({"key": "ui.last_place", "value": format!("session/{word}")}),
        json!({"key": "ui.folded", "value": [word]}),
        json!({"key": "workspaces_root", "value": word}),
        json!({"key": word, "value": word}),
    ] {
        ask("settings.set", params);
    }
    ask("settings.get", json!({"keys": [word]}));
    ask("settings.get", json!({}));
    ask("settings.undo", json!({"change_id": word}));
    ask("settings.undo_all", json!({"message_id": word}));
    ask("settings.reset", json!({"group": word}));
    ask("settings.reset", json!({"group": "assistant"}));
    ask("settings.purge", json!({"key": word}));
    ask("settings.purge", json!({"key": "assistant.manner"}));
    ask(
        "settings.check_palette",
        json!({"base": word, "track": word}),
    );
    for host in [host.as_str(), &format!("{host}:80"), &hidden] {
        ask("links.allow_site", json!({ "host": host }));
        ask("links.remove_site", json!({ "host": host }));
    }

    ask("work.overview", json!({"look_at": [word]}));
    ask("work.overview", json!({"look_at": word}));

    for text in [json!(word), json!(null)] {
        ask(
            "unsent.keep",
            json!({"name": "goober.draft/A", "text": text}),
        );
        ask("unsent.list", json!({}));
    }
    ask(
        "unsent.keep",
        json!({"name": word, "text": word, word: word}),
    );

    ask("models.list", json!({"provider": word}));
    ask("models.list", json!({"provider": "openai", word: word}));
    ask("models.list", json!({"provider": "chatgpt", "ask": word}));
    ask("models.list", json!({"provider": "chatgpt", "ask": true}));

    ask("profile.purge_about", json!({}));
    ask("profile.purge_about", json!({ word: word }));
    ask("secrets.set", json!({"provider": word, "key": word}));
    ask("secrets.set", json!({"provider": "openai", "key": word}));
    for method in ["secrets.exists", "secrets.delete"] {
        ask(method, json!({"provider": word}));
        ask(method, json!({"provider": "openai"}));
    }

    // None was forgotten. `terminal_privacy.rs` does the same for terminals, and
    // `search_flow.rs` for the search, `files_private.rs` for files, `editors.rs`
    // for editors, `agents_hooks.rs` for coding runs, `handoff_private.rs` for the
    // handoff, `inbox_private.rs` for the inbox, `review_private.rs` for comments on
    // files and `chatgpt_auth_flow.rs` for the sign-in with ChatGPT.
    let others = [
        "chatgpt.",
        "fake_chatgpt.",
        "coding_run.",
        "coding_tool.",
        "editors.",
        "engine.",
        "events.",
        "files.",
        "handoff.",
        "inbox.",
        "review.",
        "search.",
        "terminal.",
    ];
    let all = methods().into_iter();
    let all: BTreeSet<_> = all
        .filter(|it| !is_of_the_tasks(it) && !is_of_litellm(it) && !is_of_the_work_area(it))
        .filter(|it| !others.iter().any(|other| it.starts_with(other)) && !is_of_the_decisions(it))
        .filter(|it| !is_of_the_chat(it) && !is_of_the_worktrees(it) && !is_of_the_removal(it))
        .filter(|it| !is_of_the_pull_requests(it) && !is_of_the_plan_documents(it))
        .filter(|it| !is_of_the_reading(it) && !is_of_the_claude_plan(it))
        .collect();
    assert_eq!(called, all);

    // Wherever a lot of it was refused, the refusal does not say what.
    assert!(failures.len() > 50, "{}", failures.len());
    for failure in &failures {
        assert!(!canary.is_in(failure.as_bytes()), "{failure}");
        assert!(!failure.contains("\"internal\""), "{failure}");
    }
    let events = app.query("SELECT kind || entity_id || payload FROM events");
    assert!(events.len() > 20);
    for event in &events {
        assert!(!canary.is_in(event[0].as_bytes()), "{event:?}");
    }
    let log = engine.log();
    assert!(log.contains("DEBUG") && log.contains("project.create"));
    assert!(!canary.is_in(log.as_bytes()), "{log}");
}

fn app_agent(ask: &mut impl FnMut(&str, Value) -> Value, handle: &str) -> String {
    let agent = json!({
        "handle": handle, "name": "An agent", "provider": "openai", "model": "gpt-5",
    });
    id(&ask("agent.create", agent)["agent"])
}

/// What the closure that opens the secrets found, beside the data directory.
const FOUND: &str = "opened";
/// Makes it fail.
const REFUSE: &str = "GOOBER_TEST_REFUSE_SECRETS";

/// Not a test. [`engine_takes_secret_store`] runs this binary again with only
/// this in it.
#[test]
#[ignore = "started by other tests"]
fn recording_engine() {
    if std::env::var_os(PLAY_THE_ENGINE).is_none() {
        return;
    }
    let open = |data_dir: &Path| {
        let database = data_dir.join("goober.db").exists();
        let found = data_dir.with_file_name(FOUND);
        let mut before = fs::read_to_string(&found).unwrap_or_default();
        before.push_str(&format!("database {database}\n"));
        fs::write(&found, before).expect("write");
        if std::env::var_os(REFUSE).is_some() {
            return Err(SecretError::LiveDirUnknown);
        }
        Ok(Arc::new(MemoryStore::new()) as _)
    };
    let ended = run_with(false, open, common::trash, |_, _| {});
    if let Err(err) = &ended {
        // Not `eprintln`, which the test runner keeps to itself.
        writeln!(std::io::stderr(), "{err}").expect("prints");
    }
    std::process::exit(i32::from(ended.is_err()));
}

#[test]
fn engine_takes_secret_store() {
    let this = std::env::current_exe().expect("this binary");
    let dir = temp_dir();
    assert!(!data_dir(&dir).exists());
    let engine = Engine::played_by("recording_engine", dir, Command::new(&this));
    // Once, and with the database in a directory that did not exist before.
    let found = engine.data_dir().with_file_name(FOUND);
    let read = || fs::read_to_string(&found).expect("it was opened");
    assert_eq!(read(), "database true\n");

    // What the engine uses is what it was given.
    let mut client = engine.enter();
    let key = json!({"provider": "openai", "key": "not-a-real-key"});
    client.call("secrets.set", key);
    let openai = json!({"provider": "openai"});
    let exists = client.call("secrets.exists", openai.clone());
    assert_eq!(exists, json!({"exists": true}));
    assert_eq!(read(), "database true\n");
    // Another engine was given another one.
    let other = Engine::with_keys_in_memory();
    let exists = other.enter().call("secrets.exists", openai);
    assert_eq!(exists, json!({"exists": false}));

    // Without a place for keys there is no engine.
    let dir = temp_dir();
    let ended = Command::new(&this)
        .args(["--exact", "recording_engine", "--ignored"])
        .env("GOOBER_DATA_DIR", data_dir(&dir))
        .env(PLAY_THE_ENGINE, "1")
        .env(REFUSE, "1")
        .output()
        .expect("runs");
    assert_eq!(ended.status.code(), Some(1));
    let said = String::from_utf8_lossy(&ended.stderr);
    assert!(said.contains("secret_live_dir_unknown"), "{said}");
    assert!(!data_dir(&dir).join("run/engine.sock").exists());
}

/// The tests that run the real program cannot reach the Keychain by mistake.
#[test]
#[should_panic(expected = "this engine uses the Keychain")]
fn the_real_program_is_never_asked_about_keys() {
    let engine = Engine::start();
    let params = json!({"provider": "openai"});
    engine.enter().call("secrets.exists", params);
}
