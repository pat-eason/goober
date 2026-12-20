//! The terminals a benchmark runs.

use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use goober_engine::spawn::{Environment, Program};
use goober_pty::{GridMode, Pty, TermSize, Terminal};
use loadgen::Colors;
use nix::sys::signal::kill;
use nix::unistd::Pid;

use crate::Result;

#[derive(clap::Args, Clone)]
pub struct FleetArgs {
    /// Number of terminals.
    #[arg(long, default_value_t = 300)]
    pub sessions: u32,
    /// How many of them stream output when told to.
    #[arg(long, default_value_t = 10)]
    pub active: u32,
    /// Lines every terminal prints before anything is measured.
    #[arg(long, default_value_t = 2_000)]
    pub scrollback: u32,
    /// Output rate of each active terminal.
    #[arg(long, default_value_t = 1_000_000)]
    pub bytes_per_sec: u64,
    /// Colours of everything they print.
    #[arg(long, value_enum, default_value_t)]
    pub colors: Colors,
    #[arg(long, value_enum, default_value = "screen")]
    pub grid: crate::Grid,
    #[arg(long, default_value_t = 120)]
    pub cols: u16,
    #[arg(long, default_value_t = 40)]
    pub rows: u16,
}

pub struct Fleet {
    args: FleetArgs,
    pub launcher: Launcher,
    pub terminals: Vec<Terminal>,
    pub spawn_times: Vec<Duration>,
}

impl Fleet {
    /// Start every terminal, one after the other.
    pub fn spawn(args: &FleetArgs, data_dir: &Path) -> Result<Self> {
        let mut fleet = Self {
            args: args.clone(),
            launcher: Launcher::new(args.grid.mode(), data_dir)?,
            terminals: Vec::new(),
            spawn_times: Vec::new(),
        };
        let size = TermSize::new(args.cols, args.rows);
        for seed in 0..args.sessions {
            let mut program = vec![
                "idle-fill".to_owned(),
                format!("--lines={}", args.scrollback),
                format!("--seed={seed}"),
                format!("--cols={}", args.cols),
                format!("--colors={}", args.colors.name()),
            ];
            if seed < args.active {
                program.push(format!("--then-stream={}", args.bytes_per_sec));
            }
            let started = Instant::now();
            let terminal = fleet.launcher.start(&program, size)?;
            fleet.spawn_times.push(started.elapsed());
            fleet.terminals.push(terminal);
        }
        Ok(fleet)
    }

    /// Wait until every terminal has printed its lines, and no more than that.
    pub fn wait_until_filled(&self) -> Result<()> {
        let deadline = Instant::now() + Duration::from_secs(120);
        for (seed, terminal) in self.terminals.iter().enumerate() {
            let args = &self.args;
            let expected = loadgen::fill_len(seed as u64, args.scrollback, args.cols, args.colors);
            while terminal.stats().output_bytes < expected {
                if Instant::now() > deadline {
                    return Err(format!("terminal {seed} did not finish printing").into());
                }
                std::thread::sleep(Duration::from_millis(5));
            }
            // macOS now and then repeats the carriage return it adds to a
            // newline, so a few extra bytes are normal.
            let extra = terminal.stats().output_bytes - expected;
            if extra > u64::from(args.scrollback) / 100 + 10 {
                return Err(format!("terminal {seed} printed {extra} bytes too many").into());
            }
        }
        Ok(())
    }

    /// Tell the active terminals to start streaming, and wait until they do.
    pub fn start_streams(&self) -> Result<()> {
        let printed = |terminal: &Terminal| terminal.stats().output_bytes;
        let before: Vec<u64> = self.streaming().iter().map(printed).collect();
        for terminal in self.streaming() {
            terminal.write_input(b"\r")?;
        }
        if self.args.bytes_per_sec == 0 {
            return Ok(());
        }
        // They make up their text first, which takes a slow machine longer than
        // a short run lasts.
        let deadline = Instant::now() + Duration::from_secs(120);
        for (terminal, before) in self.streaming().iter().zip(before) {
            // The terminal echoes the key, so a few bytes are not yet a stream.
            while printed(terminal) < before + u64::from(self.args.cols) {
                if Instant::now() > deadline {
                    return Err("a terminal did not start to stream".into());
                }
                std::thread::sleep(Duration::from_millis(1));
            }
        }
        Ok(())
    }

    pub fn streaming(&self) -> &[Terminal] {
        &self.terminals[..self.args.active.min(self.args.sessions) as usize]
    }

    /// End every program and check, by process id, that none is left.
    pub fn stop(self) -> Result<()> {
        let pids: Vec<u32> = self.terminals.iter().map(Terminal::pid).collect();
        for terminal in &self.terminals {
            terminal.terminate(Duration::from_secs(2));
        }
        let left: Vec<u32> = pids
            .into_iter()
            .filter(|pid| kill(Pid::from_raw(*pid as i32), None).is_ok())
            .collect();
        if !left.is_empty() {
            return Err(format!("processes still running: {left:?}").into());
        }
        Ok(())
    }
}

/// Starts load generators. They are this same program, so there is no second
/// binary to find or to forget to rebuild.
pub struct Launcher {
    program: PathBuf,
    mode: GridMode,
    cwd: PathBuf,
}

impl Launcher {
    fn new(mode: GridMode, cwd: &Path) -> Result<Self> {
        Ok(Self {
            program: std::env::current_exe()?,
            mode,
            cwd: cwd.to_owned(),
        })
    }

    pub fn start(&self, program: &[String], size: TermSize) -> Result<Terminal> {
        // The way the engine starts everything.
        let env = Environment::new().set("TERM", "xterm-256color")?;
        let generator = Program::new(&self.program, env)
            .args(["loadgen"])
            .args(program)
            .dir(&self.cwd);
        Ok(generator.host(Pty::open(size)?, self.mode)?)
    }
}
