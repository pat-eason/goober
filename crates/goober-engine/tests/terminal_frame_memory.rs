//! API keys and typed passwords come over the socket in frames. The engine
//! overwrites every buffer that held one before it gives the memory back.
//!
//! The engine of this test is this binary, so its allocator is the one below.
//! It looks through every block that is freed.
#![allow(unsafe_code)]

mod common;
mod terminal;

use std::alloc::{GlobalAlloc, Layout, System};
use std::sync::atomic::{AtomicUsize, Ordering};

use common::{play_the_engine, temp_dir, wait_for};
use goober_engine::AppOrigin;
use goober_protocol::frame::{FrameKind, encode};
use goober_protocol::message::{Empty, ErrorBody};
use serde_json::json;
use terminal::{App, MUCH, start_as};

/// The key. In the engine's memory it is only where it was received.
const KEY: &str = "sk-canary-5e1b7c90d2f34a68b0c1d2e3f4a5b6c7";

struct Searching;

/// Blocks that were given back with the key in them.
static FOUND: AtomicUsize = AtomicUsize::new(0);

impl Searching {
    /// # Safety
    ///
    /// `ptr` is a block that `layout` describes.
    unsafe fn search(ptr: *const u8, layout: Layout) {
        let key = KEY.as_bytes();
        // SAFETY: the block is still the caller's. Parts of it may never have
        // been written, which a volatile read of a byte can live with.
        let byte = |at: usize| unsafe { ptr.add(at).read_volatile() };
        let Some(last) = layout.size().checked_sub(key.len()) else {
            return;
        };
        let is_key = |at: usize| key.iter().zip(at..).all(|(it, at)| *it == byte(at));
        if (0..=last).any(|at| byte(at) == key[0] && is_key(at)) {
            FOUND.fetch_add(1, Ordering::Relaxed);
        }
    }
}

// SAFETY: defers to the system allocator and only reads what is freed.
unsafe impl GlobalAlloc for Searching {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        unsafe { System.alloc(layout) }
    }

    unsafe fn alloc_zeroed(&self, layout: Layout) -> *mut u8 {
        unsafe { System.alloc_zeroed(layout) }
    }

    // `realloc` is the default one: a new block, a copy, and `dealloc`.
    unsafe fn dealloc(&self, ptr: *mut u8, layout: Layout) {
        unsafe {
            Self::search(ptr, layout);
            System.dealloc(ptr, layout);
        }
    }
}

#[global_allocator]
static ALLOCATOR: Searching = Searching;

/// Not a test. The engine, which can say what its allocator has found.
#[test]
#[ignore = "started by another test"]
fn searched_engine_process() {
    play_the_engine(|context, registry| {
        terminal::add_methods(context, registry);
        registry.method("test.found", |_: AppOrigin, _: Empty| async {
            Ok::<_, ErrorBody>(FOUND.swap(0, Ordering::Relaxed))
        });
        registry.method("test.forget_key", |_: AppOrigin, _: Empty| async {
            drop(std::hint::black_box(KEY.to_owned()));
            Ok::<_, ErrorBody>(Empty {})
        });
    });
}

#[test]
fn frames_are_overwritten() {
    let engine = start_as("searched_engine_process", temp_dir(), |_| {});
    let mut app = App::enter(&engine);
    let found = |app: &mut App| app.call("test.found", json!({})).as_u64();

    // The allocator does see one that is simply dropped.
    app.call("test.forget_key", json!({}));
    assert!(found(&mut app) > Some(0), "the search finds nothing");

    let deaf = app.spawn(&["sh", "-c", "stty -echo; echo ready; cat >/dev/null"]);
    let view = app.attach(&deaf, MUCH);
    app.read_to(view, "ready");
    found(&mut app);

    let set = json!({
        "id": 1, "method": "secrets.set", "params": {"provider": "anthropic", "key": KEY},
    });
    let typed = json!({
        "id": 2, "method": "terminal.input", "params": {"id": deaf, "data": KEY},
    });
    // Each a frame of its own, in pieces that make the decoder move and grow,
    // and all of them at once behind one large frame.
    let frame = |message: &serde_json::Value| {
        let message = message.to_string();
        encode(FrameKind::Control, &[message.as_bytes()]).expect("encodes")
    };
    let pad = "x".repeat(70_000);
    let large = json!({"id": 3, "method": "engine.ping", "params": {}, "pad": pad});
    let both = [frame(&set), frame(&typed)].concat();
    let many = [vec![frame(&large)], vec![both.clone(); 20]]
        .concat()
        .concat();
    // The key comes first, and what follows makes the decoder grow with it.
    let set = set.to_string();
    let long = format!(
        "{},\"pad\":\"{pad}\"}}",
        set.strip_suffix('}').expect("JSON")
    );
    let long = encode(FrameKind::Control, &[long.as_bytes()]).expect("encodes");
    for (wire, piece, answers) in [(both, 7, 2), (many, 10_007, 41), (long, 1_000, 1)] {
        for piece in wire.chunks(piece) {
            app.control.send_bytes(piece);
        }
        for _ in 0..answers {
            let answer = app.control.receive().expect("an answer");
            assert!(answer["error"].is_null(), "{answer}");
        }
    }

    // The buffers of a connection go when it ends.
    drop(app);
    let mut app = App::enter(&engine);
    wait_for("the first connection to end", || {
        let kill = app.ask("terminal.kill", json!({ "id": deaf }));
        kill["error"].is_null().then_some(())
    });
    assert_eq!(found(&mut app), Some(0), "freed with the key in them");
}
