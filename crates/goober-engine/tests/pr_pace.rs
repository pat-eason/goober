//! How often GitHub is asked. The clock is the test's own, and each start of the
//! stand-in is written down with what it said.

mod common;
mod delivery;
mod pr;
mod projws;
mod workspace;

use common::wait_for;
use delivery::Follower;
use pr::{MINUTE, SECOND, Stand, another, lines, mixed, passed, until_told, watch};
use projws::{commit, write};
use serde_json::{Value, json};
use workspace::App;

const LIST: &str = "pr list ";

#[test]
fn polling_rules() {
    let mut stand = Stand::new();
    let folder = stand.folder.clone();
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

/// Checks that have all ended for the same commit are asked for less often.
#[test]
fn checks_that_are_over() {
    let mut stand = Stand::looked_at();
    let until = |stand: &mut Stand, minutes: u64| {
        for _ in 0..minutes {
            stand.pass(MINUTE);
            stand.until_told();
        }
    };
    until(&mut stand, 9);
    assert_eq!(stand.times("pr checks "), [0]);
    assert_eq!(stand.lists(), 10);
    until(&mut stand, 1);
    assert_eq!(stand.times("pr checks "), [0, 10 * MINUTE]);
    let status = stand.status();
    assert_eq!(status["freshness"]["is_current"], json!(true));

    // A new commit has checks of its own, at once.
    write(&stand.repo.join("new.txt"), "new\n");
    commit(&stand.repo, "two");
    stand.say("list", &stand.list(json!({})));
    stand.say("checks", &mixed());
    until(&mut stand, 1);
    // One of them is not over, so it goes on.
    until(&mut stand, 2);
    let late = [11, 12, 13].map(|it| it * MINUTE);
    assert_eq!(stand.times("pr checks ")[2..], late);
    stand.say("checks", &passed());
    until(&mut stand, 3);
    assert_eq!(stand.times("pr checks ")[5..], [14 * MINUTE]);

    // Without a commit nobody knows whether it is the same.
    stand.say("list", &stand.list(json!({"headRefOid": 7})));
    until(&mut stand, 2);
    assert_eq!(
        stand.times("pr checks ")[6..],
        [17, 18].map(|it| it * MINUTE)
    );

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
    // Two folders have had their turn, or parts of three.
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
