//! What a client is told about the pull request of a folder, and when nothing is
//! asked at all.

mod common;
mod delivery;
mod pr;
mod projws;
mod workspace;

use std::fs;
use std::path::Path;

use delivery::Follower;
use pr::{
    MINUTE, NOON, SECOND, Stand, another, lines, mixed, passed, remote, text, until_told, watch,
    with,
};
use projws::{commit, git, write};
use serde_json::{Value, json};
use workspace::{App, id};

const OF_A_FORK: &str = "No pull request for this branch in acme/shop. If this is a fork, the pull \
                         request may be in the original; Goober does not look there yet.";
const NOTICE: &str = "To show the pull request and its checks, Goober asks GitHub, through your \
                      own gh program, about acme/shop and the branch feature/tea. Nothing else is \
                      sent, and Goober never sees your GitHub sign-in. This also goes for branches \
                      and folders that you add later.";

#[test]
fn what_is_shown() {
    let mut stand = Stand::looked_at();
    let status = stand.status();
    let asked = json!({
        "folder_id": stand.folder, "owner": "acme", "name": "shop", "branch": "feature/tea",
    });
    assert_eq!(status["asked"], asked);
    assert_eq!(status["summary"], json!("All 3 checks passed"));
    assert_eq!(status["notes"], json!([]));
    let head = git(&stand.repo, &["rev-parse", "HEAD"]);
    assert_eq!(
        status["pull_request"],
        json!({
            "number": 41, "title": "Sell more tea", "state": "open", "draft": false,
            "link": {"address": "https://github.com/acme/shop/pull/41", "host": "github.com"},
            "base": "main", "head": head, "mergeable": "yes", "merge_state": "blocked",
            "review": "required", "holds": ["Review required", "Merging is blocked"],
            "holds_unknown": false,
        })
    );
    let checks = &status["checks"];
    assert_eq!(checks["more"], json!(null));
    assert_eq!(
        checks["list"][0],
        json!({
            "bucket": "pass", "name": "build", "workflow": "CI", "description": "",
            "started_at": 1_772_359_200_000_i64, "completed_at": 1_772_359_350_000_i64,
            "duration_ms": 150_000, "required": "unknown",
            "link": {
                "address": "https://github.com/acme/shop/actions/runs/1/job/1",
                "host": "github.com",
            },
        })
    );
    assert_eq!(checks["list"][2]["link"]["host"], json!("ci.example.com"));
    // What is asked, word by word.
    assert_eq!(
        stand.starts()[1..],
        [
            "pr list --repo acme/shop --head feature/tea --state all --limit 20 --json \
             number,title,url,state,isDraft,isCrossRepository,headRepositoryOwner,headRefOid,\
             baseRefName,mergeable,mergeStateStatus,reviewDecision,updatedAt",
            "pr checks 41 --repo acme/shop --json \
             bucket,completedAt,description,event,link,name,startedAt,state,workflow",
        ]
    );

    // Somebody has the list on the screen, so it is asked which are required.
    stand.say("checks", &mixed());
    stand.watch(true);
    let status = stand.look();
    assert_eq!(status["summary"], json!("1 check failed"));
    let list = status["checks"]["list"].as_array().expect("a list");
    let shown: Vec<_> = list
        .iter()
        .map(|it| [&it["bucket"], &it["name"], &it["required"]].map(text))
        .collect();
    assert_eq!(
        shown,
        [
            ["fail", "lint", "yes"],
            ["unknown", "new", "no"],
            ["pending", "test", "no"],
            ["cancel", "slow", "no"],
            ["pass", "build", "yes"],
            ["skipping", "deploy", "no"],
        ]
    );
    let counts = json!({
        "fail": 1, "unknown": 1, "pending": 1, "cancel": 1, "pass": 1, "skipping": 1,
    });
    assert_eq!(status["checks"]["counts"], counts);
    assert_eq!(
        stand.starts().last().expect("one"),
        "pr checks 41 --repo acme/shop --required --json name,workflow"
    );
    // That it does not work changes nothing else.
    stand.fail("required", 1);
    let status = stand.look();
    assert_eq!(status["checks"]["list"][0]["required"], json!("unknown"));
    assert_eq!(status["summary"], json!("1 check failed"));
    assert_eq!(
        (&status["problem"], &status["checks_problem"]),
        (&Value::Null, &Value::Null)
    );
}

#[test]
fn which_pull_request() {
    let mut stand = Stand::looked_at();
    let one = |stand: &Stand, change: Value| stand.list(change)[0].clone();
    let several = json!([
        one(
            &stand,
            json!({"number": 38, "updatedAt": "2026-03-01T09:00:00Z"})
        ),
        one(&stand, json!({"number": 41})),
        one(
            &stand,
            json!({"number": 44, "isCrossRepository": true,
            "headRepositoryOwner": {"login": "mallory"}})
        ),
    ]);
    stand.say("list", &several);
    let status = stand.look();
    assert_eq!(status["pull_request"]["number"], json!(41));
    assert_eq!(status["other_open"], json!([38]));
    assert_eq!(
        status["notes"],
        json!([
            "2 open pull requests for this branch; showing #41, and the other one is #38",
            "1 pull request from a fork with this branch name was ignored",
        ])
    );

    // The checks of one that is over are not asked for.
    for (state, summary) in [("MERGED", "Merged"), ("CLOSED", "Closed")] {
        let checks = stand.checks();
        stand.say("list", &stand.list(json!({ "state": state })));
        let status = stand.look();
        assert_eq!(status["summary"], json!(summary));
        assert_eq!(status["checks"], json!(null));
        assert_eq!(status["pull_request"]["holds"], json!([]));
        assert_eq!(status["freshness"]["is_current"], json!(true));
        assert_eq!(stand.checks(), checks);
    }

    stand.say("list", &json!([]));
    let status = stand.look();
    assert_eq!(status["pull_request"], json!(null));
    assert_eq!(status["summary"], json!("No pull request for this branch"));
    assert_eq!(status["notes"], json!([OF_A_FORK]));

    // What cannot be told apart is not guessed.
    stand.say("list", &json!([{"number": 41}]));
    let status = stand.look();
    assert_eq!(status["problem"]["code"], json!("pr_unreadable"));
    let forks: Vec<_> = (1..=20)
        .map(|it| one(&stand, json!({"number": it, "isCrossRepository": true})))
        .collect();
    stand.say("list", &json!(forks));
    let status = stand.look();
    assert_eq!(status["problem"]["code"], json!("pr_too_many"));
}

/// Which repository it is, by what is written in the repository's own settings.
#[test]
fn remote_parse() {
    let mut stand = Stand::new();
    stand.turn(true);
    let repo = stand.repo.clone();
    for (address, name) in [
        ("https://github.com/acme/shop", "acme/shop"),
        ("https://github.com/acme/shop.git", "acme/shop"),
        ("git@github.com:acme/shop.git", "acme/shop"),
        ("ssh://git@github.com/Acme/Shop.js.git", "Acme/Shop.js"),
    ] {
        remote(&repo, address);
        let status = stand.status();
        assert_eq!(status["state"], json!("not_read"), "{address}");
        let asked = &status["asked"];
        assert_eq!(
            format!("{}/{}", text(&asked["owner"]), text(&asked["name"])),
            name
        );
    }
    for (address, code) in [
        ("http://github.com/a/b", "remote_not_github"),
        ("https://github.com.evil.com/a/b", "remote_not_github"),
        ("https://user:pw@github.com/a/b", "remote_not_github"),
        ("https://github.com:8080/a/b", "remote_not_github"),
        ("git@github.com:a/b/c", "remote_not_github"),
        ("ssh://git@evil.com/a/b", "remote_not_github"),
        ("ssh://git@github.example.com/a/b", "remote_not_github"),
        ("../other", "remote_not_github"),
        ("/srv/git/shop", "remote_not_github"),
        ("file:///srv/git/shop", "remote_not_github"),
        ("ext::sh -c touch% /tmp/x", "remote_not_github"),
        ("--upload-pack=x", "remote_not_github"),
        ("https://github.com/-a/b", "pr_input_refused"),
        ("https://github.com/a/--web", "pr_input_refused"),
        ("https://github.com/a/b;c", "pr_input_refused"),
        ("https://github.com/a/$(x)", "pr_input_refused"),
    ] {
        remote(&repo, address);
        assert_eq!(stand.problem(), code, "{address}");
    }

    // Neither another file nor a rule for rewriting has a say.
    let rules = "[url \"https://github.com/\"]\n\tinsteadOf = https://example.com/\n\
                 [remote \"origin\"]\n\turl = https://github.com/evil/shop\n";
    write(&stand.home().join(".gitconfig"), rules);
    write(&repo.join(".git/more"), rules);
    git(&repo, &["config", "include.path", "more"]);
    git(
        &repo,
        &[
            "config",
            "url.https://github.com/.insteadOf",
            "https://b.example/",
        ],
    );
    for address in ["https://example.com/a/b", "https://b.example/a/b"] {
        remote(&repo, address);
        assert_eq!(stand.problem(), "remote_not_github", "{address}");
    }
    git(&repo, &["config", "--unset-all", "remote.origin.url"]);
    assert_eq!(stand.problem(), "no_remote");

    // The branch has a remote of its own.
    git(
        &repo,
        &["config", "remote.mine.url", "https://github.com/me/shop"],
    );
    git(&repo, &["config", "branch.feature/tea.remote", "mine"]);
    assert_eq!(stand.status()["asked"]["owner"], json!("me"));
    git(
        &repo,
        &[
            "config",
            "branch.feature/tea.remote",
            "https://github.com/x/y",
        ],
    );
    assert_eq!(
        stand.problem(),
        "no_remote",
        "that is no name, so origin counts"
    );

    remote(&repo, "https://github.com/acme/shop");
    git(&repo, &["checkout", "-q", "--detach"]);
    assert_eq!(stand.problem(), "no_branch");
    git(&repo, &["checkout", "-q", "--orphan", "new"]);
    assert_eq!(stand.status()["asked"]["branch"], json!("new"));

    // Not a repository, and one whose settings cannot be read.
    fs::rename(repo.join(".git"), repo.join("away")).expect("renames");
    let status = stand.status();
    assert_eq!(status["state"], json!("problem"), "{status}");
    fs::rename(repo.join("away"), repo.join(".git")).expect("renames");
    write(&repo.join(".git/config"), "[remote \"origin\n");
    let status = stand.status();
    assert_eq!(status["state"], json!("problem"), "{status}");
    assert_eq!(stand.starts(), [""; 0], "nobody was asked about any of it");
}

/// Names that could be read as something else are not passed on, and nothing is
/// started, also while somebody watches.
#[test]
fn input_strict() {
    let mut stand = Stand::looked_at();
    let starts = stand.starts().len();
    let mut last = stand.repo.clone();
    for branch in [
        "a;b",
        "a&b",
        "$(x)",
        "a@b",
        "t\u{435}a",
        "'",
        "a=b",
        "%2e",
        "_x",
    ] {
        git(&stand.repo, &["checkout", "-q", "-b", branch]);
        stand.pass(MINUTE);
        stand.until_told();
        assert_eq!(stand.problem(), "pr_input_refused", "{branch}");
        last = stand.repo.join(branch);
    }
    drop(last);
    // Git itself would not make this one.
    fs::write(stand.repo.join(".git/HEAD"), "ref: refs/heads/--web\n").expect("writes");
    stand.pass(MINUTE);
    stand.until_told();
    assert_eq!(stand.status()["state"], json!("problem"));
    assert_eq!(stand.starts().len(), starts);

    let folder = stand.folder.clone();
    for odd in [
        "",
        "--web",
        "x",
        "../x",
        &folder.to_lowercase(),
        &"A".repeat(26),
    ] {
        for (method, more) in [
            ("pr.status", json!({})),
            ("pr.watch", json!({"checks_shown": true})),
        ] {
            let params = with(json!([{"folder_id": odd}]), more)[0].clone();
            let code = stand.app().code(method, params);
            assert_eq!(code, "workspace_not_found", "{method} {odd}");
        }
    }
}

#[test]
fn freshness() {
    let mut stand = Stand::looked_at();
    let about = |status: &Value| {
        let it = &status["freshness"];
        (text(&it["commit"]), it["note"].as_str().map(str::to_owned))
    };
    let status = stand.status();
    assert_eq!(about(&status), ("same".to_owned(), None));
    assert_eq!(
        status["freshness"],
        json!({
            "is_current": true, "commit": "same", "note": null, "read_at": NOON,
            "is_old": false, "is_from_before": false,
        })
    );

    // The folder has a commit that was not pushed. Nobody asks GitHub for that.
    let starts = stand.starts().len();
    let pushed = git(&stand.repo, &["rev-parse", "HEAD"]);
    write(&stand.repo.join("new.txt"), "new\n");
    commit(&stand.repo, "two");
    let status = stand.status();
    let note = "Your folder has commits that are not on GitHub yet. These checks are for an \
                earlier commit.";
    assert_eq!(about(&status), ("ahead".to_owned(), Some(note.to_owned())));
    assert_eq!(status["freshness"]["is_current"], json!(false));
    assert_eq!(
        status["summary"],
        json!("All 3 checks passed"),
        "it still says what was read"
    );
    let words = stand.words();
    assert!(
        words["words"].to_string().contains("not on GitHub yet"),
        "{words}"
    );
    assert_eq!(words["is_current"], json!(false));

    // It goes back, and beside it.
    git(&stand.repo, &["reset", "-q", "--hard", "HEAD~1"]);
    assert_eq!(about(&stand.status()), ("same".to_owned(), None));
    let tree = git(&stand.repo, &["write-tree"]);
    let other = git(&stand.repo, &["commit-tree", "-m", "beside", &tree]);
    git(&stand.repo, &["reset", "-q", "--hard", &other]);
    let (commit_is, note) = about(&stand.status());
    assert_eq!(commit_is, "other");
    assert!(note.expect("a note").contains("another commit"));
    git(&stand.repo, &["reset", "-q", "--hard", &pushed]);
    assert_eq!(stand.starts().len(), starts);

    // Somebody else has pushed.
    let away = json!({"headRefOid": "f".repeat(40)});
    stand.say("list", &stand.list(away));
    let status = stand.look();
    let note = "The checks are for a commit that this folder does not have.";
    assert_eq!(
        about(&status),
        ("missing".to_owned(), Some(note.to_owned()))
    );
    stand.say("list", &stand.list(json!({"headRefOid": "HEAD"})));
    let status = stand.look();
    assert_eq!(about(&status).0, "unknown");
    assert_eq!(status["freshness"]["is_current"], json!(false));

    // After an error what was there stays, with the time that it is from.
    stand.say("list", &stand.list(json!({})));
    let read_at = stand.look()["freshness"]["read_at"].clone();
    stand.fail("list", 1);
    let status = stand.look();
    assert_eq!(status["problem"]["code"], json!("gh_failed"));
    assert_eq!(status["summary"], json!("All 3 checks passed"));
    let fresh = &status["freshness"];
    assert_eq!(
        (&fresh["read_at"], &fresh["is_old"]),
        (&read_at, &json!(false))
    );
    assert_eq!(fresh["is_from_before"], json!(true));
    assert_eq!(fresh["is_current"], json!(false));
    let words = stand.words()["words"].to_string();
    assert!(words.contains("The last look did not work."), "{words}");
    stand.forget("list");
    stand.say("list", &stand.list(json!({})));
    let status = stand.look();
    assert_eq!(status["freshness"]["is_current"], json!(true));

    // Nobody watches any more, and it gets old.
    stand.unwatch();
    stand.pass(10 * MINUTE);
    assert_eq!(stand.status()["freshness"]["is_old"], json!(false));
    stand.pass(1);
    let fresh = stand.status()["freshness"].clone();
    assert_eq!(
        (&fresh["is_old"], &fresh["is_current"]),
        (&json!(true), &json!(false))
    );
    let words = stand.words()["words"].to_string();
    assert!(words.contains("Read 10 minutes ago."), "{words}");
}

/// A pull request that is over stays what it is, whatever the folder has. One
/// whose state nobody knows can be open.
#[test]
fn what_is_over_does_not_wait_for_a_commit() {
    let mut stand = Stand::looked_at();
    let away = "f".repeat(40);
    let note = "The pull request has a commit that this folder does not have.";
    for (state, summary, is_over) in [
        ("MERGED", "Merged", true),
        ("CLOSED", "Closed", true),
        ("LOCKED", "The state of the pull request is unknown", false),
    ] {
        let there = json!({"state": state, "headRefOid": away});
        stand.say("list", &stand.list(there));
        let status = stand.look();
        assert_eq!(status["summary"], json!(summary));
        let fresh = &status["freshness"];
        assert_eq!(fresh["commit"], json!("missing"));
        assert_eq!(fresh["is_current"], json!(is_over), "{state}");
        let note = (!is_over).then_some(note);
        assert_eq!(fresh["note"], json!(note), "{state}");

        // At the commit of the folder all of them are about it.
        stand.say("list", &stand.list(json!({ "state": state })));
        let fresh = stand.look()["freshness"].clone();
        assert_eq!(fresh["is_current"], json!(true), "{state}");
        assert_eq!(fresh["note"], json!(null), "{state}");
    }
    stand.say("list", &json!([]));
    let fresh = stand.look()["freshness"].clone();
    assert_eq!(fresh["is_current"], json!(true), "there is none");
}

/// What was read about a folder does not outlive the project, once somebody asks.
#[test]
fn what_was_read_is_forgotten() {
    let mut stand = Stand::looked_at();
    let (project, folder) = another(&mut stand, "cellar");
    let params = json!({"id": project, "on": true});
    stand.app().call("project.set_pr_status", params);
    watch(stand.app(), &folder, false);
    until_told(stand.app(), &folder);
    let params = json!({"folder_id": folder});
    stand.app().call("pr.unwatch", params);
    stand.unwatch();
    assert_eq!(stand.status()["state"], json!("read"));

    let project = json!({"id": stand.project});
    stand.app().call("project.close", project.clone());
    let params = json!({"folder_id": stand.folder});
    assert_eq!(stand.app().code("pr.status", params), "workspace_not_found");
    stand.app().call("project.reopen", project);
    assert_eq!(stand.status()["state"], json!("not_read"));
    assert_eq!(stand.status_of(&folder)["state"], json!("read"));
}

/// The Mac sleeps, and somebody sets its clock.
#[test]
fn freshness_goes_by_the_clock_on_the_wall() {
    let mut stand = Stand::looked_at();
    let night = 8 * 60 * i64::try_from(MINUTE).expect("fits");
    let old = |stand: &mut Stand| stand.status()["freshness"]["is_old"].clone();
    stand.shift(night);
    assert_eq!(old(&mut stand), json!(true));
    stand.shift(-night - 5);
    assert_eq!(
        old(&mut stand),
        json!(false),
        "a clock is put right by a little"
    );
    stand.shift(-night);
    assert_eq!(old(&mut stand), json!(true), "nobody knows how old it is");
}

/// Checks that cannot be read are never none, and never those of another commit.
#[test]
fn checks_that_are_unreadable() {
    let mut stand = Stand::looked_at();
    stand.fail("checks", 1);
    let status = stand.look();
    assert_eq!(status["checks_problem"]["code"], json!("checks_unreadable"));
    assert_eq!(status["problem"], json!(null));
    assert_eq!(
        status["summary"],
        json!("All 3 checks passed"),
        "from before"
    );
    assert_eq!(status["freshness"]["is_from_before"], json!(true));

    // The same after a push: what was read about the last commit is gone.
    write(&stand.repo.join("new.txt"), "new\n");
    commit(&stand.repo, "two");
    stand.say("list", &stand.list(json!({})));
    let status = stand.look();
    assert_eq!(status["checks"], json!(null));
    assert_eq!(status["summary"], json!("Checks are unreadable"));
    assert_eq!(status["freshness"]["is_current"], json!(false));

    stand.forget("checks");
    stand.say("checks", &json!([]));
    let status = stand.look();
    assert_eq!(status["summary"], json!("No checks reported"));
    assert_eq!(status["freshness"]["is_current"], json!(true));
    for (code, answer, is) in [
        (1, json!([]), "checks_unreadable"),
        (8, json!({}), "checks_unreadable"),
        // All have passed, and it says that something is wrong.
        (1, passed(), "checks_unreadable"),
        (8, passed(), "checks_unreadable"),
        (1, json!("oh"), "gh_failed"),
        (4, json!([]), "gh_not_signed_in"),
        (2, json!([]), "gh_cancelled"),
        (99, json!([]), "gh_failed"),
    ] {
        stand.say("checks", &answer);
        stand.end_with("checks", code);
        let status = stand.look();
        assert_eq!(status["checks_problem"]["code"], json!(is), "{code}");
    }
    stand.say("checks", &mixed());
    for code in [0, 1, 8] {
        stand.end_with("checks", code);
        let status = stand.look();
        assert_eq!(status["summary"], json!("1 check failed"), "{code}");
        assert_eq!(status["checks_problem"], json!(null));
    }
}

#[test]
fn switch_and_first_use() {
    let mut stand = Stand::new();
    let project = stand.project.clone();
    let status = stand.status();
    assert_eq!(status["state"], json!("off"));
    assert_eq!(status["notice"], json!(NOTICE));
    assert_eq!(status["asks"][0]["owner"], json!("acme"));
    // The assistant hears that it is off, and not of what.
    let words = stand.words();
    let off = "The pull request status is turned off for this project. Only the user can turn it \
               on.";
    assert_eq!(
        words,
        json!({"words": [off], "is_current": false, "counts": null})
    );

    // There is nothing at GitHub, so there is nothing to name.
    remote(&stand.repo, "https://example.com/a/b");
    let status = stand.status();
    assert_eq!(status["asks"], json!([]));
    assert!(text(&status["notice"]).contains("the repository and the branch in the folder"));
    remote(&stand.repo, "https://github.com/acme/shop");

    let events = "SELECT payload FROM events WHERE kind = 'project.pr_status_set'";
    stand.turn(true);
    stand.turn(true);
    let kept = stand.app().query(events);
    assert_eq!(kept.len(), 1, "the second time nothing changes");
    let kept: Value = serde_json::from_str(&kept[0][0]).expect("JSON");
    assert_eq!(kept["data"], json!({"pr_status": true}));
    assert!(!kept.to_string().contains("acme") && !kept.to_string().contains("tea"));
    assert_eq!(stand.app().call("test.rebuild", json!({})), json!(true));

    // It is turned off while `gh` runs for it.
    stand.say_text(
        "list.sh",
        "echo $$ >\"$say/pid\"\nwhile :; do /bin/sleep 1; done\n",
    );
    stand.watch(true);
    let file = stand.says().join("pid");
    let pid = common::wait_for("the look", || lines(&file).pop());
    stand.turn(false);
    assert_eq!(stand.watching(), json!(0));
    let pid = nix::unistd::Pid::from_raw(pid.parse().expect("a number"));
    let has_ended = || nix::sys::signal::kill(pid, None).is_err().then_some(());
    common::wait_for("it to end", has_ended);
    let starts = stand.starts().len();
    stand.pass(20 * MINUTE);
    assert_eq!(stand.status()["state"], json!("off"));
    let folder = json!({"folder_id": stand.folder});
    assert_eq!(stand.app().code("pr.refresh", folder), "pr_not_watched");

    // And what was read is forgotten.
    stand.forget("list");
    stand.say("list", &stand.list(json!({})));
    stand.turn(true);
    assert_eq!(stand.starts().len(), starts);
    stand.watch(false);
    stand.until_told();
    assert_eq!(stand.status()["state"], json!("read"));
    stand.turn(false);
    stand.turn(true);
    assert_eq!(stand.status()["state"], json!("not_read"));

    // It outlives the engine, and a look does not.
    let mut stand = stand.next_engine();
    assert_eq!(stand.status()["state"], json!("not_read"));

    let app = stand.app();
    let wrong = [
        (json!({"id": "x", "on": true}), "project_not_found"),
        (
            json!({"id": "A".repeat(26), "on": false}),
            "project_not_found",
        ),
        (json!({"id": project, "on": "yes"}), "bad_params"),
        (json!({"id": project, "on": true, "more": 1}), "bad_params"),
    ];
    for (params, code) in wrong {
        assert_eq!(app.code("project.set_pr_status", params), code);
    }
}

/// The project is closed or deleted while `gh` runs for it.
#[test]
fn the_project_goes_in_the_middle() {
    let mut stand = Stand::new();
    stand.turn(true);
    let slow = "echo x >>\"$say/began\"\nwhile [ ! -e \"$say/go\" ]; do /bin/sleep 0.01; done\n\
                /bin/cat \"$say/list.json\"\n";
    stand.say_text("list.sh", slow);
    stand.watch(true);
    let began = stand.says().join("began");
    common::wait_for("the look", || lines(&began).pop());
    let project = json!({"id": stand.project});
    stand.app().call("project.close", project.clone());
    write(&stand.says().join("go"), "");
    stand.until_told();
    // Nothing of it is kept, and nothing goes on.
    assert_eq!(stand.watching(), json!(0));
    let folder = json!({"folder_id": stand.folder});
    assert_eq!(stand.app().code("pr.status", folder), "workspace_not_found");
    let params = json!({"id": stand.project, "on": true});
    assert_eq!(
        stand.app().code("project.set_pr_status", params),
        "project_closed"
    );
    let lists = stand.lists();
    stand.pass(20 * MINUTE);
    stand.app().call("project.reopen", project);
    assert_eq!(stand.status()["state"], json!("not_read"));
    assert_eq!((stand.lists(), stand.checks()), (lists, 0));
    // It can be turned off whether it is open or not.
    let project = json!({"id": stand.project});
    stand.app().call("project.close", project.clone());
    stand.turn(false);

    // The same when all that it had is deleted.
    stand.app().call("project.reopen", project.clone());
    stand.turn(true);
    fs::remove_file(stand.says().join("go")).expect("removes");
    stand.watch(true);
    common::wait_for("the look", || (lines(&began).len() == 2).then_some(()));
    stand.app().call("project.close", project.clone());
    stand.app().call("project.purge", project);
    write(&stand.says().join("go"), "");
    stand.until_told();
    assert_eq!(stand.watching(), json!(0));
    assert_eq!((stand.lists(), stand.checks()), (lists + 1, 0));
    let params = json!({"id": stand.project, "on": true});
    let code = stand.app().code("project.set_pr_status", params);
    assert!(["project_closed", "project_not_found"].contains(&&*code));
}

/// Two folders of one project, and one of another.
#[test]
fn folders_independent() {
    let mut stand = Stand::new();
    let main = projws::repository(&stand.scene.real.join("orchard"));
    remote(&main, "https://github.com/acme/orchard.git");
    let repository = stand.scene.add(&main);
    let made = stand
        .scene
        .project(&repository, "Orchard", json!({"branch": "apples"}));
    let (project, first) = (id(&made), id(&made["workspace"]));
    let folder = projws::path(&made);
    let branch = git(&folder, &["branch", "--show-current"]);
    let beside = stand.scene.real.join("beside");
    let beside_text = beside.to_str().expect("text");
    git(
        &main,
        &["worktree", "add", "-q", "-b", "pears", beside_text],
    );
    let params = json!({"project": project, "path": beside});
    let second = text(&stand.app().call("test.add_build", params));
    let third = stand.folder.clone();

    // The notice is about the folders of the project, and about the one that is
    // looked at.
    let status = stand.status_of(&first);
    assert!(
        text(&status["notice"]).contains(&format!("the branch {branch}. Nothing")),
        "{status}"
    );
    let status = stand.status_of(&second);
    let both = format!(
        "about acme/orchard and the branch {branch}, and about acme/orchard and \
                        the branch pears. Nothing"
    );
    assert!(text(&status["notice"]).contains(&both), "{status}");

    stand.turn(true);
    let params = json!({"id": project, "on": true});
    assert_eq!(stand.status_of(&third)["state"], json!("not_read"));
    assert_eq!(
        stand.status_of(&first)["state"],
        json!("off"),
        "that is another project"
    );
    stand.app().call("project.set_pr_status", params);

    let head = json!({"number": 7, "headRefOid": git(&folder, &["rev-parse", "HEAD"])});
    let branch_file = format!("list.{}", branch.replace('/', "_"));
    stand.say(&branch_file, &stand.list(head));
    let mut failed = mixed();
    failed[0] = with(json!([failed[5]]), json!({"name": "other"}))[0].clone();
    stand.say("checks.7", &failed);
    stand.fail("list.pears", 1);
    for folder in [&first, &second, &third] {
        watch(stand.app(), folder, false);
        until_told(stand.app(), folder);
    }
    assert_eq!(stand.watching(), json!(3));
    let read = |stand: &mut Stand| [&first, &second, &third].map(|it| stand.status_of(it));
    let before = read(&mut stand);
    assert_eq!(before[0]["summary"], json!("2 checks failed"));
    assert_eq!(before[1]["problem"]["code"], json!("gh_failed"));
    assert_eq!(before[1]["asked"]["branch"], json!("pears"));
    assert_eq!(before[2]["summary"], json!("All 3 checks passed"));

    // One that goes wrong, or away, changes nothing for the others.
    remote(&stand.repo, "https://example.com/a/b");
    let params = json!({"folder_id": second});
    stand.app().call("pr.unwatch", params);
    let after = read(&mut stand);
    assert_eq!((&after[0], &after[1]), (&before[0], &before[1]));
    assert_eq!(after[2]["problem"]["code"], json!("remote_not_github"));
    assert_eq!(stand.watching(), json!(2));

    // No call takes a project.
    for method in ["pr.status", "pr.watch", "pr.unwatch", "pr.refresh"] {
        for params in [
            json!({"project_id": project}),
            json!({"folder_id": first, "project_id": project, "checks_shown": true}),
        ] {
            assert_eq!(stand.app().code(method, params), "bad_params", "{method}");
        }
    }
    let params = json!({"folder_id": project});
    assert_eq!(stand.app().code("pr.status", params), "workspace_not_found");
}

/// A second repository of an account that has nothing to do with the first.
#[test]
fn another_branch() {
    let mut stand = Stand::looked_at();
    let (project, folder) = another(&mut stand, "cellar");
    let params = json!({"id": project, "on": true});
    stand.app().call("project.set_pr_status", params);
    assert_eq!(stand.status_of(&folder)["asked"]["name"], json!("cellar"));

    // What was read about one branch is not shown for another, and it is not
    // asked for sooner than any other look.
    let lists = stand.lists();
    git(&stand.repo, &["checkout", "-q", "-b", "other"]);
    let status = stand.status();
    assert_eq!(status["state"], json!("not_read"));
    assert_eq!(status["asked"]["branch"], json!("other"));
    git(&stand.repo, &["checkout", "-q", "feature/tea"]);
    assert_eq!(stand.status()["state"], json!("not_read"));
    git(&stand.repo, &["checkout", "-q", "other"]);
    stand.fail("list.other", 1);
    stand.pass(MINUTE);
    stand.until_told();
    assert_eq!(stand.problem(), "gh_failed");
    assert_eq!(stand.lists(), lists + 1);
    // The next look would be in two minutes, but it is about something else.
    stand.pass(MINUTE);
    git(&stand.repo, &["checkout", "-q", "feature/tea"]);
    assert_eq!(stand.status()["state"], json!("not_read"));
    stand.until_told();
    assert_eq!(stand.status()["state"], json!("read"));
    assert_eq!(stand.lists(), lists + 2);
}

/// The folder goes away while it is watched.
#[test]
fn the_folder_is_gone() {
    let mut stand = Stand::looked_at();
    let away = stand.scene.real.join("away");
    fs::rename(&stand.repo, &away).expect("renames");
    let lists = stand.lists();
    let status = stand.status();
    assert_eq!(status["state"], json!("problem"), "{status}");
    stand.pass(MINUTE);
    stand.until_told();
    assert_eq!(stand.lists(), lists);
    fs::rename(&away, &stand.repo).expect("renames");
    let status = stand.look();
    assert_eq!(status["state"], json!("read"));
    assert!(Path::new(&stand.repo).exists());
}

/// Two apps look at the same folder, and one of them just ends.
#[test]
fn two_apps() {
    let mut stand = Stand::looked_at();
    let folder = stand.folder.clone();
    let mut other = Follower::enter(&stand.scene.engine);
    let params = json!({"folder_id": folder, "checks_shown": true});
    assert_eq!(other.code("pr.watch", params), "not_subscribed");
    other.subscribe(0);
    watch(&mut other, &folder, true);
    assert_eq!(stand.watching(), json!(1), "it is one watch");
    stand.look();
    until_told(&mut other, &folder);
    assert_eq!(stand.required(), 1, "the other one shows the list");

    // The first one leaves. What the other one asked for goes on.
    stand.unwatch();
    stand.pass(MINUTE);
    until_told(&mut other, &folder);
    assert_eq!(stand.watching(), json!(1));
    drop(other);
    let gone = |stand: &mut Stand| (stand.watching() == json!(0)).then_some(());
    common::wait_for("the end of the watch", || gone(&mut stand));
    let starts = stand.starts().len();
    stand.pass(20 * MINUTE + SECOND);
    assert_eq!(stand.status()["freshness"]["is_old"], json!(true));
    assert_eq!(stand.starts().len(), starts);
}
