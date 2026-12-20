//! `engine-bench run`: many terminals, most of them quiet.

use std::path::PathBuf;
use std::time::{Duration, Instant};

use goober_pty::{Terminal, raise_nofile};
use serde_json::{Value, json};

use crate::data_dir::DataDir;
use crate::fleet::{Fleet, FleetArgs};
use crate::metrics::{CpuMeter, Memory, Timings, mb, memory, round};
use crate::{Result, report};

#[derive(clap::Args)]
pub struct Args {
    #[command(flatten)]
    fleet: FleetArgs,
    /// Seconds to run with the active terminals streaming. Memory is measured
    /// at the end of it.
    #[arg(long, default_value_t = 60)]
    duration: u64,
    /// Seconds to measure idle CPU before the streams start.
    #[arg(long, default_value_t = 60)]
    idle_duration: u64,
    /// Report file. Standard output when missing.
    #[arg(long)]
    json: Option<PathBuf>,
}

/// Snapshots to time at least, so that a small run still has a p95.
const MIN_SNAPSHOTS: usize = 20;

pub fn run(args: Args) -> Result<()> {
    let started = Instant::now();
    let nofile = raise_nofile()?;
    let data_dir = DataDir::open()?;
    let mut timeline = Vec::new();
    let mut sample = |phase: &str| -> Result<Memory> {
        let at = started.elapsed().as_secs_f64();
        let memory = memory(data_dir.path())?;
        timeline.push(json!({
            "phase": phase,
            "uptime_s": round(at, 1),
            "footprint_mb": mb(memory.footprint),
            "footprint_peak_mb": memory.footprint_peak.map(mb),
            "rss_mb": mb(memory.rss),
        }));
        Ok(memory)
    };

    let before = sample("no_terminals")?.footprint;
    let spawning = Instant::now();
    let fleet = Fleet::spawn(&args.fleet, data_dir.path())?;
    let spawn_total = spawning.elapsed();
    fleet.wait_until_filled()?;
    // Let the last reader threads go back to sleep.
    std::thread::sleep(Duration::from_secs(2));
    sample("printed")?;

    let idle = CpuMeter::start()?;
    std::thread::sleep(Duration::from_secs(args.idle_duration));
    let cpu_idle = idle.percent()?;
    sample("idle")?;

    fleet.start_streams()?;
    let printed_before = printed(fleet.streaming());
    let streaming = Instant::now();
    let active = CpuMeter::start()?;
    std::thread::sleep(Duration::from_secs(args.duration));
    let cpu_active = active.percent()?;
    let streamed = printed(fleet.streaming()) - printed_before;
    let stream_time = streaming.elapsed().as_secs_f64();

    // The numbers the gate uses: streams still running.
    let measured_at = started.elapsed();
    let memory_now = sample("streaming")?;

    let (snapshots, snapshot_bytes) = time_snapshots(&fleet)?;
    let after_snapshots = sample("after_snapshots")?.footprint;

    let stats: Vec<_> = fleet.terminals.iter().map(Terminal::stats).collect();
    let lost = fleet.terminals.iter().filter(|t| t.exit_status().is_some());
    let lost = lost.count();
    let spawns = Timings::new(fleet.spawn_times.clone());
    let sessions = fleet.terminals.len();
    let growth = memory_now.footprint.saturating_sub(before);

    let result = json!({
        "tool": "engine-bench run",
        "sessions": sessions,
        "active": fleet.streaming().len(),
        "lines_printed": args.fleet.scrollback,
        "cols": args.fleet.cols,
        "rows": args.fleet.rows,
        "grid_mode": args.fleet.grid.name(),
        "colors": args.fleet.colors.name(),
        "duration_s": args.duration,
        "idle_duration_s": args.idle_duration,
        "uptime_at_measurement_s": round(measured_at.as_secs_f64(), 1),
        "memory_source": memory_now.source,
        "engine_footprint_mb": mb(memory_now.footprint),
        "engine_rss_mb": mb(memory_now.rss),
        "footprint_per_session_kb": growth / sessions.max(1) as u64 / 1_000,
        "footprint_after_snapshots_mb": mb(after_snapshots),
        "ring_mb": mb(stats.iter().map(|s| s.ring_bytes as u64).sum()),
        "live_history_lines_max": stats.iter().map(|s| s.history_lines).max(),
        "spawn_p50_ms": spawns.percentile(50.0),
        "spawn_p95_ms": spawns.percentile(95.0),
        "spawn_max_ms": spawns.percentile(100.0),
        "spawn_total_s": round(spawn_total.as_secs_f64(), 3),
        "snapshot_p50_ms": snapshots.percentile(50.0),
        "snapshot_p95_ms": snapshots.percentile(95.0),
        "snapshot_max_ms": snapshots.percentile(100.0),
        "snapshot_bytes_max": snapshot_bytes,
        "cpu_idle_pct": cpu_idle,
        "cpu_active_pct": cpu_active,
        "stream_bytes": streamed,
        "stream_s": round(stream_time, 3),
        "stream_mb_per_s": round(streamed as f64 / stream_time / 1e6, 3),
        "sessions_lost": lost,
        "samples": spawns.count().min(snapshots.count()),
        "spawn_samples": spawns.count(),
        "snapshot_samples": snapshots.count(),
        "nofile_before": nofile.before,
        "nofile_after": nofile.after,
        "memory_timeline": timeline,
    });
    fleet.stop()?;
    if lost > 0 {
        return Err(format!("{lost} terminals ended early").into());
    }
    report(args.json, &result)
}

fn printed(terminals: &[Terminal]) -> u64 {
    terminals.iter().map(|t| t.stats().output_bytes).sum()
}

/// Attach to every terminal in turn, with the streams still running.
fn time_snapshots(fleet: &Fleet) -> Result<(Timings, Value)> {
    let typed = || -> u64 { fleet.terminals.iter().map(|t| t.stats().input_bytes).sum() };
    let typed_before = typed();
    let mut times = Vec::new();
    let mut largest = None;
    while times.len() < MIN_SNAPSHOTS.max(fleet.terminals.len()) && !fleet.terminals.is_empty() {
        for terminal in &fleet.terminals {
            let started = Instant::now();
            let attached = terminal.attach();
            times.push(started.elapsed());
            largest = largest.max(Some(attached.snapshot.vt.len()));
        }
    }
    if typed() != typed_before {
        return Err("attaching sent input to a program".into());
    }
    Ok((Timings::new(times), json!(largest)))
}
