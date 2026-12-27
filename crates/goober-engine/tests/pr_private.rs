//! What other people wrote about a pull request goes into the answer for the app
//! and nowhere else, and nothing that Goober does changes anything at GitHub.

mod agents;
mod common;
mod delivery;
mod layout;
mod pr;
mod projws;
mod workspace;

use std::collections::BTreeSet;
use std::path::Path;

use common::is_of_the_pull_requests;
use goober_engine::describe_protocol;
use pr::{MINUTE, Stand, passed, remote, text, with};
use projws::git;
use serde_json::{Value, json};
use workspace::{App, Canary};

/// An engine that writes down as much as it can.
fn stand() -> Stand {
    Stand::with(|command| {
        command.env("GOOBER_LOG", "trace");
    })
}

#[test]
fn untrusted_text() {
    let mut stand = stand();
    let canaries: Vec<_> = (0..12).map(|_| Canary::new()).collect();
    let word = |number: usize| canaries[number].0.as_str();
    let hostile = |number: usize| {
        let it = word(number);
        let long = "z".repeat(10_000);
        format!("{it}\u{202E}\n\u{200B}<img src=x onerror=y>$(touch x);[a](b){long}")
    };
    let owner = format!("a-{}", word(0));
    let branch = format!("fix/{}", word(1));
    remote(&stand.repo, &format!("git@github.com:{owner}/shop.git"));
    git(&stand.repo, &["checkout", "-q", "-b", &branch]);
    let list = stand.list(json!({
        "title": hostile(2), "baseRefName": hostile(3), "headRepositoryOwner": {"login": owner},
        "url": format!("https://github.com/{owner}/shop/pull/41"),
        "reviewDecision": word(4), "mergeStateStatus": word(4), "mergeable": word(4),
    }));
    let fork = with(
        stand.list(json!({"number": 42, "isCrossRepository": true})),
        json!({"title": word(5), "headRepositoryOwner": {"login": word(5)}}),
    );
    stand.say("list", &json!([list[0], fork[0]]));

    let name = word(6);
    let links = [
        format!("https://ci.example.com/{name}"),
        format!("https://xn--{name}-4nf.example/x"),
        format!("javascript:{name}"),
        format!("file:///{name}"),
        format!("http://ci.example.com/{name}"),
        format!("https://{name}:pw@github.com/x"),
        format!("https://github.com:8443/{name}"),
        format!("https://127.0.0.1/{name}"),
        format!("https://[::1]/{name}"),
        format!("https://ci.example.com/{name}\u{202E}"),
        format!("https://ci.example.com/{name}{}", "x".repeat(3_000)),
    ];
    let checks: Vec<_> = links
        .iter()
        .map(|link| {
            let more = json!({
                "name": hostile(7), "workflow": hostile(8), "description": hostile(9),
                "event": word(10), "link": link,
            });
            with(passed(), more)[0].clone()
        })
        .collect();
    let odd = with(passed(), json!({"bucket": word(10), "state": word(10)}));
    stand.say("checks", &json!([checks, vec![odd[0].clone()]].concat()));
    stand.say(
        "required",
        &json!([{"name": hostile(7), "workflow": hostile(8)}]),
    );

    let before = stand.app().query("SELECT max(seq) FROM events");
    stand.turn(true);
    stand.watch(true);
    stand.until_told();
    let status = stand.status();

    // The app gets it, cut and with everything in sight.
    let shown = |value: &Value, number: usize, most: usize| {
        let it = text(value);
        let begin = format!("{}<U+202E><U+000A><U+200B><img src=x", word(number));
        assert!(it.starts_with(&begin), "{it}");
        assert_eq!(it.chars().count(), most);
        assert!(it.ends_with('\u{2026}'));
    };
    let found = &status["pull_request"];
    shown(&found["title"], 2, 300);
    shown(&found["base"], 3, 200);
    assert_eq!(found["holds"], json!([]));
    assert_eq!(found["holds_unknown"], json!(true));
    let list = status["checks"]["list"].as_array().expect("a list");
    assert_eq!(list.len(), links.len() + 1);
    assert_eq!(
        list[0]["bucket"],
        json!("unknown"),
        "the odd one comes first"
    );
    let mut given: Vec<_> = Vec::new();
    for check in &list[1..] {
        shown(&check["name"], 7, 200);
        shown(&check["workflow"], 8, 200);
        shown(&check["description"], 9, 500);
        given.extend(check["link"].is_object().then(|| check["link"].clone()));
    }
    let host = format!("xn--{name}-4nf.example");
    assert_eq!(
        given,
        [
            json!({"address": links[0], "host": "ci.example.com"}),
            json!({"address": links[1], "host": host}),
        ]
    );

    // The assistant gets words and numbers, and none of that.
    let words = stand.words();
    assert_eq!(words["words"][0], json!("Unknown: 1 of 12"));
    assert_eq!(words["counts"]["unknown"], json!(1));
    let mut others = vec![words.to_string()];

    // Answers that are none, and what it says about errors.
    for (name, code) in [("list", 1), ("checks", 0), ("list", 0)] {
        let says = format!(
            "echo 'fatal: {it}' >&2\necho '[{{\"{it}\": {it}'\nexit {code}\n",
            it = word(11)
        );
        stand.say_text(&format!("{name}.sh"), &says);
        let status = stand.look();
        let why = [&status["problem"], &status["checks_problem"]];
        assert!(why.iter().any(|it| it.is_object()), "{status}");
        others.extend(why.map(Value::to_string));
        others.push(stand.words().to_string());
        stand.forget(name);
    }

    for method in ["inbox.list", "inbox.items", "inbox.news", "inbox.count"] {
        others.push(stand.app().call(method, json!({})).to_string());
    }
    stand.turn(false);
    others.extend(stand.app().pushed_so_far().iter().map(Value::to_string));
    others.push(stand.words().to_string());
    for it in &others {
        let found = canaries
            .iter()
            .position(|canary| canary.is_in(it.as_bytes()));
        assert_eq!(found, None, "{it}");
    }

    // Nothing is on the drive either: no event, no row, no line in the log.
    let new = format!("SELECT kind FROM events WHERE seq > {}", before[0][0]);
    let new = stand.app().query(&new).concat();
    assert_eq!(new, ["project.pr_status_set", "project.pr_status_set"]);
    let log = stand.scene.engine.log();
    assert!(
        log.contains("gh has ended") && log.contains("pr.status"),
        "{log}"
    );
    let all: Vec<_> = canaries.iter().collect();
    let found = projws::files_with(&stand.scene.engine, &all);
    assert_eq!(found, [""; 0]);
}

/// Whatever is asked for, a refusal and the log do not repeat it.
#[test]
fn requests_are_not_repeated() {
    let mut stand = stand();
    let canary = Canary::new();
    let word = canary.0.as_str();
    let mut called = BTreeSet::new();
    let mut failures = Vec::new();
    stand.turn(true);
    let (folder, project) = (stand.folder.clone(), stand.project.clone());
    let mut ask = |method: &str, params: Value| {
        called.insert(method.to_owned());
        let answer = stand.app().ask(method, params);
        if answer["error"].is_object() {
            failures.push(answer["error"].to_string());
        }
    };
    for method in ["pr.status", "pr.refresh", "pr.unwatch"] {
        ask(method, json!({ "folder_id": word }));
        ask(method, json!({"folder_id": folder, word: 1}));
        ask(method, json!(word));
    }
    for shown in [json!(true), json!(word)] {
        ask(
            "pr.watch",
            json!({"folder_id": word, "checks_shown": shown}),
        );
    }
    for (id, on) in [(word, json!(true)), (&*project, json!(word))] {
        ask("project.set_pr_status", json!({"id": id, "on": on}));
    }

    let described = describe_protocol();
    let all = described["methods"].as_array().expect("methods").iter();
    let all = all.map(|it| text(&it["name"]));
    let all: BTreeSet<_> = all.filter(|it| is_of_the_pull_requests(it)).collect();
    assert_eq!(called, all, "none was forgotten");
    assert_eq!(failures.len(), 12);
    for failure in &failures {
        assert!(!canary.is_in(failure.as_bytes()), "{failure}");
        assert!(!failure.contains("\"internal\""), "{failure}");
    }
    let found = projws::files_with(&stand.scene.engine, &[&canary]);
    assert_eq!(found, [""; 0]);
    assert_eq!(stand.starts(), [""; 0]);
}

/// There is nobody in the engine who could pass anything of it on.
/// `scripts/check-gh-calls.sh` looks at what `gh` is started with, and
/// `scripts/check-tool-registry.sh` at who may ask.
#[test]
fn read_only_and_registry() {
    let described = describe_protocol();
    let all = described["methods"].as_array().expect("methods").iter();
    let all: Vec<_> = all
        .map(|it| text(&it["name"]))
        .filter(|it| is_of_the_pull_requests(it))
        .collect();
    let known = [
        "pr.refresh",
        "pr.status",
        "pr.unwatch",
        "pr.watch",
        "project.set_pr_status",
    ];
    assert_eq!(all, known);

    let top = Path::new(env!("CARGO_MANIFEST_DIR"));
    let is_own = |name: &str| name.starts_with("services/pr_status");
    let mut parts = 0;
    for (name, source) in layout::sources(top) {
        // Only what time it is.
        let source = source.replace("services::chat::now_ms", "");
        let of_it = [
            "goober_pr::",
            "pr_statuses",
            "PrStatuses",
            "status_in_words",
        ];
        if is_own(&name) {
            parts += 1;
            // Those that it asks. None of them is told anything.
            let asks = [
                "changes",
                "files",
                "project_workspace",
                "project_workspace_runner",
                "workspace",
            ];
            // In the parts of it, `super` is the service itself.
            let is_top = name == "services/pr_status.rs";
            let others = source.split("services::").skip(1);
            let beside = source.split("use super::").skip(usize::from(is_top));
            let all = others.chain(beside.take(if is_top { 99 } else { 0 }));
            for other in all.filter_map(|it| it.split([':', ';', ',']).next()) {
                assert!(asks.contains(&other), "{name} uses {other}");
            }
        } else if name == "services/work_overview.rs" {
            // It repeats what somebody has looked up, and can do nothing else.
            let flat: String = source.split_whitespace().collect();
            let asked = flat.split("self.pull_requests.").skip(1);
            let asked: Vec<_> = asked.filter_map(|it| it.split('(').next()).collect();
            assert_eq!(asked, ["remembered"], "in {name}");
        } else if name != "services/mod.rs" {
            let found = of_it.iter().find(|it| source.contains(**it));
            assert_eq!(found, None, "in {name}");
        }
    }
    assert_eq!(parts, 8);
    for other in ["goober-chat", "goober-tasks", "goober-agents", "goober-pty"] {
        for (name, source) in layout::sources(&top.join("..").join(other)) {
            assert!(!source.contains("goober_pr::"), "{other}: {name}");
        }
    }
}

/// Turning it off while a look goes on keeps its answer from being used.
#[test]
fn nothing_comes_back_after_the_switch() {
    let mut stand = Stand::looked_at();
    let slow = "echo x >>\"$say/began\"\nwhile [ ! -e \"$say/go\" ]; do /bin/sleep 0.01; done\n\
                /bin/cat \"$say/list.json\"\n";
    stand.say_text("list.sh", slow);
    stand.pass(MINUTE);
    let began = stand.says().join("began");
    common::wait_for("the look", || pr::lines(&began).pop());
    stand.turn(false);
    stand.turn(true);
    projws::write(&stand.says().join("go"), "");
    assert_eq!(stand.status()["state"], json!("not_read"));
    assert_eq!(stand.watching(), json!(0));
    stand.app().pushed_so_far();
    // It has to be watched again.
    stand.watch(false);
    stand.until_told();
    assert_eq!(stand.status()["state"], json!("read"));
}

#[test]
fn pr_docs() {
    let all = include_str!("../../../docs/SECURITY.md");
    // The lines are only broken to fit on a page.
    let all = all.split_whitespace().collect::<Vec<_>>().join(" ");
    for phrase in [
        "## Pull request status",
        "the owner and the name of the repository, the name of the branch and the number of the \
         pull request",
        "Goober holds no token for GitHub",
        "the environment of `gh` is a fixed list",
        "at most 15 seconds, and at most 1 MiB",
        "`gh` is not in a sandbox",
        "What was read is kept in memory only",
        "Nobody has checked these with the real program yet",
    ] {
        assert_eq!(all.matches(phrase).count(), 1, "{phrase}");
    }
}
