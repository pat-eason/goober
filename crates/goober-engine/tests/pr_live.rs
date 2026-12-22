//! The same with the real `gh` and a repository of yours. It asks GitHub with
//! your own sign-in, a handful of times, and changes nothing.
//!
//! ```text
//! cd <a clone of a repository at github.com, on a branch with an open pull request>
//! export GOOBER_LIVE_GH_FOLDER=$PWD
//! # And one without any checks, and one with a check that has failed:
//! export GOOBER_LIVE_GH_NO_CHECKS=owner/name#1
//! export GOOBER_LIVE_GH_FAILED_CHECK=owner/name#2
//! cd <this repository>
//! GOOBER_LIVE_GH=1 cargo test -p goober-engine -- --ignored --nocapture pr_live
//! ```
//!
//! All of it is about ten requests. [`as_by_hand`] has the same comparison with a
//! stand-in, and runs with all other tests.
//!
//! It prints what `gh` says about these two, which can have names in it that are
//! not for everybody. Nothing is written to a file.

mod common;
mod delivery;
mod pr;
mod projws;
mod workspace;

use std::path::{Path, PathBuf};
use std::process::{Command, Output};

use goober_pr::{Args, Branch, Number, Repo};
use pr::{Stand, mixed, text};
use projws::Scene;
use serde_json::{Value, json};
use workspace::{App, id};

/// As somebody does it in a terminal.
fn by_hand(gh: &Path, args: Args) -> Output {
    let output = Command::new(gh).args(args.into_list()).output();
    output.expect("starts")
}

fn repo(owner: &str, name: &str) -> Repo {
    Repo::new(owner, name).expect("a repository")
}

/// Look at a folder through the engine, and at the same by hand. Returns what
/// the app gets.
fn compare(scene: &mut Scene, folder: &str, gh: &Path) -> Value {
    let status = scene.app.call("pr.status", json!({"folder_id": folder}));
    assert_eq!(status["state"], json!("read"), "{status}");
    let asked = &status["asked"];
    let repo = repo(&text(&asked["owner"]), &text(&asked["name"]));
    let branch = Branch::new(&text(&asked["branch"])).expect("a branch");
    let said = by_hand(gh, Args::pull_requests(&repo, &branch));
    assert_eq!(said.status.code(), Some(0));
    let all: Value = serde_json::from_slice(&said.stdout).expect("JSON");
    let shown = &status["pull_request"];
    let all = all.as_array().expect("a list");
    let one = all.iter().find(|it| it["number"] == shown["number"]);
    let one = one.expect("the same pull request");
    let state = text(&one["state"]).to_lowercase();
    assert_eq!(shown["state"], json!(state));
    assert_eq!(shown["draft"], one["isDraft"]);
    assert_eq!(shown["head"], one["headRefOid"]);
    assert_eq!(shown["base"], one["baseRefName"]);
    assert_eq!(shown["link"]["address"], one["url"]);
    // GitHub says so itself while it works that out. Any other word that Goober
    // does not know is a new one.
    let said = ["mergeable", "mergeStateStatus"].map(|it| one[it] == json!("UNKNOWN"));
    assert_eq!(
        shown["holds_unknown"],
        json!(said.contains(&true)),
        "a word that Goober does not know: {} {} {}",
        one["mergeable"],
        one["mergeStateStatus"],
        one["reviewDecision"]
    );

    let number = Number::new(shown["number"].as_u64().expect("a number")).expect("fits");
    let said = by_hand(gh, Args::checks(&repo, number));
    println!("With checks: {}.", said.status);
    let all: Value = serde_json::from_slice(&said.stdout).expect("JSON");
    let all = all.as_array().expect("a list");
    let mut others = all.len();
    for bucket in ["pass", "fail", "pending", "skipping", "cancel"] {
        let some = all.iter().filter(|it| it["bucket"] == json!(bucket));
        let count = some.count();
        assert_eq!(status["checks"]["counts"][bucket], json!(count), "{bucket}");
        others -= count;
    }
    assert_eq!(status["checks"]["counts"]["unknown"], json!(others));
    status
}

/// What the live test does, without the real program.
#[test]
fn as_by_hand() {
    let mut stand = Stand::new();
    stand.turn(true);
    stand.say("checks", &mixed());
    stand.watch(true);
    stand.until_told();
    let (folder, gh) = (stand.folder.clone(), stand.gh());
    let status = compare(&mut stand.scene, &folder, &gh);
    assert_eq!(status["summary"], json!("1 check failed"));
}

#[test]
#[ignore = "uses the real gh and your sign-in"]
fn pr_live() {
    let is_wanted = std::env::var("GOOBER_LIVE_GH").is_ok_and(|it| it == "1");
    assert!(is_wanted, "GOOBER_LIVE_GH is not 1");
    let set = |name: &str| std::env::var(name).unwrap_or_else(|_| panic!("{name} is not set"));
    let folder = PathBuf::from(set("GOOBER_LIVE_GH_FOLDER"));
    let others = ["GOOBER_LIVE_GH_NO_CHECKS", "GOOBER_LIVE_GH_FAILED_CHECK"].map(|name| {
        let (place, number) = (set(name), "owner/name#number");
        let (place, of) = place.split_once('#').expect(number);
        let (owner, of_owner) = place.split_once('/').expect(number);
        let number = Number::parse(of).expect(number);
        (name, repo(owner, of_owner), number)
    });

    // Its sign-in is found through the home folder, and the program through the
    // files of the shell in there.
    let (home, shell) = (set("HOME"), set("SHELL"));
    let mut scene = Scene::with(|command, _| {
        command.env("HOME", home).env("SHELL", shell);
    });
    scene.app.subscribe(0);
    let project = scene.app.folder(&scene.channel, "Live", &folder);
    let folder = id(&project["workspace"]);
    let on = json!({"id": id(&project), "on": true});
    scene.app.call("project.set_pr_status", on);
    pr::watch(&mut scene.app, &folder, true);
    pr::until_told(&mut scene.app, &folder);

    let found = Command::new("/usr/bin/which").arg("gh").output();
    let gh = String::from_utf8(found.expect("starts").stdout).expect("text");
    let gh = PathBuf::from(gh.trim());
    let version = by_hand(&gh, Args::version());
    println!("{}", String::from_utf8_lossy(&version.stdout));
    let status = compare(&mut scene, &folder, &gh);
    println!("Goober says: {}", status["summary"]);

    for (name, repo, number) in others {
        for (what, args) in [
            ("all", Args::checks(&repo, number)),
            ("required", Args::required(&repo, number)),
        ] {
            let said = by_hand(&gh, args);
            println!("{name}, {what}: {}", said.status);
            println!("  output: {}", String::from_utf8_lossy(&said.stdout));
            println!("  errors: {}", String::from_utf8_lossy(&said.stderr));
        }
    }
}
