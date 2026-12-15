//! One client stops reading while a lot is written. Alone in this file so that
//! no other test runs beside it: it measures how long commits take.

mod common;
mod delivery;

use delivery::{Follower, SLOW_COMMIT, start};
use serde_json::json;

const EVENTS: u64 = 10_000;
const BATCH: u64 = 500;

#[test]
fn delivery_slow_subscriber() {
    let engine = start();
    let mut writer = Follower::enter(&engine);
    let mut steady = Follower::enter(&engine);
    let mut slow = Follower::enter(&engine);
    steady.subscribe(0);
    slow.subscribe(0);

    // `slow` reads nothing from here on. The other one keeps up by itself: the
    // next batch is written when it has the last one, so a busy machine makes
    // this test slower and does not make that client a slow one.
    let mut over = 0;
    for batch in 0..EVENTS / BATCH {
        let times = writer.append(BATCH as usize);
        println!("delivery_slow_subscriber: batch {batch}: {times}");
        over += times["slow"].as_u64().expect("a number");
        steady.follow(batch * BATCH, (batch + 1) * BATCH);
    }
    println!("delivery_slow_subscriber: {over} of {EVENTS} commits took over {SLOW_COMMIT:?}");
    assert!(over <= EVENTS / 100, "p99 is over {SLOW_COMMIT:?}");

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
