//! Programs that put a known load on a terminal.
//!
//! Every stream is generated from a seed, so each session prints different
//! text and the engine can tell exactly how many bytes to expect.

use std::fmt::Write as _;
use std::io::{self, BufRead, Read, Write};
use std::sync::atomic::{AtomicBool, Ordering};
use std::thread::{self, sleep};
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
    /// Colours of the text that `idle-fill`, `stream` and `flood` print.
    #[arg(long, value_enum, default_value_t, global = true)]
    pub colors: Colors,
    #[command(subcommand)]
    pub mode: Mode,
}

/// How many different 24-bit colours the text uses. Both print the same
/// characters and change colour at the same places.
#[derive(clap::ValueEnum, Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum Colors {
    /// 512 fixed colours, 8 steps of each component. Twice the 256-colour
    /// palette, and more than programs with a theme use.
    #[default]
    #[value(name = "512")]
    Fixed,
    /// Any of 16 million, so almost every word has a colour of its own.
    Random,
}

impl Colors {
    /// The name it has on the command line.
    pub fn name(self) -> &'static str {
        match self {
            Self::Fixed => "512",
            Self::Random => "random",
        }
    }

    /// One component, from a number below 256. The steps have as many digits
    /// on average as any number has, so lines are about as long either way.
    fn component(self, value: u32) -> u32 {
        const STEPS: [u32; 8] = [0, 36, 73, 109, 146, 182, 219, 255];
        match self {
            Self::Fixed => STEPS[value as usize / 32],
            Self::Random => value,
        }
    }
}

#[derive(clap::Subcommand, Debug, Clone)]
pub enum Mode {
    /// Print lines, then do nothing until input ends.
    IdleFill {
        #[arg(long)]
        lines: u32,
        /// When a line arrives on standard input, start streaming at this
        /// rate. The next line stops it, the one after starts it again.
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
            out.write_all(fill(args.seed, lines, args.cols, args.colors).as_bytes())?;
            out.flush()?;
            while let Some(rate) = then_stream
                && wait_for_line()?
            {
                let stop = AtomicBool::new(false);
                thread::scope(|scope| {
                    scope.spawn(|| {
                        // An error or the end of input also stops it.
                        let _ = wait_for_line();
                        stop.store(true, Ordering::Relaxed);
                    });
                    stream(&mut out, &args, rate, &stop)
                })?;
            }
            io::copy(&mut io::stdin().lock(), &mut io::sink())?;
        }
        Mode::Stream { bytes_per_sec } => {
            stream(&mut out, &args, bytes_per_sec, &AtomicBool::new(false))?;
        }
        Mode::Flood { mb } => {
            let text = fill(args.seed, 4_000, args.cols, args.colors);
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
pub fn fill(seed: u64, lines: u32, cols: u16, colors: Colors) -> String {
    let mut rng = Rng::new(seed);
    let mut text = String::new();
    for number in 0..lines {
        let start = text.len();
        let _ = write!(text, "{seed:04} {number:06} ");
        let mut width = text.len() - start;
        while width < usize::from(cols) {
            let word = (usize::from(cols) - width).min(8 + rng.below(5) as usize);
            let [r, g, b] = [(); 3].map(|()| colors.component(rng.below(256)));
            let _ = write!(text, "\x1b[38;2;{r};{g};{b}m");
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
pub fn fill_len(seed: u64, lines: u32, cols: u16, colors: Colors) -> u64 {
    fill(seed, lines, cols, colors).len() as u64 + u64::from(lines)
}

const TICK: Duration = Duration::from_millis(10);

/// Until `stop` is set.
fn stream(out: &mut impl Write, args: &Args, rate: u64, stop: &AtomicBool) -> io::Result<()> {
    let text = fill(args.seed ^ 0x5eed, 4_000, args.cols, args.colors);
    let mut chunks = text.as_bytes().iter().copied().cycle();
    let started = Instant::now();
    let mut sent = 0;
    while !stop.load(Ordering::Relaxed) {
        // Work from the total, so that a late tick is made up for.
        let due = (started.elapsed().as_secs_f64() * rate as f64) as u64;
        let chunk: Vec<u8> = chunks.by_ref().take((due - sent) as usize).collect();
        out.write_all(&chunk)?;
        out.flush()?;
        sent = due;
        sleep(TICK);
    }
    Ok(())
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
    use std::collections::HashSet;

    use super::*;

    const BOTH: [Colors; 2] = [Colors::Fixed, Colors::Random];

    /// The text without its escape sequences, and the colours in those.
    fn split(text: &str) -> (String, HashSet<&str>) {
        let mut visible = String::new();
        let mut colors = HashSet::new();
        for part in text.split('\x1b') {
            let (sequence, after) = part.split_once('m').unwrap_or(("", part));
            visible.push_str(after);
            colors.extend(sequence.strip_prefix("[38;2;"));
        }
        (visible, colors)
    }

    #[test]
    fn every_seed_prints_something_else() {
        for colors in BOTH {
            let a = fill(1, 50, 120, colors);
            let b = fill(2, 50, 120, colors);
            for (a, b) in a.lines().zip(b.lines()) {
                assert_ne!(a[12..], b[12..]);
            }
            assert_eq!(a, fill(1, 50, 120, colors));
        }
    }

    #[test]
    fn lines_fill_the_width_and_overflow_the_ring() {
        for colors in BOTH {
            for line in fill(3, 100, 120, colors).lines() {
                assert_eq!(split(line).0.len(), 120, "{line:?}");
            }
            assert!(fill_len(3, 2_000, 120, colors) > 512 * 1024);
        }
    }

    #[test]
    fn the_default_has_at_most_512_colors_for_all_seeds_together() {
        let texts: Vec<String> = (0..10)
            .map(|seed| fill(seed, 4_000, 120, Colors::default()))
            .collect();
        let used: HashSet<&str> = texts.iter().flat_map(|text| split(text).1).collect();
        assert_eq!(used.len(), 512);
        let random = fill(0, 4_000, 120, Colors::Random);
        assert!(split(&random).1.len() > 40_000);
    }

    #[test]
    fn the_colors_change_nothing_else() {
        let [fixed, random] = BOTH.map(|colors| fill(7, 4_000, 120, colors));
        assert_eq!(split(&fixed).0, split(&random).0);
        let ratio = fixed.len() as f64 / random.len() as f64;
        assert!((0.98..1.02).contains(&ratio), "{ratio}");
    }
}
