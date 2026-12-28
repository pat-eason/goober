//! Snapshot tests that need no pseudo-terminal: program output goes straight
//! into a [`Session`], and snapshots are read back by a second emulator.

use std::fmt::Write as _;
use std::io::Write;

use alacritty_terminal::event::EventListener;
use alacritty_terminal::grid::Dimensions;
use alacritty_terminal::index::{Column, Line};
use alacritty_terminal::term::TermMode;
use alacritty_terminal::term::cell::Flags;

use crate::screen::{Emulator, Grid, Screen, TermSize, visible_char};
use crate::terminal::{ATTACH_HISTORY, GridMode, RING_CAPACITY, Session};

const SIZE: TermSize = TermSize { cols: 40, rows: 12 };

/// Hand-written output streams. Each ends in a state that is easy to get
/// wrong, and is followed by `CONTINUATION` in one of the tests.
const FIXTURES: [(&str, &str); 8] = [
    (
        "colors",
        "\x1b[31mred\x1b[0m \x1b[1;92mbright\x1b[22;39m \x1b[38;5;208mindexed\x1b[0m\r\n\
         \x1b[48;2;10;20;30mtruecolor bg\x1b[K\x1b[0m\r\n\
         \x1b[4:3;58;2;255;0;0mcurly\x1b[0m \x1b[7minverse\x1b[27m \x1b[9mstrike\x1b[0m\r\n\
         \x1b[44m\x1b[2Kblue row\r\n\r\n\x1b[2;3mdim italic",
    ),
    (
        "cursor_moves",
        "\x1b[2J\x1b[5;10Hfive-ten\x1b[1;1Htop\x1b[12;38Hend\x1b[6;1Hsix\x1b[3A\x1b[4Cup\
         \x1b[B\x1b[10Dleft\x1b[8;5H\x1b7\x1b[1mbold\x1b8back\x1b[9;20Hgone\x1b[2D\x1b[X\
         \x1b[10;1Habcdef\x1b[10;3H\x1b[2P\x1b[4@\x1b[11;40H!",
    ),
    (
        "alt_screen",
        "$ vim notes\r\nshell line two\r\n\x1b[33m$ \x1b[?1049h\x1b[2J\x1b[H\x1b[7m status \x1b[0m\
         \x1b[4;1Halt body\x1b[12;1H\x1b[32m:wq",
    ),
    (
        "alt_screen_exit",
        "before\r\n\x1b[35m$ \x1b[?1049h\x1b[2J\x1b[Hinside the alternate screen\x1b[?1049lafter\r\n$ ",
    ),
    (
        "wide_chars",
        "\u{4f60}\u{597d} wide\r\n123456789012345678901234567890123456789\u{754c}wraps\r\n\
         e\u{301}a\u{308} combining \u{1f680}\r\n\x1b[41m\u{6f22}\u{5b57}\x1b[0m|",
    ),
    (
        "scroll_region",
        "row1\r\nrow2\r\nrow3\r\nrow4\r\nrow5\r\nrow6\x1b[2;5r\x1b[5;1H\nscrolled\r\nagain\
         \x1b[2;1H\x1bMinserted\x1b[3;1H\x1b[L\x1b[4;1H\x1b[M\x1b[?6h\x1b[2;3Horigin",
    ),
    (
        "tabs",
        "a\tb\tc\r\n\x1b[3g\x1b[5G\x1bH\x1b[15G\x1bH\r\tfive\tfifteen\r\n\x1b[5G\x1b[g\r\tx\r\n",
    ),
    (
        "charset_switch",
        "\x1b(0lqqqk\x1b(B box\r\n\x1b)0\x0ex  x\x0f plain\r\n\x1b(0mqqqj\r\n\x1b(B\x1b)0shifted \x0eqqq",
    ),
];

/// Output whose effect depends on modes, colours, tab stops, charsets, the
/// scroll region and the saved cursor.
const CONTINUATION: &str =
    "qx\tT\r\n\nnext\x1b8saved\x1b[2;2Hhome\r\n\r\n\r\n\r\n\r\n\x1b[?1049lX\r\ny";

fn session(mode: GridMode, chunks: &[&[u8]]) -> Session {
    let mut session = Session::new(SIZE, mode);
    for chunk in chunks {
        session.output(chunk);
    }
    session
}

/// Draw a snapshot on a fresh terminal, as a view would.
fn view(session: &mut Session) -> Grid {
    let snapshot = session.capture().build();
    let mut view = Grid::new(snapshot.size, ATTACH_HISTORY);
    view.advance(&snapshot.vt);
    view
}

/// The terminal that was never detached from.
fn reference(bytes: &[u8]) -> Grid {
    let mut grid = Grid::new(SIZE, ATTACH_HISTORY);
    grid.advance(bytes);
    grid
}

/// Every attribute of every cell from `top` to the bottom row.
fn cells<L: EventListener>(emulator: &Emulator<L>, top: i32) -> Vec<String> {
    let grid = emulator.term.grid();
    let rows = grid.screen_lines() as i32;
    let waiting = [&grid.cursor, &grid.saved_cursor]
        .map(|cursor| cursor.input_needs_wrap.then_some(cursor.point.line.0));
    let mut out = Vec::new();
    for line in top..rows {
        for col in 0..grid.columns() {
            let cell = &grid[Line(line)][Column(col)];
            let mut flags = cell.flags;
            if line == rows - 1 || waiting.contains(&Some(line)) {
                // A wrap marker cannot be reproduced with no row below it, or
                // where the cursor waits past the last column.
                flags.remove(Flags::WRAPLINE);
            }
            // Only matters when reflowing; see the snapshot module.
            flags.remove(Flags::LEADING_WIDE_CHAR_SPACER);
            // Half a wide character shows as a blank.
            let half = |col: usize, half| {
                col < grid.columns() && grid[Line(line)][Column(col)].flags.contains(half)
            };
            let mut shown = visible_char(cell);
            if flags.contains(Flags::WIDE_CHAR) && !half(col + 1, Flags::WIDE_CHAR_SPACER) {
                flags.remove(Flags::WIDE_CHAR);
                shown = ' ';
            }
            if col == 0 || !half(col - 1, Flags::WIDE_CHAR) {
                flags.remove(Flags::WIDE_CHAR_SPACER);
            }
            let mut text = format!("{line}:{col} {shown:?} ");
            let _ = write!(text, "{:?}/{:?} {flags:?} ", cell.fg, cell.bg);
            let _ = write!(text, "{:?} ", cell.zerowidth().unwrap_or_default());
            let link = cell.hyperlink().map(|link| link.uri().to_owned());
            let _ = write!(text, "{:?} {link:?}", cell.underline_color());
            out.push(text);
        }
    }
    out
}

#[track_caller]
fn assert_same(name: &str, got: &mut Grid, want: &mut Grid) {
    let (got, want) = (&mut got.emulator, &mut want.emulator);
    for (got, want) in cells(got, 0).iter().zip(&cells(want, 0)) {
        assert_eq!(got, want, "{name}: cell differs");
    }
    assert_eq!(got.term.mode(), want.term.mode(), "{name}: modes");
    let (top, bottom) = want.scroll_region();
    assert_eq!(got.scroll_region(), (top, bottom), "{name}: region");
    let cursor = |e: &Emulator<_>| {
        let cursor = &e.term.grid().cursor;
        (cursor.point, cursor.input_needs_wrap)
    };
    let row = cursor(want).0.line.0 as usize;
    if !want.term.mode().contains(TermMode::ORIGIN) || (top..=bottom).contains(&row) {
        assert_eq!(cursor(got), cursor(want), "{name}: cursor");
    }
    assert_eq!(got.tab_stops(), want.tab_stops(), "{name}: tab stops");
}

#[test]
fn snapshot_roundtrip() {
    for (name, stream) in FIXTURES {
        // `None` takes the whole screen from the replayed ring; `ScreenOnly`
        // takes it from the live grid. Both must match.
        for mode in [
            GridMode::None,
            GridMode::ScreenOnly,
            GridMode::Alacritty2000,
        ] {
            let mut session = session(mode, &[stream.as_bytes()]);
            let name = format!("{name} {mode:?}");
            let mut want = reference(stream.as_bytes());
            assert_same(&name, &mut view(&mut session), &mut want);
        }
    }
}

#[test]
fn snapshot_roundtrip_continues_identically() {
    for (name, stream) in FIXTURES {
        let mut session = session(GridMode::ScreenOnly, &[stream.as_bytes()]);
        let mut view = view(&mut session);
        let mut want = reference(stream.as_bytes());
        for chunk in CONTINUATION.as_bytes().chunks(7) {
            view.advance(chunk);
            want.advance(chunk);
        }
        assert_same(name, &mut view, &mut want);
    }
}

/// Cut every fixture at every byte, so that snapshots land inside escape
/// sequences and characters, then deliver the rest live.
#[test]
fn snapshot_roundtrip_at_every_cut() {
    for (name, stream) in FIXTURES {
        let bytes = stream.as_bytes();
        for cut in 0..bytes.len() {
            let (before, after) = bytes.split_at(cut);
            let mut session = session(GridMode::ScreenOnly, &[before]);
            let mut view = view(&mut session);
            view.advance(after);
            let name = format!("{name} cut at {cut}");
            assert_same(&name, &mut view, &mut reference(bytes));
        }
    }
}

#[test]
fn snapshot_does_not_disturb_the_live_grid() {
    for (name, stream) in FIXTURES {
        let mut watched = session(GridMode::ScreenOnly, &[stream.as_bytes()]);
        let first = watched.capture().build();
        assert_eq!(first, watched.capture().build(), "{name}");
        watched.output(CONTINUATION.as_bytes());

        let mut alone = session(GridMode::ScreenOnly, &[stream.as_bytes()]);
        alone.output(CONTINUATION.as_bytes());
        assert_eq!(watched.screen(), alone.screen(), "{name}");
    }
}

/// Random but well-formed output, including combinations nobody would write.
#[test]
fn snapshot_roundtrip_random_streams() {
    for seed in 1..=500 {
        let stream = random_stream(seed);
        let mut session = session(GridMode::ScreenOnly, &[&stream]);
        let mut view = view(&mut session);
        let mut want = reference(&stream);
        assert_same(&format!("seed {seed}"), &mut view, &mut want);
    }
}

fn random_stream(seed: u64) -> Vec<u8> {
    let mut rng = Rng(seed.wrapping_mul(0x9e37_79b9_7f4a_7c15));
    let mut out = String::new();
    for _ in 0..200 {
        let (a, b) = (rng.below(14), rng.below(44));
        let _ = match rng.below(25) {
            0 => write!(out, "\x1b[{a};{b}H"),
            1 => write!(out, "\x1b[3{};4{}m", a % 8, b % 8),
            2 => write!(out, "\x1b[38;5;{};48;2;{a};{b};9m", a * 11),
            3 => write!(out, "\x1b[0m"),
            4 => write!(out, "\x1b[{}m", [1, 2, 3, 4, 7, 8, 9, 21, 24, 27][a % 10]),
            5 => write!(out, "\x1b[{}K", a % 3),
            6 => write!(out, "\x1b[{}J", a % 3),
            7 => write!(out, "\x1b[{};{}r", a % 6 + 1, b % 6 + 7),
            8 => write!(out, "\x1b[{}L", a % 4),
            9 => write!(out, "\x1b[{}M", a % 4),
            10 => write!(out, "\x1b[{}S\x1b[{}T", a % 3, b % 3),
            11 => write!(out, "\x1b{}", ['7', '8', 'M', 'D', 'E'][a % 5]),
            12 => write!(
                out,
                "\x1b[?{}{}",
                [6, 7, 25, 1, 2004][a % 5],
                ['h', 'l'][b % 2]
            ),
            13 => write!(out, "\x1b[4{}", ['h', 'l', 'l'][a % 3]),
            14 => write!(out, "\x1b[?1049{}", ['h', 'l'][a % 2]),
            15 => write!(out, "\x1b{}{}", ['(', ')'][a % 2], ['0', 'B'][b % 2]),
            16 => write!(out, "{}", ['\x0e', '\x0f', '\t', '\x08'][a % 4]),
            17 => write!(
                out,
                "\x1b]8;id=x{a};https://example.com/{b}\x1b\\link\x1b]8;;\x1b\\"
            ),
            18 => write!(out, "\r\n"),
            19 => write!(out, "\u{4f60}\u{597d}e\u{301}"),
            _ => write!(
                out,
                "{}",
                "lorem ipsum dolor sit amet elit".split_at(b % 31).0
            ),
        };
    }
    out.into_bytes()
}

#[test]
fn arbitrary_bytes_are_survived() {
    const ESCAPES: &[u8] = b"\x1b\x1b\x1b[]P;?0123456789hlmrHJK$c\x07\x18";
    for seed in 1..=300 {
        let mut rng = Rng(seed);
        let bytes: Vec<u8> = (0..2_000)
            .map(|_| match rng.below(4) {
                0 => ESCAPES[rng.below(ESCAPES.len())],
                _ => rng.below(256) as u8,
            })
            .collect();
        let mut session = session(GridMode::ScreenOnly, &[&bytes]);
        view(&mut session);
        session.resize(TermSize::new(2, 1));
        view(&mut session);
        session.resize(TermSize::new(200, 60));
        view(&mut session);
    }
}

struct Rng(u64);

impl Rng {
    fn below(&mut self, n: usize) -> usize {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        (self.0 % n as u64) as usize
    }
}

#[test]
fn scrollback_is_rebuilt_from_the_ring() {
    let mut lines = String::new();
    for i in 0..3_000 {
        let _ = write!(lines, "\x1b[3{}mline {i}\x1b[0m\r\n", i % 8);
    }
    let mut session = session(GridMode::ScreenOnly, &[lines.as_bytes()]);
    assert_eq!(session.history_lines(), 0);

    let view = view(&mut session);
    let want = reference(lines.as_bytes());
    let top = -(ATTACH_HISTORY as i32);
    assert_eq!(view.emulator.term.history_size(), ATTACH_HISTORY);
    assert_eq!(cells(&view.emulator, top), cells(&want.emulator, top));
}

#[test]
fn a_wrapped_line_survives_the_history_boundary() {
    // 20 rows of output for a 12-row screen, with no line breaks.
    let text: String = ('a'..='z').cycle().take(40 * 20 - 5).collect();
    let mut session = session(GridMode::ScreenOnly, &[text.as_bytes()]);
    let view = view(&mut session);
    let want = reference(text.as_bytes());
    assert_eq!(view.emulator.term.history_size(), 8);
    assert_eq!(cells(&view.emulator, -8), cells(&want.emulator, -8));
}

/// A long-running full-screen program draws its frame once and then updates
/// parts of it. The frame leaves the ring; the screen must still be right.
#[test]
fn the_screen_is_right_after_the_ring_wraps() {
    let mut stream = b"shell\r\n\x1b[?1049h\x1b[2J\x1b[H\x1b[7mheader drawn once\x1b[0m".to_vec();
    let mut i = 0;
    while stream.len() < RING_CAPACITY + 100_000 {
        stream.extend(format!("\x1b[5;3H\x1b[3{}mtick {i}\x1b[K", i % 8).bytes());
        i += 1;
    }
    let mut session = session(GridMode::ScreenOnly, &[&stream]);
    let mut view = view(&mut session);
    let mut want = reference(&stream);
    assert_same("in program", &mut view, &mut want);
    assert_eq!(view.emulator.term.history_size(), 0);

    // Leaving the program brings the shell's screen back.
    view.advance(b"\x1b[?1049l");
    want.advance(b"\x1b[?1049l");
    assert_same("back in shell", &mut view, &mut want);
    let screen = Screen::of(&view.emulator);
    assert_eq!(screen.text()[0], "shell");
}

#[test]
fn growing_the_window_loses_no_scrollback() {
    let mut lines = String::new();
    for i in 0..100 {
        let _ = write!(lines, "line {i}\r\n");
    }
    for rows in [5, 20, 30] {
        let mut session = session(GridMode::ScreenOnly, &[lines.as_bytes()]);
        session.resize(TermSize::new(40, rows));
        let view = view(&mut session);
        let grid = view.emulator.term.grid();
        let text: Vec<String> = (-(grid.history_size() as i32)..i32::from(rows))
            .map(|line| {
                grid[Line(line)]
                    .into_iter()
                    .map(|c| c.c)
                    .collect::<String>()
            })
            .map(|line| line.trim_end().to_owned())
            .filter(|line| !line.is_empty())
            .collect();
        let want: Vec<String> = (0..100).map(|i| format!("line {i}")).collect();
        assert_eq!(text, want, "resized to {rows} rows");
    }
}

/// Queries of every kind the plan names, plus clipboard reads and writes.
const QUERIES: &str = "\x1b[c\x1b[>c\x1b[=c\x1bZ\x1b[5n\x1b[6n\x1b[?6n\x1b[?2026$p\x1b[4$p\
    \x1bP$qm\x1b\\\x1b]10;?\x07\x1b]11;?\x1b\\\x1b]12;?\x07\x1b]4;1;?\x07\
    \x1b]52;c;?\x07\x1b]52;c;c2VjcmV0\x07\x1b[14t\x1b[18t\x1b[21t\x1b[>q\x1b[?u";

/// Stands in for the pseudo-terminal's input side.
#[derive(Default)]
struct MockPty(Vec<u8>);

impl MockPty {
    fn run(&mut self, session: &mut Session, output: &[u8]) {
        let (answer, _) = session.output(output);
        self.0.write_all(&answer).expect("writing to memory");
    }
}

#[test]
fn terminal_replay_no_input() {
    for mode in [GridMode::ScreenOnly, GridMode::Alacritty2000] {
        let mut session = Session::new(SIZE, mode);
        let mut pty = MockPty::default();
        let mut recorded = String::new();
        for i in 0..50 {
            let _ = write!(recorded, "prompt {i}\r\n{QUERIES}");
        }
        pty.run(&mut session, recorded.as_bytes());
        // The live grid answers, so the recording does contain queries.
        let answered = pty.0.len();
        assert!(answered > 50 * 60, "only {answered} bytes answered");

        for _ in 0..3 {
            let snapshot = session.capture().build();
            assert_no_queries(&snapshot.vt);

            // A view that answers queries finds none to answer.
            let mut view = Grid::new(SIZE, ATTACH_HISTORY);
            assert_eq!(view.advance(&snapshot.vt), b"", "snapshot asked something");

            // An answer held back by attaching would go out with the next one.
            pty.run(&mut session, b".");
            assert_eq!(pty.0.len(), answered, "attaching typed into the program");
        }
    }
}

#[test]
fn terminal_replay_no_input_mid_query() {
    // Snapshots taken inside a query or clipboard request stay harmless.
    let mut session = Session::new(SIZE, GridMode::ScreenOnly);
    for byte in QUERIES.bytes() {
        session.output(&[byte]);
        assert_no_queries(&session.capture().build().vt);
    }
}

/// Fails on any sequence that asks the receiver something, or touches the
/// clipboard, the window or the title.
#[track_caller]
fn assert_no_queries(vt: &[u8]) {
    let text = String::from_utf8_lossy(vt);
    for sequence in text.split('\x1b').skip(1) {
        let mut chars = sequence.chars();
        let kind = chars.next();
        let body: String = chars.collect();
        let bad = match kind {
            Some('[') => {
                let end = body.find(|c: char| ('@'..='~').contains(&c));
                end.is_some_and(|at| {
                    let (params, last) = (&body[..at], body.as_bytes()[at]);
                    matches!(last, b'c' | b'n' | b't' | b'p' | b'u' | b'x')
                        || (last == b'q' && !params.ends_with(' '))
                })
            }
            Some(']') => {
                let allowed = ["8;", "4;", "10;rgb", "11;rgb", "12;rgb", "9999;"];
                body.contains('?') || !allowed.iter().any(|start| body.starts_with(start))
            }
            Some('P' | 'Z') => true,
            _ => false,
        };
        assert!(!bad, "snapshot contains ESC {sequence:?}");
    }
}

/// Reads of terminal output are 1 KiB at most, so characters do get split.
#[test]
fn characters_split_between_reads_are_kept() {
    let text = "\u{e9}a\u{e9}b\u{4f60}c\u{1f680}d\u{301}e";
    for size in 1..text.len() {
        let chunks: Vec<&[u8]> = text.as_bytes().chunks(size).collect();
        let screen = session(GridMode::ScreenOnly, &chunks).screen();
        assert_eq!(screen.expect("live grid").text()[0], text, "{size}");
    }
}

#[test]
fn clipboard_requests_are_dropped() {
    let mut session = Session::new(SIZE, GridMode::ScreenOnly);
    let (answer, _) = session.output(b"\x1b]52;c;?\x07\x1b]52;c;c2VjcmV0\x07");
    assert_eq!(answer, b"");
}

/// `set_only_never_reported`, `window_state_off`.
#[test]
fn a_title_is_kept_and_never_sent_back() {
    let mut session = Session::new(SIZE, GridMode::ScreenOnly);
    let mut after = |output: &[u8]| {
        let (answer, _) = session.output(output);
        assert_eq!(answer, b"", "{output:?}");
        session.new_title()
    };
    let title = |text: &str| Some(Some(text.to_owned()));
    assert_eq!(after(b"no title"), None);
    assert_eq!(after(b"\x1b]0;both\x07"), title("both"));
    assert_eq!(after(b"only told once"), None);
    assert_eq!(after(b"\x1b]2;fir"), None);
    assert_eq!(
        after(b"st\x1b\\\x1b]2;last; of two\x07"),
        title("last; of two")
    );
    // The name of the icon, the folder, and questions for the title.
    let others = b"\x1b]1;icon\x07\x1b]7;file://a/b\x07\x1b[20t\x1b[21t\x1b]0?\x07";
    assert_eq!(after(others), None);
    // Put aside and taken back.
    assert_eq!(after(b"\x1b[22;0t\x1b]2;for now\x07"), title("for now"));
    assert_eq!(after(b"\x1b[23;0t"), title("last; of two"));
    let long = format!("\x1b]2;{}\x07", "\u{e9}".repeat(10_000));
    let kept = after(long.as_bytes()).flatten().expect("a title");
    assert_eq!(kept, "\u{e9}".repeat(1_024));
}

#[test]
fn answers_keep_the_order_of_the_questions() {
    // Programs send a question with an optional answer followed by one every
    // terminal answers, and stop waiting when the second answer arrives.
    let mut session = Session::new(SIZE, GridMode::ScreenOnly);
    let (answer, _) = session.output(b"\x1b]11;#102030\x07\x1b]11;?\x07\x1b[6n\x1b[c");
    assert_eq!(answer, b"\x1b]11;rgb:1010/2020/3030\x07\x1b[1;1R\x1b[?6c");
}

/// A link address may contain C1 controls. Some views treat those as the end
/// of the string and the start of a new sequence.
#[test]
fn links_cannot_smuggle_sequences_into_a_snapshot() {
    let stream = "\x1b]8;;https://a.example/\u{9c}\u{9b}6n\x1b\\bad\x1b]8;;\x1b\\";
    let mut session = session(GridMode::ScreenOnly, &[stream.as_bytes()]);
    let vt = String::from_utf8(session.capture().build().vt).expect("UTF-8");
    assert!(vt.contains("bad"));
    assert!(!vt.contains(|c: char| ('\u{80}'..='\u{9f}').contains(&c)));
}
