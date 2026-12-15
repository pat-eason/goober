//! One client stops reading while a lot is written. Alone in this file so that
//! no other test runs beside it: it measures how long commits take.

mod common;
mod delivery;

use std::time::Duration;

use common::temp_dir;
use delivery::{Follower, append_alone, start};
use goober_store::Store;
use serde_json::{Value, json};

const EVENTS: u64 = 10_000;
const BATCH: u64 = 500;

/// What 99 of 100 commits have to stay under, whoever is following.
const LIMIT: Duration = Duration::from_millis(25);

fn times(answer: &Value) -> impl Iterator<Item = Duration> {
    let times = answer["times_us"].as_array().expect("a list").iter();
    times.map(|time| Duration::from_micros(time.as_u64().expect("a number")))
}

fn p99(mut times: Vec<Duration>) -> Duration {
    times.sort();
    times[(times.len() * 99).div_ceil(100) - 1]
}

#[test]
fn delivery_slow_subscriber() {
    let engine = start();
    let mut writer = Follower::enter(&engine);
    let mut steady = Follower::enter(&engine);
    let mut slow = Follower::enter(&engine);
    steady.subscribe(0);
    slow.subscribe(0);

    // A store without an engine, where nobody can be waited for. It says what
    // this machine can do at this moment.
    let dir = temp_dir();
    let alone = Store::open(&dir.path().join("d")).expect("opens");

    // `slow` reads nothing from here on. The other one keeps up by itself: the
    // next batch is written when it has the last one, so a busy machine makes
    // this test slower and does not make that client a slow one.
    let (mut followed, mut unfollowed) = (Vec::new(), Vec::new());
    for batch in 0..EVENTS / BATCH {
        followed.extend(times(&writer.append(BATCH as usize)));
        steady.follow(batch * BATCH, (batch + 1) * BATCH);
        unfollowed.extend(times(&append_alone(&alone, BATCH as usize)));
    }
    let (followed, unfollowed) = (p99(followed), p99(unfollowed));
    println!("delivery_slow_subscriber: p99 {followed:?}, without an engine {unfollowed:?}");
    // The limit is for a machine that can keep it. On one that needs most of it
    // for the commit alone, the clients may not add more than that again.
    let limit = LIMIT.max(unfollowed * 2);
    assert!(followed <= limit, "p99 {followed:?} is over {limit:?}");

    // What was under way, without a gap, and then the news. It is far from the
    // end: nobody kept 10,000 events for this client.
    let mut last = 0;
    let news = loop {
        let message = slow.next();
        if message["push"] != "event" {
            break message;
        }
        last += 1;
        assert_eq!(message["seq"], last);
    };
    assert_eq!(news, json!({"push": "resync_required"}));
    assert!(last < EVENTS - 4_096, "{last}");
    println!("delivery_slow_subscriber: the slow one got {last} events first");

    // Once, and nothing after it, while the other one goes on.
    slow.assert_silent();
    steady.follow(EVENTS, EVENTS + 10);
    let live = steady.next();
    assert_eq!(live["push"], "live");
    writer.append(5);
    steady.follow(EVENTS + 10, EVENTS + 15);
    slow.assert_silent();
}
