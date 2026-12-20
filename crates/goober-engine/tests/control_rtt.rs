//! How long a request takes, there and back. Alone in this file so that no
//! other test runs beside it.

mod common;

use std::time::{Duration, Instant};

use common::Engine;
use serde_json::json;

const PINGS: usize = 1_000;

/// Every request gets its answer. How long that takes depends on the machine
/// and on what else it does, so the times are printed for a person to judge.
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
}
