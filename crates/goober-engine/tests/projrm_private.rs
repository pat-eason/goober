//! Every method that removes a workspace or gets one back, when it works and
//! when it does not: no name, path, branch, commit message or place in the Trash
//! is in an event, the log or an error.

mod common;
mod delivery;
mod projws;
mod workspace;

use std::collections::BTreeSet;
use std::fs;

use common::is_of_the_removal;
use goober_engine::describe_protocol;
use projws::removal::kinds;
use projws::{Scene, commit, files_with, git, path, repository, write};
use serde_json::{Value, json};
use workspace::{App, Canary, id};

#[test]
fn removal_events_ids_only() {
    let canary = Canary::new();
    let word = &canary.0;
    let mut scene = Scene::with(|command, _| {
        command.env("GOOBER_LOG", "trace");
    });
    let main = repository(&scene.real.join(word));
    let repository = scene.add(&main);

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

    let make = |scene: &mut Scene, name: &str| {
        let params = json!({"branch": format!("{word}-{name}")});
        let made = scene.project(&repository, &format!("{word} {name}"), params);
        let tree = path(&made);
        write(&tree.join("src/main.txt"), word);
        write(&tree.join(format!("{word}.new")), word);
        write(&tree.join(format!("{word}.secret")), word);
        git(&tree, &["checkout", "-q", "--detach"]);
        git(&tree, &["commit", "-q", "--allow-empty", "-m", word]);
        let workspace = json!({"id": made["workspace"]["id"]});
        (made, tree, workspace)
    };
    let (one, tree, this) = make(&mut scene, "one");
    for params in [
        json!({"id": word}),
        json!({ word: word }),
        json!({"id": this["id"], "seen": word, "more": 1}),
    ] {
        for method in describe_protocol()["methods"].as_array().expect("methods") {
            let name = method["name"].as_str().expect("a name");
            if is_of_the_removal(name) {
                ask(&mut scene, name, params.clone());
            }
        }
    }
    let report = ask(&mut scene, "workspace.report", this.clone());
    assert!(canary.is_in(report.to_string().as_bytes()), "{report}");
    let found = kinds(&report);
    assert_eq!(
        found,
        ["changed", "untracked", "ignored", "detached_commit"]
    );
    let mut agreed = this.clone();
    agreed["seen"] = report["seen"].clone();
    let mut stale = this.clone();
    stale["seen"] = json!(word);
    ask(&mut scene, "workspace.remove", stale);
    ask(&mut scene, "workspace.remove", this.clone());
    for does in ["fail", "swap"] {
        scene.trash_does(does);
        let other = tree.with_file_name(format!(
            "{}-other",
            tree.file_name().expect("a name").to_str().expect("text")
        ));
        write(&other.join(word), word);
        ask(&mut scene, "workspace.remove", agreed.clone());
        scene.trash_does("");
    }
    // Put it right again after the swap.
    fs::remove_dir_all(&tree).expect("remove");
    let away = tree.with_file_name(format!(
        "{}-away",
        tree.file_name().expect("a name").to_str().expect("text")
    ));
    fs::rename(away, &tree).expect("rename");
    let done = ask(&mut scene, "workspace.remove", agreed);
    assert_eq!(done["outcome"], "trashed", "{done}");
    ask(&mut scene, "workspace.restore_from_trash", this.clone());
    git(&tree, &["switch", "-q", &format!("{word}-one")]);
    let now = ask(&mut scene, "workspace.report", this.clone());
    let mut agreed = this.clone();
    agreed["seen"] = now["seen"].clone();
    ask(&mut scene, "workspace.remove", agreed);
    ask(&mut scene, "workspace.recover", this.clone());
    ask(&mut scene, "workspace.delete_merged_branch", this.clone());
    ask(&mut scene, "workspace.remove", this.clone());
    ask(&mut scene, "workspace.delete_merged_branch", this.clone());

    let (two, tree, other) = make(&mut scene, "two");
    fs::rename(&tree, scene.real.join("away")).expect("rename");
    for method in ["remove", "report"] {
        ask(&mut scene, &format!("workspace.{method}"), other.clone());
    }
    scene.app.call("workspace.check", json!({}));
    ask(&mut scene, "workspace.forget", other);
    write(&tree.join(word), word);
    ask(&mut scene, "workspace.recover", this);

    let place = path(&one).with_file_name(format!("{word}-build"));
    let at = place.to_str().expect("text");
    let branch = format!("{word}-build");
    git(&main, &["worktree", "add", "-q", "-b", &branch, at]);
    let base = git(&main, &["rev-parse", "HEAD"]);
    write(&place.join(word), word);
    commit(&place, word);
    let build = scene.add_row(json!({
        "kind": "build_worktree", "project": one["id"], "path": place, "branch": branch,
        "base": base,
    }));
    let build = json!({"id": build});
    let report = ask(&mut scene, "worktree.report", build.clone());
    let mut agreed = build.clone();
    agreed["seen"] = report["seen"].clone();
    ask(&mut scene, "worktree.remove", build);
    let done = ask(&mut scene, "worktree.remove", agreed);
    assert_eq!(done["outcome"], "trashed", "{done}");

    let described = describe_protocol();
    let all = described["methods"].as_array().expect("methods").iter();
    let all = all.map(|it| it["name"].as_str().expect("a name").to_owned());
    let all: BTreeSet<_> = all.filter(|it| is_of_the_removal(it)).collect();
    assert_eq!(called, all, "none was forgotten");

    assert!(failures.len() > 20, "{}", failures.len());
    for failure in &failures {
        assert!(!canary.is_in(failure.as_bytes()), "{failure}");
        assert!(!failure.contains("\"internal\""), "{failure}");
    }
    let events = scene
        .app
        .query("SELECT kind || ' ' || entity_id || payload FROM events");
    for event in &events {
        assert!(!canary.is_in(event[0].as_bytes()), "{event:?}");
        assert!(!event[0].contains("/trash"), "{event:?}");
    }
    let told: BTreeSet<_> = events
        .iter()
        .filter_map(|it| it[0].split_once(' '))
        .map(|(kind, _)| kind.to_owned())
        .collect();
    for kind in [
        "workspace.removing",
        "workspace.kept",
        "workspace.trashed",
        "workspace.recovering",
        "workspace.recovered",
        "workspace.forgotten",
        "workspace.branch_deleted",
        "worktree.removing",
        "worktree.trashed",
    ] {
        assert!(told.contains(kind), "{kind} in {told:?}");
    }
    let log = scene.engine.log();
    assert!(log.contains("a program has ended"));
    assert!(!canary.is_in(log.as_bytes()), "{log}");

    // A purge reaches what was stored about the Trash as well.
    for project in [&one, &two] {
        let params = json!({"id": id(project)});
        scene.app.call("project.close", params.clone());
        scene.app.call("project.purge", params);
    }
    let left = scene
        .app
        .query("SELECT count(*) FROM content WHERE kind = 'in_trash'");
    assert_eq!(left, [["0"]]);
    let repository = json!({"id": repository});
    scene.app.call("repository.remove", repository);
    let sessions = files_with(&scene.engine, &[&canary]);
    assert!(sessions.is_empty(), "{sessions:?}");
}
