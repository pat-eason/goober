//! Turning a terminal into a byte stream that redraws it.
//!
//! A snapshot starts with a full reset, then prints the scrollback and the
//! screen, then restores cursor, colours and modes. Everything written comes
//! from the small set of sequences in this file. Program output is never
//! copied through, except an escape sequence that was cut in half at the
//! moment of the snapshot (see [`unfinished_tail`]).
//!
//! Not restored: the last printed character (for `REP`), window titles, and
//! the marker on a cell left blank because a wide character did not fit.

use std::fmt::Write;
use std::ops::Range;

use alacritty_terminal::event::EventListener;
use alacritty_terminal::grid::{Charsets, Cursor, Dimensions, Grid, Row};
use alacritty_terminal::index::{Column, Line};
use alacritty_terminal::term::cell::{Cell, Flags};
use alacritty_terminal::term::{Term, TermMode};
use alacritty_terminal::vte::ansi::{
    CharsetIndex, Color, CursorShape, NamedColor, Rgb, StandardCharset,
};

use crate::screen::{Emulator, Replay, TermSize, partial_utf8, visible_char};

/// Bytes that, written to any terminal emulator of the same size, show what
/// the terminal showed at one moment.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Snapshot {
    /// The sequences to write. They contain no queries and no clipboard or
    /// window requests.
    pub vt: Vec<u8>,
    pub size: TermSize,
    /// Position in the terminal's output stream this snapshot reflects.
    pub offset: u64,
}

/// Everything needed to build a [`Snapshot`], copied out of a terminal so the
/// slow part can run without holding up its output.
pub(crate) struct Capture {
    pub size: TermSize,
    pub offset: u64,
    pub history: usize,
    /// Retained raw output, oldest first, and whether older output is gone.
    pub raw: Vec<u8>,
    pub raw_truncated: bool,
    /// The live screen, when the terminal has a live grid.
    pub live: Option<LiveScreen>,
}

pub(crate) struct LiveScreen {
    /// History lines, only when the live grid keeps them itself.
    history: Option<Painter>,
    screen: ScreenParts,
    anchor: Vec<String>,
    is_alt: bool,
}

impl LiveScreen {
    pub fn of<L: EventListener>(emulator: &mut Emulator<L>, keeps_history: bool) -> Self {
        let history = keeps_history.then(|| {
            emulator.with_primary(|e| {
                let grid = e.term.grid();
                let mut painter = Painter::default();
                painter.lines(grid, -(grid.history_size() as i32)..0);
                painter
            })
        });
        Self {
            history,
            anchor: emulator.with_primary(|e| anchor(e.term.grid(), 0)),
            is_alt: emulator.is_alt(),
            screen: ScreenParts::of(emulator),
        }
    }
}

impl Capture {
    pub fn build(self) -> Snapshot {
        let Self { size, offset, .. } = self;
        let tail = unfinished_tail(&self.raw);
        let mut out = b"\x1bc".to_vec();
        match self.live {
            Some(LiveScreen {
                history: Some(history),
                screen,
                ..
            }) => screen.finish(history, &mut out),
            live => {
                let mut replay = Replay::new(size, self.history);
                replay.advance(replayable(&self.raw, self.raw_truncated));
                let (history, screen) = match live {
                    Some(live) => (rebuilt_history(&mut replay, &live), live.screen),
                    None => (
                        replay.with_primary(|e| {
                            let grid = e.term.grid();
                            let mut painter = Painter::default();
                            painter.lines(grid, -(grid.history_size() as i32)..0);
                            painter
                        }),
                        ScreenParts::of(&mut replay),
                    ),
                };
                screen.finish(history, &mut out);
            }
        }
        out.extend(tail);
        Snapshot {
            vt: out,
            size,
            offset,
        }
    }
}

/// The scrollback above the live screen, from replayed output.
fn rebuilt_history(replay: &mut Replay, live: &LiveScreen) -> Painter {
    let mut painter = Painter::default();
    if live.is_alt && !replay.is_alt() {
        // The ring starts after the program entered the alternate screen, so
        // everything in it was drawn there. None of it is scrollback.
        return painter;
    }
    replay.with_primary(|e| {
        let grid = e.term.grid();
        let top = -(grid.history_size() as i32);
        painter.lines(grid, top..screen_start(grid, &live.anchor));
    });
    painter
}

/// Number of rows compared to line replayed output up with the live screen.
const ANCHOR_ROWS: i32 = 3;

fn anchor(grid: &Grid<Cell>, first: i32) -> Vec<String> {
    (first..first + ANCHOR_ROWS)
        .filter(|line| *line < grid.screen_lines() as i32)
        .map(|line| {
            let row: String = grid[Line(line)].into_iter().map(visible_char).collect();
            row.trim_end().to_owned()
        })
        .collect()
}

/// The replayed line at which the live screen starts.
///
/// Normally line 0. After a resize the two can be apart by the rows gained or
/// lost, because the live grid had no history to pull them from; without this
/// those rows would be missing from, or repeated in, the scrollback.
fn screen_start(grid: &Grid<Cell>, live: &[String]) -> i32 {
    if live.iter().all(String::is_empty) {
        return 0;
    }
    let rows = grid.screen_lines() as i32;
    let oldest = -(grid.history_size() as i32);
    (0..=rows)
        .flat_map(|distance| [-distance, distance])
        .filter(|line| *line >= oldest && *line < rows)
        .find(|line| anchor(grid, *line) == live)
        .unwrap_or(0)
}

/// The part of the ring that can be parsed on its own. When the beginning has
/// been overwritten the ring may start inside a line or an escape sequence.
fn replayable(raw: &[u8], truncated: bool) -> &[u8] {
    if !truncated {
        return raw;
    }
    let newline = raw.iter().position(|b| *b == b'\n').map(|at| at + 1);
    let start = newline.or_else(|| raw.iter().position(|b| *b == 0x1b));
    &raw[start.unwrap_or(0)..]
}

/// The escape sequence or character that output stopped in the middle of.
///
/// Live output continues from here, so without it the rest of the sequence
/// would be printed as text. Strings (titles, clipboard, colours) are replaced
/// by an inert string of the same kind: the rest is swallowed and whatever it
/// asked for does not happen in the view.
fn unfinished_tail(raw: &[u8]) -> Vec<u8> {
    if let Some(at) = raw.iter().rposition(|b| *b == 0x1b) {
        let body = &raw[at + 1..];
        let ended_by = |test: fn(u8) -> bool| body[1..].iter().any(|b| test(*b));
        let aborts = |b: u8| matches!(b, 0x18 | 0x1a);
        let finished = match body.first() {
            None => false,
            Some(b']') if ended_by(|b| matches!(b, 0x07 | 0x18 | 0x1a)) => true,
            Some(b']') => return b"\x1b]9999;".to_vec(),
            Some(b'P' | b'X' | b'^' | b'_') if body.iter().any(|b| aborts(*b)) => true,
            Some(b'P' | b'X' | b'^' | b'_') => return b"\x1b_".to_vec(),
            Some(b'[') => ended_by(|b| matches!(b, 0x40..=0x7e | 0x18 | 0x1a)),
            Some(0x20..=0x2f) => ended_by(|b| matches!(b, 0x30..=0x7e | 0x18 | 0x1a)),
            Some(_) => true,
        };
        if !finished {
            // Controls inside a sequence have already taken effect.
            let mut tail = vec![0x1b];
            tail.extend(body.iter().filter(|b| **b >= 0x20));
            return tail;
        }
    }
    partial_utf8(raw).to_vec()
}

/// The visible state of a terminal, already serialized.
struct ScreenParts {
    /// Rows of the primary screen. Painted after the history, because a
    /// wrapped line may span the two.
    primary: Vec<Row<Cell>>,
    /// Everything after the primary rows.
    rest: String,
}

impl ScreenParts {
    fn of<L: EventListener>(emulator: &mut Emulator<L>) -> Self {
        let mut rest = Painter::default();
        let primary = emulator.with_primary(|e| {
            let grid = e.term.grid();
            (0..grid.screen_lines() as i32)
                .map(|line| grid[Line(line)].clone())
                .collect()
        });

        if emulator.is_alt() {
            // Entering the alternate screen saves this cursor for the return.
            emulator.with_primary(|e| {
                let grid = e.term.grid();
                rest.place_cursor(grid, &grid.cursor, 0);
                rest.pen(&grid.cursor.template);
                rest.charsets(&grid.cursor.charsets);
            });
            rest.out.push_str("\x1b[?1049h");
            rest.reset_pen();
            rest.charsets(&Charsets::default());
            rest.out.push_str("\x1b[H\x1b[2J");
            let grid = emulator.term.grid();
            rest.lines(grid, 0..grid.screen_lines() as i32);
        }
        rest.state(emulator);
        Self {
            primary,
            rest: rest.out,
        }
    }

    fn finish(self, mut history: Painter, out: &mut Vec<u8>) {
        for row in &self.primary {
            history.row(row);
        }
        history.reset_pen();
        out.extend_from_slice(history.out.as_bytes());
        out.extend_from_slice(self.rest.as_bytes());
    }
}

/// Writes rows and state while tracking what the receiving terminal has set.
#[derive(Default)]
struct Painter {
    out: String,
    pen: Cell,
    charsets: Charsets,
    /// The previous row, if any, ran on into the next one.
    previous: Option<bool>,
}

impl Painter {
    fn lines(&mut self, grid: &Grid<Cell>, lines: Range<i32>) {
        for line in lines {
            self.row(&grid[Line(line)]);
        }
    }

    fn row(&mut self, row: &Row<Cell>) {
        let cols = row.len();
        let runs_on = row[Column(cols - 1)].flags.contains(Flags::WRAPLINE);
        let continues = self.previous == Some(true);
        if self.previous == Some(false) {
            // With a background colour set, scrolling would fill the new row.
            self.reset_pen();
            self.out.push_str("\r\n");
        }

        let used = row.into_iter().rposition(|cell| !is_blank(cell));
        let mut end = if runs_on {
            cols
        } else {
            used.map_or(0, |last| last + 1)
        };
        if continues {
            // The receiver wraps only once something is printed here.
            end = end.max(1);
        }

        let mut col = 0;
        while col < end {
            let cell = &row[Column(col)];
            let next = row.into_iter().nth(col + 1);
            col += self.cell(cell, next.is_some_and(is_spacer));
        }

        if continues && end < cols && self.row_fill_is_coloured(row) {
            self.reset_pen();
            self.out.push_str("\x1b[K");
        }
        self.previous = Some(runs_on);
    }

    /// Wrapping with a background colour set may have filled the row with it.
    fn row_fill_is_coloured(&self, row: &Row<Cell>) -> bool {
        row[Column(0)].bg != Cell::default().bg
    }

    /// Print one cell and return the number of columns it took.
    fn cell(&mut self, cell: &Cell, spacer_follows: bool) -> usize {
        self.pen(cell);
        let wide = cell.flags.contains(Flags::WIDE_CHAR);
        if wide && !spacer_follows {
            // Its second half was overwritten. Like other terminals, show
            // neither half.
            self.out.push(' ');
            return 1;
        }
        self.out.push(visible_char(cell));
        self.out.extend(cell.zerowidth().into_iter().flatten());
        if wide { 2 } else { 1 }
    }

    fn reset_pen(&mut self) {
        self.pen(&Cell::default());
    }

    /// Select the colours and attributes of `cell`.
    fn pen(&mut self, cell: &Cell) {
        let same = cell.fg == self.pen.fg
            && cell.bg == self.pen.bg
            && cell.flags & PEN_FLAGS == self.pen.flags & PEN_FLAGS
            && cell.underline_color() == self.pen.underline_color();
        if !same {
            self.out.push_str("\x1b[0");
            for (flag, code) in SGR_FLAGS {
                if cell.flags.contains(flag) {
                    self.out.push(';');
                    self.out.push_str(code);
                }
            }
            self.color(cell.fg, 30);
            self.color(cell.bg, 40);
            if let Some(color) = cell.underline_color() {
                self.color(color, 50);
            }
            self.out.push('m');
        }

        let link = cell.hyperlink().filter(|link| {
            let safe = |text: &str| !text.chars().any(char::is_control);
            safe(link.uri()) && safe(link.id())
        });
        if link != self.pen.hyperlink() {
            match &link {
                Some(link) => {
                    let _ = write!(self.out, "\x1b]8;id={};{}\x1b\\", link.id(), link.uri());
                }
                None => self.out.push_str("\x1b]8;;\x1b\\"),
            }
        }

        self.pen = Cell {
            fg: cell.fg,
            bg: cell.bg,
            flags: cell.flags & PEN_FLAGS,
            ..Cell::default()
        };
        self.pen.set_underline_color(cell.underline_color());
        self.pen.set_hyperlink(link);
    }

    /// Append an SGR colour. `base` is 30, 40 or 50 (underline).
    fn color(&mut self, color: Color, base: usize) {
        let _ = match color {
            Color::Named(named) => match named as usize {
                index @ 0..=7 => write!(self.out, ";{}", base + index),
                index @ 8..=15 => write!(self.out, ";{}", base + 60 + index - 8),
                _ => Ok(()),
            },
            Color::Indexed(index) => write!(self.out, ";{};5;{index}", base + 8),
            Color::Spec(Rgb { r, g, b }) => write!(self.out, ";{};2;{r};{g};{b}", base + 8),
        };
    }

    fn charsets(&mut self, wanted: &Charsets) {
        for (slot, name) in [
            (CharsetIndex::G0, '('),
            (CharsetIndex::G1, ')'),
            (CharsetIndex::G2, '*'),
            (CharsetIndex::G3, '+'),
        ] {
            if wanted[slot] != self.charsets[slot] {
                let set = match wanted[slot] {
                    StandardCharset::Ascii => 'B',
                    StandardCharset::SpecialCharacterAndLineDrawing => '0',
                };
                let _ = write!(self.out, "\x1b{name}{set}");
            }
        }
        self.charsets = *wanted;
    }

    /// Move to `cursor`. `top` is the first row cursor addressing counts from.
    fn place_cursor(&mut self, grid: &Grid<Cell>, cursor: &Cursor<Cell>, top: usize) {
        let row = (cursor.point.line.0 as usize).saturating_sub(top) + 1;
        let col = cursor.point.column.0;
        if !cursor.input_needs_wrap {
            let _ = write!(self.out, "\x1b[{row};{}H", col + 1);
            return;
        }
        // The cursor waits past the last column, and printing that column
        // again is the only way to get there.
        let cells = &grid[cursor.point.line];
        let wide = col > 0
            && is_spacer(&cells[Column(col)])
            && cells[Column(col - 1)].flags.contains(Flags::WIDE_CHAR);
        let col = col - usize::from(wide);
        let _ = write!(self.out, "\x1b[{row};{}H", col + 1);
        self.charsets(&Charsets::default());
        self.cell(&cells[Column(col)], wide);
    }

    /// Everything that is not cell content. Leaves the cursor in place.
    fn state<L: EventListener>(&mut self, emulator: &mut Emulator<L>) {
        self.palette(&emulator.term);
        self.tab_stops(emulator);

        let saved = &emulator.term.grid().saved_cursor;
        if *saved != Cursor::default() {
            self.place_cursor(emulator.term.grid(), saved, 0);
            self.pen(&saved.template);
            self.charsets(&saved.charsets);
            self.out.push_str("\x1b7");
            self.reset_pen();
            self.charsets(&Charsets::default());
        }

        let (top, bottom) = emulator.scroll_region();
        let shifted_out = emulator.is_shifted_out();
        let grid = emulator.term.grid();
        let mode = *emulator.term.mode();
        if (top, bottom) != (0, grid.screen_lines() - 1) {
            let _ = write!(self.out, "\x1b[{};{}r", top + 1, bottom + 1);
        }
        let origin = mode.contains(TermMode::ORIGIN);
        if origin {
            self.out.push_str("\x1b[?6h");
        }
        let mut cursor = grid.cursor.clone();
        let row = cursor.point.line.0 as usize;
        if origin && !(top..=bottom).contains(&row) {
            // Restoring a saved cursor can leave it outside the region, where
            // addressing cannot reach. Go to the nearest row and print nothing.
            cursor.input_needs_wrap = false;
        }
        self.place_cursor(grid, &cursor, if origin { top } else { 0 });
        self.pen(&grid.cursor.template);
        self.charsets(&grid.cursor.charsets);
        if shifted_out {
            self.out.push('\x0e');
        }

        for (flag, default, sequence) in MODES {
            if mode.contains(flag) != default {
                self.out.push_str(sequence);
            }
        }
        let style = emulator.term.cursor_style();
        let shape = match style.shape {
            CursorShape::Block => 1,
            CursorShape::Underline => 3,
            CursorShape::Beam => 5,
            CursorShape::HollowBlock | CursorShape::Hidden => 0,
        };
        if shape > 0 {
            let _ = write!(self.out, "\x1b[{} q", shape + usize::from(!style.blinking));
        }
    }

    fn palette<L>(&mut self, term: &Term<L>) {
        let named = [
            (NamedColor::Foreground, "10"),
            (NamedColor::Background, "11"),
            (NamedColor::Cursor, "12"),
        ];
        let indexed = (0..256).map(|index| (index, format!("4;{index}")));
        let named = named.map(|(color, code)| (color as usize, code.to_owned()));
        for (index, code) in indexed.chain(named) {
            if let Some(Rgb { r, g, b }) = term.colors()[index] {
                let _ = write!(self.out, "\x1b]{code};rgb:{r:02x}/{g:02x}/{b:02x}\x1b\\");
            }
        }
    }

    fn tab_stops<L: EventListener>(&mut self, emulator: &mut Emulator<L>) {
        let stops = emulator.tab_stops();
        let last = emulator.term.columns() - 1;
        if !stops.iter().copied().eq((8..last).step_by(8)) {
            self.out.push_str("\x1b[3g");
            for col in stops {
                let _ = write!(self.out, "\x1b[{}G\x1bH", col + 1);
            }
        }
    }
}

/// True for the second half of a wide character.
fn is_spacer(cell: &Cell) -> bool {
    cell.flags.contains(Flags::WIDE_CHAR_SPACER)
}

fn is_blank(cell: &Cell) -> bool {
    visible_char(cell) == ' '
        && cell.fg == Color::Named(NamedColor::Foreground)
        && cell.bg == Color::Named(NamedColor::Background)
        && !cell.flags.intersects(PEN_FLAGS)
        && cell.extra.is_none()
}

/// Flags that SGR controls, as opposed to layout markers.
const PEN_FLAGS: Flags = Flags::INVERSE
    .union(Flags::BOLD)
    .union(Flags::ITALIC)
    .union(Flags::DIM)
    .union(Flags::HIDDEN)
    .union(Flags::STRIKEOUT)
    .union(Flags::ALL_UNDERLINES);

const SGR_FLAGS: [(Flags, &str); 11] = [
    (Flags::BOLD, "1"),
    (Flags::DIM, "2"),
    (Flags::ITALIC, "3"),
    (Flags::UNDERLINE, "4"),
    (Flags::DOUBLE_UNDERLINE, "4:2"),
    (Flags::UNDERCURL, "4:3"),
    (Flags::DOTTED_UNDERLINE, "4:4"),
    (Flags::DASHED_UNDERLINE, "4:5"),
    (Flags::INVERSE, "7"),
    (Flags::HIDDEN, "8"),
    (Flags::STRIKEOUT, "9"),
];

/// Modes: flag, state after a reset, and the sequence that flips it.
const MODES: [(TermMode, bool, &str); 15] = [
    (TermMode::SHOW_CURSOR, true, "\x1b[?25l"),
    (TermMode::APP_CURSOR, false, "\x1b[?1h"),
    (TermMode::APP_KEYPAD, false, "\x1b="),
    (TermMode::LINE_WRAP, true, "\x1b[?7l"),
    (TermMode::LINE_FEED_NEW_LINE, false, "\x1b[20h"),
    (TermMode::INSERT, false, "\x1b[4h"),
    (TermMode::MOUSE_REPORT_CLICK, false, "\x1b[?1000h"),
    (TermMode::MOUSE_DRAG, false, "\x1b[?1002h"),
    (TermMode::MOUSE_MOTION, false, "\x1b[?1003h"),
    (TermMode::FOCUS_IN_OUT, false, "\x1b[?1004h"),
    (TermMode::UTF8_MOUSE, false, "\x1b[?1005h"),
    (TermMode::SGR_MOUSE, false, "\x1b[?1006h"),
    (TermMode::ALTERNATE_SCROLL, true, "\x1b[?1007l"),
    (TermMode::URGENCY_HINTS, true, "\x1b[?1042l"),
    (TermMode::BRACKETED_PASTE, false, "\x1b[?2004h"),
];
