//! What the operating system says about a process.

use std::path::Path;
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

use nix::sys::resource::{UsageWho, getrusage};
use nix::sys::time::TimeValLike;
use serde_json::{Value, json};

use crate::Result;

/// Megabytes are 1,000,000 bytes throughout.
pub fn mb(bytes: u64) -> f64 {
    round(bytes as f64 / 1e6, 1)
}

pub fn round(value: f64, digits: i32) -> f64 {
    let scale = 10_f64.powi(digits);
    (value * scale).round() / scale
}

pub struct Memory {
    /// What the system charges the process, as shown by Activity Monitor.
    /// Includes compressed memory, excludes pages never touched.
    pub footprint: u64,
    pub footprint_peak: Option<u64>,
    pub rss: u64,
    pub source: &'static str,
}

/// Memory of this process, measured from outside it.
pub fn memory(scratch: &Path) -> Result<Memory> {
    let pid = std::process::id().to_string();
    let ps = Command::new("/bin/ps")
        .args(["-o", "rss=", "-p", &pid])
        .output()?;
    let rss: u64 = String::from_utf8(ps.stdout)?.trim().parse()?;
    let rss = rss * 1024;
    let (footprint, footprint_peak, source) = match footprint(&pid, scratch) {
        Some((now, peak)) => (now, peak, "footprint"),
        None => (rss, None, "ps_rss"),
    };
    Ok(Memory {
        footprint,
        footprint_peak,
        rss,
        source,
    })
}

fn footprint(pid: &str, scratch: &Path) -> Option<(u64, Option<u64>)> {
    let file = scratch.join("footprint.json");
    let status = Command::new("/usr/bin/footprint")
        .args(["-p", pid, "-j"])
        .arg(&file)
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .ok()?;
    let report: Value = serde_json::from_slice(&std::fs::read(&file).ok()?).ok()?;
    let _ = std::fs::remove_file(&file);
    let totals = &report["processes"][0]["auxiliary"];
    let now = totals["phys_footprint"].as_u64()?;
    status
        .success()
        .then(|| (now, totals["phys_footprint_peak"].as_u64()))
}

/// CPU time used by this process, not counting its children.
pub fn cpu_time() -> Result<Duration> {
    let usage = getrusage(UsageWho::RUSAGE_SELF)?;
    let total = usage.user_time() + usage.system_time();
    Ok(Duration::from_micros(total.num_microseconds() as u64))
}

/// CPU use over a stretch of time, as a percentage of one core.
pub struct CpuMeter {
    started: Instant,
    cpu: Duration,
}

impl CpuMeter {
    pub fn start() -> Result<Self> {
        Ok(Self {
            started: Instant::now(),
            cpu: cpu_time()?,
        })
    }

    pub fn percent(&self) -> Result<f64> {
        let used = cpu_time()? - self.cpu;
        let percent = used.as_secs_f64() / self.started.elapsed().as_secs_f64() * 100.0;
        Ok(round(percent, 2))
    }
}

/// Sorted timings, in milliseconds.
pub struct Timings(Vec<f64>);

impl Timings {
    pub fn new(samples: Vec<Duration>) -> Self {
        let mut samples: Vec<f64> = samples.iter().map(|d| d.as_secs_f64() * 1e3).collect();
        samples.sort_unstable_by(f64::total_cmp);
        Self(samples)
    }

    pub fn count(&self) -> usize {
        self.0.len()
    }

    /// The smallest sample that at least `percent` of samples do not exceed.
    pub fn percentile(&self, percent: f64) -> Value {
        let rank = (self.0.len() as f64 * percent / 100.0).ceil() as usize;
        match self.0.get(rank.saturating_sub(1)) {
            Some(value) => json!(round(*value, 3)),
            None => Value::Null,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn percentiles_use_the_nearest_rank() {
        let timings = Timings::new((1..=200).rev().map(Duration::from_millis).collect());
        assert_eq!(timings.percentile(50.0), json!(100.0));
        assert_eq!(timings.percentile(95.0), json!(190.0));
        assert_eq!(timings.percentile(99.0), json!(198.0));
        assert_eq!(timings.percentile(100.0), json!(200.0));
        assert_eq!(Timings::new(vec![]).percentile(95.0), Value::Null);
    }
}
