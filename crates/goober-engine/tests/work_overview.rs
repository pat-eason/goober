//! The list of all work says what the folders, the pull requests and the projects
//! say, and asks nobody else for it.

mod agents;
mod common;
mod delivery;
mod pr;
mod projws;
mod workspace;

use std::fs;

use agents::Yard;
use delivery::Follower;
use pr::{Stand, mixed};
use projws::{Scene, commit, git, write};
use serde_json::{Value, json};
use workspace::{App, Canary, id};

/// As it is known. No folder is looked at for this.
fn overview(app: &mut Follower) -> Vec<Value> {
    let mut answer = app.call("work.overview", json!({"look_at": []}));
    let items = answer["items"].take();
    items.as_array().expect("a list").clone()
}

fn of(app: &mut Follower, project: &str) -> Value {
    let all = overview(app);
    let one = all.into_iter().find(|it| it["project_id"] == project);
    one.expect("the project is in it")
}

/// The same after somebody has looked at the folder once more.
fn looked_at(app: &mut Follower, project: &str) -> Value {
    app.call("test.work_fresh", json!({"seconds": 0}));
    app.call("work.overview", json!({"look_at": [project]}));
    seen_again(app, project)
}

/// The same once the look that somebody has asked for is over.
fn seen_again(app: &mut Follower, project: &str) -> Value {
    let changed = loop {
        let message = app.next();
        if message["kind"] == json!("work.changed") {
            break message;
        }
    };
    assert_eq!(changed["payload"], json!({"project_id": project}));
    of(app, project)
}

/// Each number is the one that whoever opens the changes gets to see.
#[test]
fn facts_equal_their_sources() {
    let mut scene = Scene::new();
    let tree = scene.tree("shop", |main| {
        write(&main.join("a"), "a\nb\n");
        write(&main.join("gone"), "1\n2\n3\n");
        write(&main.join("picture"), "\0\u{1}\0");
        commit(main, "two");
    });
    scene.app.subscribe(0);
    let first = of(&mut scene.app, &tree.project);
    assert_eq!(first["changes"], json!({"state": "not_read"}));
    assert_eq!(first["folder_id"], tree.id);
    let nothing = looked_at(&mut scene.app, &tree.project);
    let numbers = |it: &Value| {
        ["files", "added", "removed", "uncommitted"]
            .map(|name| it["changes"][name].as_u64().expect("a number"))
    };
    assert_eq!(numbers(&nothing), [0, 0, 0, 0]);
    assert_eq!(nothing["changes"]["is_all"], true);

    write(&tree.path.join("committed"), "tea\ncoffee\n");
    commit(&tree.path, "own");
    write(&tree.path.join("a"), "a\nc\nd\n");
    write(&tree.path.join("new/file"), "1\n2\n3");
    write(&tree.path.join("picture"), "\0\u{2}\0");
    fs::remove_file(tree.path.join("gone")).expect("removes");
    let item = looked_at(&mut scene.app, &tree.project);
    let changes = scene.changes(&tree.id, "since_base");
    let files = changes["files"].as_array().expect("a list");
    let sum = |of: &str| {
        let lines = files.iter().map(|it| it["lines"][of].as_u64());
        lines.map(Option::unwrap_or_default).sum::<u64>()
    };
    let uncommitted = scene.changes(&tree.id, "uncommitted");
    let expected = [
        changes["count"].as_u64().expect("a number"),
        sum("added"),
        sum("removed"),
        uncommitted["count"].as_u64().expect("a number"),
    ];
    assert_eq!(numbers(&item), expected);
    assert_eq!(expected, [5, 7, 4, 4]);
    assert_eq!(item["changes"]["is_all"], true);

    // The branch is the one that is there now, and not the one it began with.
    let branch = git(&tree.path, &["rev-parse", "--abbrev-ref", "HEAD"]);
    assert_eq!(item["changes"]["branch"], branch);
    git(&tree.path, &["checkout", "-q", "-b", "other/name"]);
    let item = looked_at(&mut scene.app, &tree.project);
    assert_eq!(item["changes"]["branch"], "other/name");
    git(&tree.path, &["checkout", "-q", "--detach"]);
    let item = looked_at(&mut scene.app, &tree.project);
    assert_eq!(item["changes"]["branch"], Value::Null);
}

/// A look counts for a while, but not for what a tool has done until it stopped.
/// Its user comes for just that.
#[test]
fn seen_again_when_a_tool_has_stopped() {
    let mut yard = Yard::new();
    let tree = yard.scene.tree("shop", |_| {});
    yard.scene.app.subscribe(0);
    yard.scene
        .app
        .call("test.work_fresh", json!({"seconds": 3_600}));
    let files = |it: &Value| it["changes"]["files"].as_u64().expect("a number");
    let ask = json!({"look_at": [tree.project]});

    yard.scene.app.call("work.overview", ask.clone());
    let first = seen_again(&mut yard.scene.app, &tree.project);
    assert_eq!(files(&first), 0);

    let (run, mut tool) = yard.start(json!({"project_id": tree.project}));
    tool.prompted();
    yard.until(&run, "working");
    write(&tree.path.join("tea"), "green\n");
    // While it is at work nothing is looked at more often than for anything else.
    yard.scene.app.call("work.overview", ask.clone());
    assert_eq!(
        of(&mut yard.scene.app, &tree.project)["changes"],
        first["changes"]
    );

    tool.done();
    yard.until(&run, "done");
    yard.scene.app.call("work.overview", ask.clone());
    let then = seen_again(&mut yard.scene.app, &tree.project);
    assert_eq!(files(&then), 1);
    // Once is enough.
    yard.scene.app.call("work.overview", ask);
    assert_eq!(
        of(&mut yard.scene.app, &tree.project)["changes"],
        then["changes"]
    );
}

/// What cannot be looked at says so, and nobody asks git about it. What is put
/// away is not in the list.
#[test]
fn folders_without_numbers() {
    let mut scene = Scene::new();
    let plain = scene.real.join("plain");
    fs::create_dir(&plain).expect("creates");
    let channel = scene.channel.clone();
    let plain = id(&scene.app.folder(&channel, "Plain", &plain));
    let tree = scene.tree("shop", |_| {});
    scene.app.subscribe(0);
    let item = looked_at(&mut scene.app, &plain);
    let no_repository = json!({"state": "unknown", "code": "diff_unavailable"});
    assert_eq!(item["changes"], no_repository);

    looked_at(&mut scene.app, &tree.project);
    let become_missing = json!({"workspace": tree.id, "state": "missing"});
    scene.app.call("test.become", become_missing);
    let gone = json!({"state": "unknown", "code": "workspace_not_ready"});
    assert_eq!(of(&mut scene.app, &tree.project)["changes"], gone);

    let close = json!({"id": plain});
    scene.app.call("project.close", close);
    assert_eq!(overview(&mut scene.app).len(), 1);
    let archive = json!({ "id": channel });
    scene.app.call("channel.archive", archive);
    assert_eq!(overview(&mut scene.app), Vec::<Value>::new());
}

/// The one where something happened last is first.
#[test]
fn the_last_one_is_first() {
    let mut scene = Scene::new();
    let mut made = |name: &str| {
        let folder = scene.real.join(name);
        fs::create_dir(&folder).expect("creates");
        let channel = scene.channel.clone();
        id(&scene.app.folder(&channel, name, &folder))
    };
    let (first, second) = (made("first"), made("second"));
    let order = |scene: &mut Scene| -> Vec<Value> {
        let all = overview(&mut scene.app);
        all.iter().map(|it| it["project_id"].clone()).collect()
    };
    assert_eq!(order(&mut scene), [json!(second), json!(first)]);
    let before = of(&mut scene.app, &first)["last_at"].as_i64();
    let agent = scene.app.agent("margo");
    let session = json!({"project_id": first, "agents": [agent]});
    scene.app.call("session.create", session);
    assert_eq!(order(&mut scene), [json!(first), json!(second)]);
    assert!(of(&mut scene.app, &first)["last_at"].as_i64() >= before);
}

/// `gh` starts for whoever has a pull request on the screen, and never for this.
/// What it said is here, without a word of what somebody wrote at GitHub.
#[test]
fn github_asked_as_before() {
    let mut stand = Stand::new();
    stand.say("checks", &mixed());
    let project = stand.project.clone();
    let off = looked_at(stand.app(), &project);
    assert_eq!(off["pr_status_on"], false);
    assert_eq!(off["pull_request"], Value::Null);
    stand.turn(true);
    let on = looked_at(stand.app(), &project);
    assert_eq!(on["pr_status_on"], true);
    assert_eq!(on["pull_request"], Value::Null);
    assert_eq!(stand.starts(), Vec::<String>::new());

    stand.watch(false);
    stand.until_told();
    let starts = stand.starts().len();
    let known = stand.status();
    let mut read = looked_at(stand.app(), &project)["pull_request"].take();
    assert_eq!(stand.starts().len(), starts);
    for part in [
        "asked",
        "summary",
        "freshness",
        "other_open",
        "checks_problem",
    ] {
        assert_eq!(read[part], known[part], "{part}");
    }
    assert_eq!(read["checks"]["counts"], known["checks"]["counts"]);
    assert_eq!(read["checks"]["list"], json!([]));
    assert_ne!(known["checks"]["list"], json!([]));
    let pull_request = read["pull_request"].take();
    for part in ["number", "state", "draft", "mergeable", "review", "holds"] {
        assert_eq!(pull_request[part], known["pull_request"][part], "{part}");
    }
    assert_eq!(pull_request["title"], "");
    assert_eq!(pull_request["base"], "");
    assert_eq!(pull_request["link"], Value::Null);

    // One commit more, and nobody says that the checks are about it.
    write(&stand.repo.join("more"), "more\n");
    commit(&stand.repo, "more");
    let read = looked_at(stand.app(), &project)["pull_request"].take();
    assert_eq!(read["freshness"]["is_current"], false);
    assert_eq!(read["freshness"]["commit"], "unknown");
    // On another branch it is another one, which nobody has read about.
    git(&stand.repo, &["checkout", "-q", "-b", "feature/coffee"]);
    let other = looked_at(stand.app(), &project);
    assert_eq!(other["pull_request"], Value::Null);
    git(&stand.repo, &["checkout", "-q", "feature/tea"]);
    stand.turn(false);
    let off = looked_at(stand.app(), &project);
    assert_eq!(off["pull_request"], Value::Null);
    assert_eq!(stand.starts().len(), starts);
}

/// The names of branches and what is in pull requests are in no event and in no
/// log.
#[test]
fn no_text_leaks_to_the_list_read() {
    let mut stand = Stand::with(|command| {
        command.env("GOOBER_LOG", "trace");
    });
    let [branch, title] = [Canary::new(), Canary::new()];
    git(&stand.repo, &["checkout", "-q", "-b", &branch.0]);
    let list = stand.list(json!({ "title": title.0 }));
    stand.say("list", &list);
    stand.turn(true);
    stand.watch(false);
    stand.until_told();
    let project = stand.project.clone();
    let item = looked_at(stand.app(), &project);
    assert_eq!(item["changes"]["branch"], branch.0);
    assert_eq!(item["pull_request"]["pull_request"]["number"], 41);
    assert!(!title.is_in(item.to_string().as_bytes()));
    for message in stand.app().pushed_so_far() {
        let said = message.to_string();
        assert!(!branch.is_in(said.as_bytes()), "{said}");
    }
    assert!(stand.scene.engine.log().contains("work.overview"));
    let found = projws::files_with(&stand.scene.engine, &[&branch, &title]);
    assert_eq!(found, [""; 0]);
}
