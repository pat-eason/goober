//! Starting over after `resync_required`.

mod common;
mod delivery;

use delivery::{Follower, start};
use serde_json::json;

/// Make `client`, which follows everything, fall behind for good, and receive
/// what it is sent until it is told so. Returns the last event it got.
fn fall_behind(client: &mut Follower, writer: &mut Follower, mut last: u64) -> u64 {
    writer.append(6_000);
    loop {
        let message = client.next();
        if message["push"] == "resync_required" {
            return last;
        }
        last += 1;
        assert_eq!(message["seq"], last);
    }
}

#[test]
fn delivery_resync() {
    let engine = start();
    let mut writer = Follower::enter(&engine);
    let mut client = Follower::enter(&engine);
    let mut since = 0;
    client.subscribe(since);
    for _ in 0..3 {
        let last = fall_behind(&mut client, &mut writer, since);

        // The state holds everything up to its number, and the events go on
        // from there, while somebody keeps writing.
        let id = writer.send("test.append", json!({"count": 1_000}));
        let state = client.call("test.snapshot", json!({}));
        let seq = state["seq"].as_u64().expect("a number");
        assert_eq!(state["count"], seq);
        assert!(seq >= last + 4_096, "{seq} {last}");
        let newest = client.subscribe(seq);
        assert!(newest >= seq);
        let end = writer.answer(id)["result"]["seq"]
            .as_u64()
            .expect("a number");
        client.follow(seq, end);
        assert_eq!(client.pushed_so_far(), Vec::<serde_json::Value>::new());
        since = end;
    }
}

/// History does not count as waiting: a client that subscribes to far more
/// events than may wait gets all of them, at its own pace.
#[test]
fn delivery_of_a_long_history() {
    let engine = start();
    let mut writer = Follower::enter(&engine);
    writer.append(12_000);
    let mut client = Follower::enter(&engine);
    client.subscribe(0);
    // Not over the limit while it has not read a thing.
    writer.append(4_000);
    client.follow(0, 16_000);
    writer.append(1);
    client.follow(16_000, 16_001);

    // New events do count, also when the client is still busy with history.
    client.call("events.unsubscribe", json!({}));
    client.subscribe(0);
    writer.append(5_000);
    let got = std::iter::from_fn(|| Some(client.next()))
        .take_while(|message| message["push"] == "event")
        .count();
    assert!(got < 16_001, "{got}");
    client.assert_silent();
}

/// Live messages are kept in memory, so their number and size are bounded too.
#[test]
fn delivery_of_too_many_live_messages() {
    let engine = start();
    let mut writer = Follower::enter(&engine);
    let mut client = Follower::enter(&engine);
    let small = json!({"kind": "test.live", "payload": 1});
    let large = json!({"kind": "test.live", "payload": "x".repeat(1024 * 1024)});
    for (message, count) in [(small, 5_000), (large, 8)] {
        client.subscribe(0);
        for _ in 0..count {
            writer.call("test.live", message.clone());
        }
        let got = std::iter::from_fn(|| Some(client.next()))
            .take_while(|it| it["push"] == "live")
            .count();
        assert!(got < count, "{got}");
        // Nothing more, and then everything as before.
        assert_eq!(client.pushed_so_far(), Vec::<serde_json::Value>::new());
        client.subscribe(0);
        writer.call("test.live", message);
        assert_eq!(client.next()["push"], "live");
        client.call("events.unsubscribe", json!({}));
    }
}
