//! What subscriptions leave behind. Alone in this file, and measured on an
//! engine that does nothing else.
#![allow(unsafe_code)]

mod common;
mod delivery;

use std::mem::MaybeUninit;

use common::{Engine, wait_for};
use delivery::{Follower, start};
use serde_json::json;

const CYCLES: usize = 1_000;
const LIMIT: i64 = 16 * 1024 * 1024;

/// What the kernel charges the engine for, in bytes. `footprint` and Activity
/// Monitor show the same number.
fn footprint(engine: &Engine) -> i64 {
    let mut usage = MaybeUninit::<libc::rusage_info_v0>::uninit();
    // SAFETY: for this flavor the kernel writes one `rusage_info_v0`, which is
    // what the buffer holds, and it is read only after the call succeeded.
    let usage = unsafe {
        let flavor = libc::RUSAGE_INFO_V0;
        let status = libc::proc_pid_rusage(engine.pid() as i32, flavor, usage.as_mut_ptr().cast());
        assert_eq!(status, 0, "the engine is running");
        usage.assume_init()
    };
    usage.ri_phys_footprint as i64
}

/// Subscribe and go away, in each of the ways a client can.
fn cycle(engine: &Engine, client: &mut Follower, number: usize) {
    match number % 4 {
        // In good order, after everything or in the middle.
        0 => {
            client.subscribe(0);
            client.follow(0, 2_000);
            client.call("events.unsubscribe", json!({}));
        }
        1 => {
            client.subscribe(0);
            client.call("events.unsubscribe", json!({}));
        }
        // By closing the connection, in the middle or without any news.
        2 => {
            let mut client = Follower::enter(engine);
            client.subscribe(0);
            client.follow(0, 100);
        }
        _ => {
            Follower::enter(engine).subscribe(2_000);
        }
    }
    // Events that came after an answer are still on the way.
    client.pushed_so_far();
}

#[test]
fn delivery_memory() {
    let engine = start();
    let mut client = Follower::enter(&engine);
    client.append(2_000);
    let mut tasks = |what: &str, expected: Option<i64>| {
        wait_for(what, || {
            let count = client.call("test.tasks", json!({})).as_i64();
            (expected.is_none() || count == expected).then_some(count)
        })
    };
    let tasks_before = tasks("the number of tasks", None);
    // Once each way, so that what is made once is there.
    let mut client = Follower::enter(&engine);
    for number in 0..40 {
        cycle(&engine, &mut client, number);
    }
    let before = footprint(&engine);
    for number in 0..CYCLES {
        cycle(&engine, &mut client, number);
    }
    let after = footprint(&engine);
    println!(
        "delivery_memory: {CYCLES} cycles, footprint {} KB before, {} KB after",
        before / 1024,
        after / 1024
    );
    assert!(after - before <= LIMIT, "{before} {after}");
    drop(client);
    let tasks_after = tasks("every task to end", tasks_before);
    println!("delivery_memory: tasks {tasks_before:?} before, {tasks_after:?} after");
}
