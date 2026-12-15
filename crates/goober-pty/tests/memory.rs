//! What a terminal really allocates. Counted at the allocator, because the
//! emulator's own line counts do not show rows it keeps in reserve.
#![allow(unsafe_code)]

use std::alloc::{GlobalAlloc, Layout, System};
use std::fmt::Write;
use std::sync::atomic::{AtomicIsize, Ordering};
use std::time::Duration;

use goober_pty::{CommandSpec, GridMode, TermSize, Terminal};

struct Counting;

static LIVE: AtomicIsize = AtomicIsize::new(0);

// SAFETY: defers to the system allocator and only counts.
unsafe impl GlobalAlloc for Counting {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        LIVE.fetch_add(layout.size() as isize, Ordering::Relaxed);
        unsafe { System.alloc(layout) }
    }

    unsafe fn dealloc(&self, ptr: *mut u8, layout: Layout) {
        LIVE.fetch_sub(layout.size() as isize, Ordering::Relaxed);
        unsafe { System.dealloc(ptr, layout) }
    }
}

#[global_allocator]
static ALLOCATOR: Counting = Counting;

const SIZE: TermSize = TermSize {
    cols: 120,
    rows: 40,
};

/// One cell is 24 bytes, and there are a primary and an alternate screen.
const SCREENS: isize = 2 * 120 * 40 * 24;

/// The parser reserves this for synchronized updates. Goober applies them at
/// once, so it is address space that is never touched.
const UNTOUCHED: isize = 2 * 1024 * 1024;

/// Wait for threads that are still starting or finishing.
fn settled() -> isize {
    let mut last = LIVE.load(Ordering::SeqCst);
    loop {
        std::thread::sleep(Duration::from_millis(200));
        let now = LIVE.load(Ordering::SeqCst);
        if now == last {
            return now;
        }
        last = now;
    }
}

/// Heap in use by a terminal that has printed 5,000 lines, then the same after
/// making the window taller and wider, and back again.
fn measure(mode: GridMode, file: &str) -> (isize, isize) {
    let before = settled();
    let command = CommandSpec {
        argv: vec!["/bin/cat".into(), file.into(), "-".into()],
        env: vec![],
        cwd: "/".into(),
    };
    let terminal = Terminal::spawn(&command, SIZE, mode).expect("spawn");
    while terminal.stats().output_bytes < 5_000 * 100 {
        std::thread::sleep(Duration::from_millis(10));
    }
    let printed = settled() - before;
    for size in [TermSize::new(120, 41), TermSize::new(140, 50), SIZE] {
        terminal.resize(size).expect("resize");
    }
    let resized = settled() - before;
    terminal.terminate(Duration::from_secs(5));
    (printed, resized)
}

#[test]
fn a_screen_only_terminal_allocates_no_history() {
    let dir = tempfile::tempdir().expect("temp dir");
    let path = dir.path().join("lines");
    let mut lines = String::new();
    for i in 0..5_000 {
        let _ = writeln!(lines, "{i:0>120}");
    }
    std::fs::write(&path, lines).expect("write lines");
    let file = path.to_str().expect("UTF-8 path");

    measure(GridMode::None, file); // Warm up lazily created state.
    let (ring_only, _) = measure(GridMode::None, file);
    let (screen_only, resized) = measure(GridMode::ScreenOnly, file);
    let (with_history, _) = measure(GridMode::Alacritty2000, file);

    let screen_cost = screen_only - ring_only - UNTOUCHED;
    let allowance = 16 * 1024;
    assert!(
        (SCREENS..SCREENS + allowance).contains(&screen_cost),
        "the live grid costs {screen_cost} bytes, its two screens {SCREENS}"
    );

    // Growing the window makes the emulator reserve 1,000 rows per screen.
    let kept = resized - screen_only;
    assert!(kept < 8 * 1_024, "a resize left {kept} bytes behind");

    // The same measurement does see history when there is some.
    let history_cost = with_history - screen_only;
    assert!(
        history_cost > 2_000 * 120 * 24,
        "2,000 lines of history cost only {history_cost} bytes"
    );
    println!(
        "ring and thread {ring_only}, screens {screen_cost}, resize {kept}, history {history_cost}"
    );
}
