//! How long a request takes, there and back. Alone in this file so that no
//! other test runs beside it.

mod common;

use std::time::{Duration, Instant};

use common::Engine;
use serde_json::json;

const PINGS: usize = 1_000;
const LIMIT: Duration = Duration::from_millis(5);

#[test]
fn control_rtt() {
    let engine = Engine::start();
    let mut client = engine.enter();
    let mut times: Vec<Duration> = (0..PINGS)
        .map(|_| {
            let sent = Instant::now();
            assert_eq!(client.call("engine.ping", json!({})), json!({}));
            sent.elapsed()
        })
        .collect();
    times.sort();
    let at = |percent: usize| times[(PINGS * percent).div_ceil(100) - 1];
    println!(
        "control_rtt: {PINGS} pings, p50 {:?}, p95 {:?}, p99 {:?}, max {:?}",
        at(50),
        at(95),
        at(99),
        at(100),
    );
    assert!(at(95) <= LIMIT, "p95 {:?} is over {LIMIT:?}", at(95));
}
