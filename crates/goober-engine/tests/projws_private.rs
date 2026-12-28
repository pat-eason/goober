//! Every method about repositories and worktrees, when it works and when it
//! does not: no name, path, branch, command or output is in an event, the log
//! or an error.

mod common;
mod delivery;
mod projws;
mod workspace;

use std::collections::BTreeSet;
use std::fs;

use common::is_of_the_worktrees;
use goober_engine::describe_protocol;
use projws::{Scene, commit, git, path, repository, write};
use serde_json::{Value, json};
use workspace::{App, Canary, id};

#[test]
fn worktrees_nothing_logged() {
    let canary = Canary::new();
    let word = &canary.0;
    let mut scene = Scene::with(|command, _| {
        command.env("GOOBER_LOG", "trace");
    });
    let main = repository(&scene.real.join(word));
    git(&main, &["branch", word]);
    let secret = format!("{word}.secret");
    write(&main.join(&secret), word);
    // Git complains about this with the name of the file in it.
    git(&main, &["checkout", "-q", "-b", "broken"]);
    write(&main.join(".gitattributes"), "*.txt filter=odd\n");
    write(&main.join(format!("{word}.txt")), word);
    commit(&main, word);
    git(&main, &["checkout", "-q", "main"]);
    git(
        &main,
        &[
            "config",
            "filter.odd.smudge",
            &format!("echo {word} >&2; exit 1"),
        ],
    );
    git(&main, &["config", "filter.odd.required", "true"]);

    let mut called = BTreeSet::new();
    let mut failures = Vec::new();
    let mut ask = |scene: &mut Scene, method: &str, params: Value| {
        called.insert(method.to_owned());
        let answer = scene.app.ask(method, params);
        if answer["error"].is_object() {
            failures.push(answer["error"].to_string());
        }
        answer["result"].clone()
    };

    let add = json!({"main_path": main, "name": word, "default_base_ref": word});
    let added = ask(&mut scene, "repository.add", add.clone());
    let repository = id(&added["value"]["repository"]);
    ask(&mut scene, "repository.add", add);
    for bad in [
        json!({"main_path": word}),
        json!({"main_path": format!("/{word}")}),
        json!({"main_path": main.join("src")}),
        json!({"main_path": main, "name": format!("{word}\u{202e}")}),
        json!({"main_path": main, "name": format!("--{word}")}),
        json!({"main_path": main, "default_base_ref": format!("{word}x")}),
        json!({"main_path": main, word: word}),
    ] {
        ask(&mut scene, "repository.add", bad);
    }
    for params in [
        json!({"link": format!("https://{word}.invalid/{word}/{word}/pull/7")}),
        json!({"link": word}),
        json!({word: word}),
    ] {
        ask(&mut scene, "repository.find_pull_request", params);
    }
    for params in [
        json!({"id": repository, "hosts": [word]}),
        json!({"id": repository, "pull_request": format!("https://{word}.invalid/{word}/{word}/pull/7")}),
        json!({"id": repository, "pull_request": word}),
    ] {
        ask(&mut scene, "repository.fetch", params);
    }
    for method in ["get", "refs", "fetch", "list"] {
        let method = format!("repository.{method}");
        ask(&mut scene, &method, json!({"id": word}));
        ask(&mut scene, &method, json!({"id": repository}));
        ask(&mut scene, &method, json!({}));
    }
    for (field, value) in [
        ("name", json!(format!("{word} b"))),
        ("name", json!(format!("{word}\n"))),
        ("name", json!(word.repeat(10))),
        ("default_base_ref", json!(format!("-{word}"))),
        ("default_base_ref", json!(format!("{word}x"))),
        ("default_base_ref", json!("main")),
    ] {
        let mut params = json!({"id": repository});
        params[field] = value;
        ask(&mut scene, "repository.update", params);
    }
    for files in [
        json!([
            secret,
            format!("../{word}"),
            format!("{word}/x"),
            format!("{word}*")
        ]),
        json!(word),
    ] {
        let params = json!({"id": repository, "copy_files": files});
        ask(&mut scene, "repository.check_copy_files", params.clone());
        ask(&mut scene, "repository.set_setup", params);
    }
    let hidden = json!({"id": repository, "setup_command": format!("{word}\u{202e}")});
    ask(&mut scene, "repository.set_setup", hidden);
    let command = format!("echo {word}; echo {word} >&2; exit 3");
    let setup = json!({"id": repository, "setup_command": command, "copy_files": [secret]});
    ask(&mut scene, "repository.set_setup", setup);

    let params = scene.params(
        &repository,
        &format!("{word} one"),
        json!({"base_ref": word}),
    );
    let made = ask(&mut scene, "project.create", params)["value"].clone();
    let made = scene.settled(&id(&made));
    assert_eq!(projws::state(&made), "setup_failed");
    for (name, more) in [
        (format!("{word} one"), json!({})),
        (format!("--{word}"), json!({})),
        (word.clone(), json!({"branch": word})),
        (word.clone(), json!({"branch": format!("{word}/x")})),
        (word.clone(), json!({"branch": format!("{word}..")})),
        (word.clone(), json!({"base_ref": format!("{word}x")})),
        (word.clone(), json!({"base_ref": format!("{word}~1")})),
        (word.clone(), json!({"base_ref": "broken"})),
    ] {
        let params = scene.params(&repository, &name, more);
        let answer = ask(&mut scene, "project.create", params);
        assert_eq!(answer, Value::Null, "{name}");
    }
    let workspace = json!({"id": made["workspace"]["id"]});
    let log = ask(&mut scene, "workspace.setup_log", workspace.clone());
    assert!(canary.is_in(log["text"].to_string().as_bytes()));
    let retry = scene.retry(&made);
    ask(&mut scene, "workspace.setup_retry", retry.clone());
    scene.settled(&id(&made));
    ask(&mut scene, "workspace.setup_cancel", workspace.clone());
    for method in ["setup_log", "setup_cancel", "check"] {
        ask(
            &mut scene,
            &format!("workspace.{method}"),
            json!({"id": word}),
        );
    }
    ask(
        &mut scene,
        "workspace.setup_retry",
        json!({"id": word, "setup": word}),
    );
    let mut another = retry.clone();
    another["setup_command_id"] = json!(word);
    ask(&mut scene, "workspace.setup_retry", another);
    ask(&mut scene, "workspace.check", json!({}));
    let workspace_id = &made["workspace"]["id"];
    let changes = |compare: &str| json!({"workspace_id": workspace_id, "compare": compare});
    write(&path(&made).join(format!("{word}.new")), word);
    let listed = ask(&mut scene, "workspace.changes", changes("since_base"));
    assert!(canary.is_in(listed.to_string().as_bytes()));
    ask(&mut scene, "workspace.changes", changes(word));
    // Git says which line it does not understand.
    let config = main.join(".git/config");
    let plain = fs::read_to_string(&config).expect("reads");
    write(&config, &format!("{plain}[{word}\n"));
    ask(&mut scene, "workspace.changes", changes("uncommitted"));
    write(&config, &plain);
    let nobody = json!({"workspace_id": word, "compare": "uncommitted"});
    ask(&mut scene, "workspace.changes", nobody);
    let away = scene.real.join(format!("{word}-away"));
    fs::rename(path(&made), &away).expect("rename");
    ask(&mut scene, "workspace.setup_retry", retry);
    ask(&mut scene, "workspace.check", workspace);
    ask(&mut scene, "workspace.root", json!({}));
    let data = scene.engine.data_dir();
    for root in [
        data.join(word),
        data.join(format!("{word} x")),
        scene.real.join(word),
        path(&made),
    ] {
        ask(&mut scene, "workspace.set_root", json!({"path": root}));
    }
    ask(&mut scene, "repository.remove", json!({"id": repository}));
    ask(&mut scene, "repository.remove", json!({"id": word}));
    for method in ["project.close", "project.purge"] {
        ask(&mut scene, method, json!({"id": made["id"]}));
    }
    ask(&mut scene, "repository.remove", json!({"id": repository}));

    let described = describe_protocol();
    let all = described["methods"].as_array().expect("methods").iter();
    let all = all.map(|it| it["name"].as_str().expect("a name").to_owned());
    let all: BTreeSet<_> = all.filter(|it| is_of_the_worktrees(it)).collect();
    called.retain(|it| is_of_the_worktrees(it));
    assert_eq!(called, all, "none was forgotten");

    assert!(failures.len() > 30, "{}", failures.len());
    for failure in &failures {
        assert!(!canary.is_in(failure.as_bytes()), "{failure}");
        assert!(!failure.contains("\"internal\""), "{failure}");
    }
    let events = scene
        .app
        .query("SELECT kind || entity_id || payload FROM events");
    assert!(events.len() > 10);
    for event in &events {
        assert!(!canary.is_in(event[0].as_bytes()), "{event:?}");
    }
    let log = scene.engine.log();
    assert!(log.contains("a program has ended"));
    assert!(!canary.is_in(log.as_bytes()), "{log}");
}
