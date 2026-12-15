//! Programs that put a known load on a terminal.
//!
//! Every stream is generated from a seed, so each session prints different
//! text and the engine can tell exactly how many bytes to expect.

use std::fmt::Write as _;
use std::io::{self, BufRead, Read, Write};
use std::thread::sleep;
use std::time::{Duration, Instant};

use rustix::termios::{OptionalActions, tcgetattr, tcsetattr};

#[derive(clap::Args, Debug, Clone)]
pub struct Args {
    /// Makes the output of this process different from every other seed.
    #[arg(long, default_value_t = 0, global = true)]
    pub seed: u64,
    /// Width of the generated lines.
    #[arg(long, default_value_t = 120, global = true)]
    pub cols: u16,
    /// Height assumed by `redraw`.
    #[arg(long, default_value_t = 40, global = true)]
    pub rows: u16,
    /// Print nothing until a line arrives on standard input.
    #[arg(long, global = true)]
    pub wait: bool,
    #[command(subcommand)]
    pub mode: Mode,
}

#[derive(clap::Subcommand, Debug, Clone)]
pub enum Mode {
    /// Print lines, then do nothing until input ends.
    IdleFill {
        #[arg(long)]
        lines: u32,
        /// When a line arrives on standard input, start streaming at this rate.
        #[arg(long)]
        then_stream: Option<u64>,
    },
    /// Print coloured text at a steady rate until killed.
    Stream {
        #[arg(long)]
        bytes_per_sec: u64,
    },
    /// Print coloured text as fast as the terminal takes it, then exit.
    Flood {
        #[arg(long)]
        mb: u64,
    },
    /// Repaint a full-screen program until killed.
    Redraw {
        #[arg(long)]
        fps: u32,
    },
    /// Print back every byte typed, as a full-screen program would.
    Echo,
}

/// Run until done, or until the terminal goes away.
pub fn run(args: Args) {
    // Any error means the terminal closed. There is nobody left to tell.
    let _ = try_run(args);
}

fn try_run(args: Args) -> io::Result<()> {
    let mut out = io::stdout().lock();
    if args.wait {
        wait_for_line()?;
    }
    match args.mode {
        Mode::IdleFill { lines, then_stream } => {
            out.write_all(fill(args.seed, lines, args.cols).as_bytes())?;
            out.flush()?;
            if let Some(rate) = then_stream
                && wait_for_line()?
            {
                stream(&mut out, args.seed, args.cols, rate)?;
            }
            io::copy(&mut io::stdin().lock(), &mut io::sink())?;
        }
        Mode::Stream { bytes_per_sec } => stream(&mut out, args.seed, args.cols, bytes_per_sec)?,
        Mode::Flood { mb } => {
            let text = fill(args.seed, 4_000, args.cols);
            let mut left = mb * 1_000_000;
            while left > 0 {
                let take = text.len().min(left as usize);
                out.write_all(&text.as_bytes()[..take])?;
                left -= take as u64;
            }
            out.flush()?;
        }
        Mode::Redraw { fps } => redraw(&mut out, &args, fps)?,
        Mode::Echo => echo(&mut out)?,
    }
    Ok(())
}

/// Returns false when input ended instead.
fn wait_for_line() -> io::Result<bool> {
    Ok(io::stdin().lock().read_line(&mut String::new())? > 0)
}

/// `lines` full-width lines of text with a colour change every few characters,
/// which is dense for real output: about 2.6 bytes per visible character, so
/// 2,000 lines at 120 columns overflow a 512 KiB ring.
pub fn fill(seed: u64, lines: u32, cols: u16) -> String {
    let mut rng = Rng::new(seed);
    let mut text = String::new();
    for number in 0..lines {
        let start = text.len();
        let _ = write!(text, "{seed:04} {number:06} ");
        let mut width = text.len() - start;
        while width < usize::from(cols) {
            let word = (usize::from(cols) - width).min(8 + rng.below(5) as usize);
            let (a, b, c) = (rng.below(256), rng.below(256), rng.below(256));
            let _ = write!(text, "\x1b[38;2;{a};{b};{c}m");
            for _ in 0..word {
                text.push(char::from(b'!' + rng.below(94) as u8));
            }
            width += word;
        }
        text.push_str("\x1b[0m\n");
    }
    text
}

/// Bytes a terminal receives for [`fill`]: it turns every newline into two.
pub fn fill_len(seed: u64, lines: u32, cols: u16) -> u64 {
    fill(seed, lines, cols).len() as u64 + u64::from(lines)
}

const TICK: Duration = Duration::from_millis(10);

fn stream(out: &mut impl Write, seed: u64, cols: u16, bytes_per_sec: u64) -> io::Result<()> {
    let text = fill(seed ^ 0x5eed, 4_000, cols);
    let mut chunks = text.as_bytes().iter().copied().cycle();
    let started = Instant::now();
    let mut sent = 0;
    loop {
        // Work from the total, so that a late tick is made up for.
        let due = (started.elapsed().as_secs_f64() * bytes_per_sec as f64) as u64;
        let chunk: Vec<u8> = chunks.by_ref().take((due - sent) as usize).collect();
        out.write_all(&chunk)?;
        out.flush()?;
        sent = due;
        sleep(TICK);
    }
}

fn redraw(out: &mut impl Write, args: &Args, fps: u32) -> io::Result<()> {
    let mut rng = Rng::new(args.seed);
    let width = usize::from(args.cols);
    out.write_all(b"\x1b[?1049h\x1b[?25l\x1b[2J")?;
    for frame in 0_u64.. {
        // Synchronized, like the programs this stands in for.
        let mut text = String::from("\x1b[?2026h\x1b[H\x1b[7m");
        let _ = write!(text, "{:<width$}", format!(" frame {frame}"));
        text.push_str("\x1b[0m");
        for row in 2..=args.rows {
            let color = rng.below(256);
            let bar = rng.below(u32::from(args.cols)) as usize;
            let _ = write!(text, "\x1b[{row};1H\x1b[38;5;{color}m{:#<bar$}\x1b[K", "");
        }
        text.push_str("\x1b[0m\x1b[?2026l");
        out.write_all(text.as_bytes())?;
        out.flush()?;
        sleep(Duration::from_secs(1) / fps.max(1));
    }
    Ok(())
}

fn echo(out: &mut impl Write) -> io::Result<()> {
    let stdin = io::stdin();
    if let Ok(mut settings) = tcgetattr(&stdin) {
        settings.make_raw();
        tcsetattr(&stdin, OptionalActions::Now, &settings)?;
    }
    out.write_all(b"ready\r\n")?;
    out.flush()?;
    let mut stdin = stdin.lock();
    let mut buf = [0; 1024];
    loop {
        let n = stdin.read(&mut buf)?;
        if n == 0 {
            return Ok(());
        }
        out.write_all(&buf[..n])?;
        out.flush()?;
    }
}

struct Rng(u64);

impl Rng {
    fn new(seed: u64) -> Self {
        Self((seed + 1).wrapping_mul(0x9e37_79b9_7f4a_7c15))
    }

    fn below(&mut self, n: u32) -> u32 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        ((self.0 >> 32) as u32) % n
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_seed_prints_something_else() {
        let a = fill(1, 50, 120);
        let b = fill(2, 50, 120);
        for (a, b) in a.lines().zip(b.lines()) {
            assert_ne!(a[12..], b[12..]);
        }
        assert_eq!(a, fill(1, 50, 120));
    }

    #[test]
    fn lines_fill_the_width_and_overflow_the_ring() {
        for line in fill(3, 100, 120).lines() {
            let visible: usize = line
                .split('\x1b')
                .map(|part| {
                    part.split_once('m')
                        .map_or(part.len(), |(_, text)| text.len())
                })
                .sum();
            assert_eq!(visible, 120, "{line:?}");
        }
        assert!(fill_len(3, 2_000, 120) > 512 * 1024);
    }
}
