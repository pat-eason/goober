//! How often GitHub is asked. The clock is the test's own, and each start of the
//! stand-in is written down with what it said.

mod common;
mod delivery;
mod pr;
mod projws;
mod workspace;

use common::wait_for;
use delivery::Follower;
use pr::{MINUTE, SECOND, Stand, another, lines, mixed, passed, until_told, watch, with};
use projws::{commit, write};
use serde_json::{Value, json};
use workspace::App;

const LIST: &str = "pr list ";

#[test]
fn polling_rules() {
    let mut stand = Stand::new();
    let folder = stand.folder.clone();
    let clean = json!({"mergeStateStatus": "CLEAN"});
    stand.say("list", &stand.list(clean));
    stand.turn(true);
    // Without anybody who watches, asking for what is known starts nothing.
    for _ in 0..10 {
        stand.pass(MINUTE);
        assert_eq!(stand.status()["state"], json!("not_read"));
    }
    let params = json!({"folder_id": folder});
    assert_eq!(stand.app().code("pr.refresh", params), "pr_not_watched");
    assert_eq!(stand.starts(), [""; 0]);

    // Three windows look at the same folder, and one of them says so twice.
    let mut others = [(); 2].map(|()| Follower::enter(&stand.scene.engine));
    stand.watch(true);
    for other in &mut others {
        other.subscribe(0);
        watch(other, &folder, false);
    }
    stand.watch(true);
    stand.until_told();
    others.iter_mut().for_each(|it| until_told(it, &folder));
    assert_eq!((stand.lists(), stand.checks()), (1, 1), "it is one look");

    // Not before a minute has gone by. Asking for it now would make it two.
    stand.pass(MINUTE - 1);
    assert_eq!(stand.refresh(), json!({"started": true, "wait_ms": 0}));
    stand.until_told();
    assert_eq!(stand.times(LIST), [10 * MINUTE, 11 * MINUTE - 1]);
    // The next one is a minute after that, not two minutes after the first.
    stand.pass(1);
    stand.pass(MINUTE - 2);
    stand.pass(1);
    stand.until_told();
    assert_eq!(stand.times(LIST)[2..], [12 * MINUTE - 1]);

    // A click counts once every ten seconds. Nobody has the list of checks on the
    // screen now, so it is two calls each time and never more than six.
    stand.watch(false);
    stand.pass(20 * SECOND);
    assert_eq!(stand.refresh()["started"], json!(true));
    stand.until_told();
    for (more, wait) in [
        (0, 10 * SECOND),
        (4 * SECOND, 6 * SECOND),
        (6 * SECOND - 1, 1),
    ] {
        stand.pass(more);
        assert_eq!(stand.refresh(), json!({"started": false, "wait_ms": wait}));
    }
    stand.pass(1);
    assert_eq!(stand.refresh()["started"], json!(true));
    stand.until_told();
    let clicked = 12 * MINUTE + 20 * SECOND - 1;
    assert_eq!(stand.times(LIST)[3..], [clicked, clicked + 10 * SECOND]);
}

/// Opening and closing the part of the screen again and again does not make it
/// be asked more often.
#[test]
fn coming_and_going() {
    let mut stand = Stand::looked_at();
    for _ in 0..5 {
        stand.unwatch();
        assert_eq!(stand.watching(), json!(0));
        stand.watch(true);
        stand.pass(SECOND);
    }
    let status = stand.status();
    assert_eq!(
        status["state"],
        json!("read"),
        "what was read is still there"
    );
    stand.pass(55 * SECOND);
    stand.until_told();
    assert_eq!(stand.times(LIST), [0, MINUTE]);

    // Nobody watches for a long time, and whoever comes back sees a new one.
    stand.unwatch();
    stand.pass(5 * MINUTE);
    stand.watch(false);
    stand.until_told();
    assert_eq!(stand.times(LIST), [0, MINUTE, 6 * MINUTE]);
}

#[test]
fn errors_wait_longer() {
    let mut stand = Stand::looked_at();
    stand.fail("list", 1);
    stand.pass(MINUTE);
    stand.until_told();
    let mut now = MINUTE;
    let mut times = vec![0, now];
    for minutes in [2, 4, 8, 15, 15] {
        let wait = minutes * MINUTE;
        stand.pass(wait - 1);
        stand.pass(1);
        stand.until_told();
        now += wait;
        times.push(now);
    }
    assert_eq!(stand.times(LIST), times);
    assert_eq!(stand.checks(), 1);

    // One that works puts it right, and the same goes for the checks alone.
    stand.forget("list");
    stand.say("list", &stand.list(json!({})));
    stand.fail("checks", 1);
    for wait in [15, 1, 1, 1] {
        stand.pass(wait * MINUTE - 1);
        stand.pass(1);
        stand.until_told();
        now += wait * MINUTE;
        times.push(now);
    }
    assert_eq!(stand.times(LIST), times);
    let last = &times[times.len() - 4..];
    // The one that was read at first is from long ago. After the first failure
    // they are asked for again after two minutes, and then after four.
    assert_eq!(stand.times("pr checks "), [0, last[0], last[2]]);
}

/// Let so many minutes go by, with a look at the end of each.
fn until(stand: &mut Stand, minutes: u64) {
    for _ in 0..minutes {
        stand.pass(MINUTE);
        stand.until_told();
    }
}

/// So many minutes after the test has begun, all of the times.
fn minutes<const N: usize>(all: [u64; N]) -> [u64; N] {
    all.map(|it| it * MINUTE)
}

/// One that ended at this time, which is about noon, when the tests begin.
fn check(name: &str, bucket: &str, completed: &str) -> Value {
    let state = match bucket {
        "pass" => "SUCCESS",
        "fail" => "FAILURE",
        "pending" => "IN_PROGRESS",
        _ => panic!("{bucket}"),
    };
    let change = json!({
        "name": name, "bucket": bucket, "state": state, "completedAt": completed,
    });
    with(passed(), change)[0].clone()
}

const NEVER: &str = "0001-01-01T00:00:00Z";

/// GitHub lists a slow check, or one that waits for another, only later. So "all
/// passed" is looked at again each minute until that is unlikely.
#[test]
fn a_check_that_is_listed_later() {
    let mut stand = Stand::new();
    let clean = json!({"mergeStateStatus": "CLEAN", "reviewDecision": ""});
    stand.say("list", &stand.list(clean));
    let build = check("build", "pass", "2026-03-01T11:59:00Z");
    stand.say("checks", &json!([build]));
    stand.turn(true);
    stand.watch(false);
    stand.until_told();
    assert_eq!(stand.status()["summary"], json!("1 check passed"));

    // The second one waits for the first one, and is seen within a minute.
    stand.say("checks", &json!([build, check("deploy", "pending", NEVER)]));
    until(&mut stand, 1);
    assert_eq!(stand.status()["summary"], json!("Running: 1 of 2 done"));
    let deploy = check("deploy", "pass", "2026-03-01T12:01:30Z");
    stand.say("checks", &json!([build, deploy]));
    until(&mut stand, 1);
    assert_eq!(stand.status()["summary"], json!("All 2 checks passed"));

    // After six minutes and a half it is five minutes since the last one ended, so
    // the read after that is the first one that counts for ten.
    until(&mut stand, 14);
    let each = minutes([0, 1, 2, 3, 4, 5, 6, 7]);
    assert_eq!(stand.times("pr checks "), each);
    until(&mut stand, 1);
    assert_eq!(stand.times("pr checks ")[8..], minutes([17]));
    let fresh = stand.status()["freshness"].clone();
    assert_eq!(fresh["is_current"], json!(true));

    // One that does not say when it ended can have ended just now.
    stand.say("checks", &json!([build, check("deploy", "pass", NEVER)]));
    until(&mut stand, 13);
    let late = minutes([17, 27, 28, 29, 30]);
    assert_eq!(stand.times("pr checks ")[8..], late);
}

/// Everything has passed, and GitHub says that the pull request waits for
/// something. That can be a check that is not in the list yet.
#[test]
fn merging_speaks_of_another_check() {
    let mut stand = Stand::new();
    let say = |stand: &Stand, state: &str| {
        let change = json!({"mergeStateStatus": state, "reviewDecision": ""});
        stand.say("list", &stand.list(change));
    };
    say(&stand, "CLEAN");
    stand.turn(true);
    stand.watch(false);
    stand.until_told();
    until(&mut stand, 10);
    assert_eq!(stand.times("pr checks "), minutes([0, 10]));

    let mut now = 10;
    for (state, unknown) in [("UNSTABLE", true), ("BLOCKED", false), ("UNKNOWN", true)] {
        say(&stand, state);
        let before = stand.checks();
        until(&mut stand, 2);
        let status = stand.status();
        assert_eq!(status["summary"], json!("All 3 checks passed"));
        let found = &status["pull_request"];
        assert_eq!(found["holds_unknown"], json!(unknown), "{state}");
        let words = stand.words()["words"].to_string();
        let says_more = words.contains("GitHub did not say everything");
        assert_eq!(says_more, unknown, "{state}: {words}");
        let late = &stand.times("pr checks ")[before..];
        assert_eq!(late, minutes([now + 1, now + 2]), "{state}");
        now += 2;
    }
    // Nothing is missing any more, or there is one that explains it.
    say(&stand, "CLEAN");
    let before = stand.checks();
    until(&mut stand, 9);
    assert_eq!(stand.checks(), before);
    say(&stand, "UNSTABLE");
    let lint = check("lint", "fail", "2026-03-01T11:00:00Z");
    stand.say("checks", &json!([lint]));
    until(&mut stand, 10);
    let late = &stand.times("pr checks ")[before..];
    assert_eq!(late, minutes([now + 10]));
    let found = stand.status()["pull_request"].clone();
    assert_eq!(found["holds_unknown"], json!(false));
}

/// Which commit is the newest is in one answer and the checks are in the next, so
/// neither waits alone for its turn.
#[test]
fn questions_that_belong_together() {
    let mut stand = Stand::looked_at();
    let (project, folder) = another(&mut stand, "cellar");
    stand.say("list.cellar", &json!([]));
    let params = json!({"id": project, "on": true});
    stand.app().call("project.set_pr_status", params);
    stand.pass(10 * SECOND);
    watch(stand.app(), &folder, false);
    until_told(stand.app(), &folder);
    stand.pass(10 * SECOND);
    assert_eq!(stand.refresh()["started"], json!(true));
    stand.until_told();
    // That makes five, so there is room for one.
    assert_eq!((stand.lists(), stand.checks()), (3, 2));
    stand.pass(10 * SECOND);
    assert_eq!(stand.refresh()["started"], json!(true));
    // One that begins too early has the time for it here.
    for _ in 0..20 {
        assert_eq!(stand.status()["state"], json!("read"));
    }
    stand.pass(30 * SECOND);
    stand.until_told();
    assert_eq!((stand.lists(), stand.checks()), (4, 3));
    assert_eq!(stand.times(LIST)[3..], [MINUTE]);
    assert_eq!(stand.times("pr checks ")[2..], [MINUTE]);
}

/// Somebody sees the list of checks, so a look has one question more.
#[test]
fn room_for_the_required_ones() {
    let mut stand = Stand::looked_at();
    stand.pass(10 * SECOND);
    assert_eq!(stand.refresh()["started"], json!(true));
    stand.until_told();
    // That makes four, so there is room for two.
    stand.watch(true);
    stand.pass(10 * SECOND);
    assert_eq!(stand.refresh()["started"], json!(true));
    for _ in 0..20 {
        assert_eq!(stand.status()["state"], json!("read"));
    }
    stand.pass(40 * SECOND);
    stand.until_told();
    let last = &stand.starts_and_times()[5..];
    let times: Vec<_> = last.iter().map(|it| it.0).collect();
    assert_eq!(times, [MINUTE; 3], "{last:?}");
    assert_eq!(stand.required(), 1);
}

/// What was read about one commit says nothing about the checks of the next.
#[test]
fn checks_of_another_commit() {
    let mut stand = Stand::looked_at();
    let clean = json!({"mergeStateStatus": "CLEAN"});
    stand.say("list", &stand.list(clean.clone()));
    until(&mut stand, 10);
    assert_eq!(stand.times("pr checks "), minutes([0, 10]));
    assert_eq!(stand.lists(), 11);

    // A new commit has checks of its own, at once.
    write(&stand.repo.join("new.txt"), "new\n");
    commit(&stand.repo, "two");
    stand.say("list", &stand.list(clean));
    stand.say("checks", &mixed());
    until(&mut stand, 1);
    // One of them is not over, so it goes on.
    until(&mut stand, 2);
    assert_eq!(stand.times("pr checks ")[2..], minutes([11, 12, 13]));
    stand.say("checks", &passed());
    until(&mut stand, 3);
    assert_eq!(stand.times("pr checks ")[5..], minutes([14]));

    // Without a commit nobody knows whether it is the same.
    let without = json!({"mergeStateStatus": "CLEAN", "headRefOid": 7});
    stand.say("list", &stand.list(without));
    until(&mut stand, 2);
    assert_eq!(stand.times("pr checks ")[6..], minutes([17, 18]));

    // One that is over is not asked about at all.
    stand.say("list", &stand.list(json!({"state": "MERGED"})));
    until(&mut stand, 2);
    assert_eq!(stand.checks(), 8);
}

/// One at a time, and six in a minute, for all folders together.
#[test]
fn for_all_together() {
    let mut stand = Stand::new();
    stand.turn(true);
    let slowly = |name: &str| {
        format!(
            "echo begin >>\"$say/trace\"\n/bin/sleep 0.05\n/bin/cat \"$say/{name}.json\"\n\
             echo end >>\"$say/trace\"\n"
        )
    };
    for name in ["list", "checks", "required"] {
        stand.say_text(&format!("{name}.sh"), &slowly(name));
    }
    let mut folders = vec![stand.folder.clone()];
    for name in ["cellar", "garden"] {
        let (project, folder) = another(&mut stand, name);
        let params = json!({"id": project, "on": true});
        stand.app().call("project.set_pr_status", params);
        folders.push(folder);
    }
    for folder in &folders {
        watch(stand.app(), folder, true);
    }
    // Two folders have had their turn.
    let file = stand.says().join("trace");
    wait_for("six of them", || (lines(&file).len() == 12).then_some(()));
    let starts = |stand: &Stand| stand.starts_and_times()[1..].to_vec();
    assert_eq!(starts(&stand).len(), 6);
    stand.pass(MINUTE - 1);
    stand.pass(1);
    wait_for("the others", || (lines(&file).len() >= 18).then_some(()));
    let first = starts(&stand);
    let times: Vec<_> = first.iter().map(|it| it.0).collect();
    assert_eq!(times[..6], [0; 6]);
    assert_eq!(times[6..9], [MINUTE; 3]);
    // And each of them all of it, without another one in between.
    let about = |it: &(u64, String)| {
        let name = it.1.split_whitespace().find(|it| it.starts_with("acme/"));
        name.expect("a repository").to_owned()
    };
    for look in first[..9].chunks(3) {
        assert!(look[0].1.starts_with(LIST), "{look:?}");
        assert_eq!(about(&look[0]), about(&look[1]));
        assert_eq!(about(&look[0]), about(&look[2]));
    }

    let trace = lines(&file);
    for pair in trace[..18].chunks(2) {
        assert_eq!(pair, ["begin", "end"], "two at the same time");
    }
    for folder in &folders {
        let read = || {
            let status = stand.app().call("pr.status", json!({"folder_id": folder}));
            (status["state"] == json!("read")).then_some(status)
        };
        let status: Value = wait_for("its turn", read);
        assert!(!status["asked"]["name"].is_null());
    }
}

/// Two folders of the same repository and branch are two folders. A hidden one
/// does not hold up the other.
#[test]
fn one_that_waits_can_be_ended() {
    let mut stand = Stand::looked_at();
    let (project, folder) = another(&mut stand, "cellar");
    let params = json!({"id": project, "on": true});
    stand.app().call("project.set_pr_status", params);
    // The first one hangs, and the second one waits for it.
    let hangs = "echo x >>\"$say/hangs\"\nwhile :; do /bin/sleep 1; done\n";
    stand.say_text("list.feature_tea.sh", hangs);
    stand.pass(MINUTE);
    let file = stand.says().join("hangs");
    wait_for("the first one", || lines(&file).pop());
    watch(stand.app(), &folder, false);
    let lists = stand.lists();
    // It has not had its turn, and then the first one is not wanted any more.
    stand.unwatch();
    until_told(stand.app(), &folder);
    let status = stand.status_of(&folder);
    assert_eq!(status["state"], json!("read"), "{status}");
    assert_eq!(stand.lists(), lists + 1);

    // One that waits can leave as well, and then nothing is started for it.
    stand.pass(MINUTE);
    until_told(stand.app(), &folder);
    let lists = stand.lists();
    stand.watch(false);
    wait_for("the first one", || (lines(&file).len() == 2).then_some(()));
    stand.pass(MINUTE);
    let params = json!({"folder_id": folder});
    stand.app().call("pr.unwatch", params);
    stand.unwatch();
    assert_eq!(stand.watching(), json!(0));
    stand.pass(20 * MINUTE);
    assert_eq!(stand.lists(), lists + 1);
}
