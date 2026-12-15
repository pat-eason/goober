//! Following the event log: what arrives, in which order, and how often.

mod common;
mod delivery;

use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::thread;
use std::time::{Duration, Instant};

use common::{Engine, hello};
use delivery::{Follower, start};
use serde_json::{Value, json};

#[test]
fn delivery_replay_once() {
    let engine = start();
    let mut writer = Follower::enter(&engine);
    assert_eq!(writer.append(1_000)["seq"], 1_000);

    // Some of the replay, and then the connection is gone in the middle of it.
    let mut client = Follower::enter(&engine);
    assert_eq!(client.subscribe(0), 1_000);
    client.follow(0, 300);
    drop(client);
    writer.append(500);

    // Back at the last one seen, with more being written all the while.
    let mut client = Follower::enter(&engine);
    let id = writer.send("test.append", json!({"count": 2_000}));
    let newest = client.subscribe(300);
    assert!((1_500..=3_500).contains(&newest), "{newest}");
    client.follow(300, 3_500);
    assert_eq!(writer.answer(id)["result"]["seq"], 3_500);

    // Live from here on, one at a time.
    for seq in 3_501..3_521 {
        writer.append(1);
        assert_eq!(client.next_seq(), seq);
    }
    assert_eq!(client.pushed_so_far(), Vec::<Value>::new());
}

/// The same join again and again, at a different moment of the writing each
/// time and from a different distance.
#[test]
fn delivery_join_races() {
    const ROUNDS: u64 = 400;
    // Never so much in one round that a client on a slow machine falls behind
    // for good, which is another test's business.
    const MOST_IN_A_ROUND: u64 = 2_000;
    /// Ends the writer, also when the test fails.
    struct Stop<'a>(&'a AtomicBool);
    impl Drop for Stop<'_> {
        fn drop(&mut self) {
            self.0.store(true, Ordering::Relaxed);
        }
    }

    let engine = start();
    let (stop, current) = (AtomicBool::new(false), AtomicU64::new(0));
    thread::scope(|scope| {
        let _stop = Stop(&stop);
        scope.spawn(|| {
            let mut writer = Follower::enter(&engine);
            let (mut round, mut written) = (0, 0);
            while !stop.load(Ordering::Relaxed) {
                let now = current.load(Ordering::Relaxed);
                if now != round {
                    (round, written) = (now, 0);
                }
                if written < MOST_IN_A_ROUND {
                    writer.append(50);
                    written += 50;
                } else {
                    thread::sleep(Duration::from_millis(1));
                }
            }
        });
        let mut client = Follower::enter(&engine);
        let mut joined_behind = 0;
        for round in 0..ROUNDS {
            current.store(round, Ordering::Relaxed);
            let seq = client.call("test.snapshot", json!({}))["seq"].as_u64();
            let since = seq.expect("a number").saturating_sub(round % 7 * 40);
            let newest = client.subscribe(since);
            joined_behind += u64::from(newest > since);
            // Past the join, to events that were committed after it.
            client.follow(since, newest + 30);
            client.call("events.unsubscribe", json!({}));
            client.pushed_so_far();
            if round % 10 == 9 {
                client = Follower::enter(&engine);
            }
        }
        assert!(joined_behind > ROUNDS / 2, "only {joined_behind} races");
    });
}

/// Every event that is announced can be found by a read that starts then, and
/// an event that was undone is never announced.
#[test]
fn delivery_only_of_committed_events() {
    let engine = start();
    let mut client = Follower::enter(&engine);
    client.subscribe(0);
    let mut writer = Follower::enter(&engine);
    let mut reader = Follower::enter(&engine);
    for round in 1..=200 {
        assert_eq!(writer.call("test.roll_back", json!({})), true);
        let id = writer.send("test.append", json!({"count": 1}));
        let event = client.next();
        assert_eq!(event["kind"], "test.noted", "{event}");
        assert_eq!(event["seq"], round);
        assert_eq!(reader.call("test.snapshot", json!({}))["count"], round);
        writer.answer(id);
    }
    assert_eq!(client.pushed_so_far(), Vec::<Value>::new());
}

#[test]
fn delivery_origin() {
    let engine = start();
    let subscribe = json!({"id": 1, "method": "events.subscribe", "params": {"since_seq": 0}});
    Follower::enter(&engine).append(5);

    let mut client = engine.connect();
    client.send(&subscribe);
    let reply = client.receive().expect("a reply");
    assert_eq!(reply["error"]["code"], "unauthorized");
    assert_eq!(client.receive(), None);

    let mut other_kind = hello(&engine.token());
    other_kind["client_kind"] = json!("mcp");
    let mut client = engine.connect();
    client.send(&other_kind);
    client.send(&subscribe);
    let reply = client.receive().expect("a reply");
    assert_eq!(reply["error"]["code"], "client_kind_refused");
    assert_eq!(client.receive(), None);

    // The app, on the connection that is not for requests.
    let mut stream = hello(&engine.token());
    stream["channel"] = json!("stream");
    let mut client = engine.connect();
    client.send(&stream);
    client.send(&subscribe);
    assert!(client.receive().expect("a reply")["welcome"].is_object());
    assert_eq!(client.receive(), None);

    // Being let in is not enough: each connection has to ask for itself.
    let mut client = Follower::enter(&engine);
    Follower::enter(&engine).subscribe(0);
    client.append(5);
    assert_eq!(client.pushed_so_far(), Vec::<Value>::new());
}

#[test]
fn delivery_of_odd_requests() {
    let engine = start();
    let mut client = Follower::enter(&engine);
    client.append(10);

    // From the future, from far in the future, and not a number of an event.
    for since in [json!(11), json!(i64::MAX), json!(u64::MAX)] {
        assert_eq!(
            client.refused(json!({"since_seq": since})),
            "since_seq_ahead"
        );
    }
    for since in [json!(-1), json!(1.5), json!("1"), json!(null)] {
        assert_eq!(client.refused(json!({"since_seq": since})), "bad_params");
    }
    assert_eq!(client.refused(json!({})), "bad_params");
    // None of these left a subscription behind. Ending none is fine.
    assert_eq!(client.call("events.unsubscribe", json!({})), json!({}));
    client.assert_silent();

    // Exactly at the end: nothing to replay. 20 events by now.
    assert_eq!(client.subscribe(20), 20);
    assert_eq!(client.pushed_so_far(), Vec::<Value>::new());
    // A second one is refused and does not disturb the first.
    assert_eq!(
        client.refused(json!({"since_seq": 0})),
        "already_subscribed"
    );
    client.append(3);
    client.follow(20, 23);

    client.call("events.unsubscribe", json!({}));
    client.assert_silent();
    // And again from the start, 33 by now.
    assert_eq!(client.subscribe(0), 33);
    client.follow(0, 33);
}

/// The answer to a subscription comes before its first event, and the answer
/// to its end after the last.
#[test]
fn delivery_stays_between_its_answers() {
    let engine = start();
    let mut client = Follower::enter(&engine);
    client.append(600);
    for _ in 0..100 {
        assert_eq!(client.subscribe(0), 600);
        let id = client.send("events.unsubscribe", json!({}));
        client.answer(id);
        let sent: Vec<u64> = client
            .pushed_so_far()
            .iter()
            .map(|event| event["seq"].as_u64().expect("a number"))
            .collect();
        // From the first on and without a gap, however far it got.
        assert!(sent.iter().copied().eq(1..=sent.len() as u64), "{sent:?}");
    }
}

/// The same while the answer has to wait behind large ones, which gives the
/// first events all the time they would need to overtake it.
#[test]
fn delivery_starts_after_its_answer() {
    let engine = start();
    let mut client = Follower::enter(&engine);
    client.append(100);
    let large = json!({"text": "x".repeat(200_000)});
    for _ in 0..20 {
        let before: Vec<_> = (0..8)
            .map(|_| client.send("test.repeat", large.clone()))
            .collect();
        let id = client.send("events.subscribe", json!({"since_seq": 0}));
        for other in before {
            client.answer(other);
        }
        assert_eq!(client.answer(id)["result"]["seq"], 100);
        assert_eq!(client.pushed_already(), 0);
        client.follow(0, 100);
        client.call("events.unsubscribe", json!({}));
    }
}

/// Connections that go away in the middle of a replay do not disturb others.
#[test]
fn delivery_survives_a_disconnect_in_replay() {
    let engine = start();
    let mut steady = Follower::enter(&engine);
    steady.append(3_000);
    steady.subscribe(3_000);
    for round in 0..50 {
        let mut client = Follower::enter(&engine);
        client.subscribe(0);
        client.follow(0, round * 20);
        drop(client);
        steady.append(1);
        assert_eq!(steady.next_seq(), 3_001 + round);
    }
    engine.assert_alive();
    assert!(!engine.log().contains("panicked"), "{}", engine.log());
}

/// Only ids leave through this path.
#[test]
fn delivery_holds_no_text() {
    let engine = start();
    let mut client = Follower::enter(&engine);
    client.subscribe(0);
    let canary = "Marigold canary 7c1f";
    let text = client.call("test.write_text", json!({"text": canary}));
    let event = client.next();
    assert_eq!(event["kind"], "profile.created");
    assert_eq!(event["data"], json!({"name_content_id": text}));
    let mut fields: Vec<_> = event.as_object().expect("fields").keys().collect();
    fields.sort();
    assert_eq!(
        fields,
        [
            "actor",
            "data",
            "entity_id",
            "entity_type",
            "kind",
            "push",
            "seq",
            "ts"
        ]
    );
    assert_eq!(client.call("test.purge_text", json!({"text": text})), true);
    let purged = client.next();
    assert_eq!(purged["kind"], "content.purged");
    for event in [event, purged] {
        assert!(!event.to_string().contains("canary"), "{event}");
    }
    assert!(!engine.log().contains("canary"), "{}", engine.log());
}

/// Live messages take their place between the events around them.
#[test]
fn delivery_live_messages() {
    let engine = start();
    let mut client = Follower::enter(&engine);
    let mut other = Follower::enter(&engine);
    let live = |from: &mut Follower, number: u64| {
        let message = json!({"kind": "test.live", "payload": {"after": number}});
        from.call("test.live", message);
    };
    // Nobody is there to hear this one, and it is not repeated.
    live(&mut other, 0);
    other.append(1_000);
    let id = client.send("events.subscribe", json!({"since_seq": 0}));
    client.answer(id);
    for number in 0..50 {
        live(&mut other, 1_000 + number);
        other.append(1);
    }
    client.follow(0, 1_000);
    for number in 1_000..1_050 {
        let message = client.next();
        let expected = json!({
            "push": "live",
            "kind": "test.live",
            "payload": {"after": number},
        });
        assert_eq!(message, expected);
        assert_eq!(client.next_seq(), number + 1);
    }
    // They are not in the log.
    client.call("events.unsubscribe", json!({}));
    client.subscribe(1_000);
    client.follow(1_000, 1_050);
    assert_eq!(client.pushed_so_far(), Vec::<Value>::new());
}

/// Events of many sizes, up to one that fits in no frame.
#[test]
fn delivery_of_large_events() {
    let engine = start();
    let mut client = Follower::enter(&engine);
    // 30 KB each: far fewer of these fit a page than its limit in number.
    client.call("test.append", json!({"count": 40, "ids": 1_000}));
    // 3 MB, which is more than a page and goes alone.
    client.call("test.append", json!({"count": 1, "ids": 100_000}));
    client.append(1);
    assert_eq!(client.subscribe(0), 42);
    client.follow(0, 42);

    // 6 MB. Whoever follows has to fetch the state instead, and gets past it.
    client.call("test.append", json!({"count": 1, "ids": 200_000}));
    assert_eq!(client.next()["push"], "resync_required");
    client.assert_silent();
    let seq = client.call("test.snapshot", json!({}))["seq"]
        .as_u64()
        .expect("a number");
    client.subscribe(seq);
    client.append(2);
    client.follow(seq, seq + 2);
}

/// A client that has stopped reading in the middle of a long replay holds no
/// read open, so a purge can clean the files.
#[test]
fn delivery_replay_does_not_hold_up_a_purge() {
    // A purge waits two seconds for a reader, whenever there is one, and then
    // ends it. A slow machine may take that long for other reasons, though not
    // every time. Each try has an engine and a stalled client of its own, or
    // the first purge would have cleared the way for the second.
    let quick = (0..5).any(|_| purge_during_a_stalled_replay() < Duration::from_secs(2));
    assert!(quick, "a reader was in the way");
}

/// Returns how long the purge took.
fn purge_during_a_stalled_replay() -> Duration {
    let engine = start();
    let mut client = Follower::enter(&engine);
    let mut other = Follower::enter(&engine);
    other.append(4_000);
    let text = other.call("test.write_text", json!({"text": "to be purged"}));
    client.subscribe(0);
    client.follow(0, 500);

    let wal = engine.data_dir().join("goober.db-wal");
    let size = || wal.metadata().expect("the log").len();
    assert!(size() > 0);
    let started = Instant::now();
    assert_eq!(other.call("test.purge_text", json!({"text": text})), true);
    let took = started.elapsed();
    println!("purge during a stalled replay: {took:?}");
    // Only what the purge wrote last: that it is finished.
    assert!(size() < 64 * 1024, "{}", size());

    // The client has lost nothing by it. One more for the purge itself.
    client.follow(500, 4_002);
    took
}

/// A client that has stopped reading does not keep the engine from stopping.
#[test]
fn delivery_to_a_stalled_client_ends_with_the_engine() {
    let engine = start();
    let mut client = Follower::enter(&engine);
    client.append(5_000);
    client.subscribe(0);
    engine.signal(nix::sys::signal::Signal::SIGTERM);
    let (status, _dir) = engine.wait();
    assert_eq!(status.code(), Some(0));
}

/// The whole log again with the engine that ships: it has the methods, and
/// starts and stops with a database.
#[test]
fn delivery_in_the_engine_itself() {
    let engine = Engine::start();
    let mut client = Follower::enter(&engine);
    assert_eq!(client.subscribe(0), 0);
    assert_eq!(client.refused(json!({"since_seq": 1})), "since_seq_ahead");
    assert_eq!(client.call("events.unsubscribe", json!({})), json!({}));
    engine.signal(nix::sys::signal::Signal::SIGTERM);
    let (status, dir) = engine.wait();
    assert_eq!(status.code(), Some(0));
    let data = common::data_dir(&dir);
    assert!(data.join("goober.db").exists());
    // Closing the database removes its log.
    assert!(!data.join("goober.db-wal").exists());
}
