//! The headless terminal grid.
//!
//! [`Grid`] wraps one `alacritty_terminal` instance and is the only place in
//! Goober that answers terminal queries. [`Replay`] is the same emulator with
//! nowhere to send an answer; snapshots are built with it, so replayed output
//! cannot reach a program's input.

use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

use alacritty_terminal::event::{Event, EventListener, VoidListener};
use alacritty_terminal::grid::{Cursor, Dimensions};
use alacritty_terminal::index::{Column, Line};
use alacritty_terminal::term::cell::{Cell, Flags};
use alacritty_terminal::term::{Config, Osc52, Term, TermMode};
use alacritty_terminal::vte::ansi::{
    CharsetIndex, CursorShape, CursorStyle, Handler, NamedPrivateMode, PrivateMode, Processor, Rgb,
    StandardCharset, Timeout,
};

use crate::palette;

/// Terminal dimensions in character cells.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TermSize {
    pub cols: u16,
    pub rows: u16,
}

impl TermSize {
    pub fn new(cols: u16, rows: u16) -> Self {
        Self { cols, rows }
    }

    /// The emulator needs two columns to hold a wide character.
    pub(crate) fn is_valid(self) -> bool {
        self.cols >= 2 && self.rows >= 1
    }
}

impl Dimensions for TermSize {
    fn total_lines(&self) -> usize {
        self.screen_lines()
    }

    fn screen_lines(&self) -> usize {
        self.rows.into()
    }

    fn columns(&self) -> usize {
        self.cols.into()
    }
}

/// The emulator state shared by the live grid and the replay grid.
pub(crate) struct Emulator<L: EventListener> {
    pub term: Term<L>,
    parser: Processor<NoSync>,
    /// The start of a character whose remaining bytes have not arrived.
    partial: Vec<u8>,
}

/// Synchronized updates exist so that a renderer never paints half a frame.
/// Nothing paints from these grids, and buffering would leave the grid behind
/// the output stream, so updates apply at once.
#[derive(Default)]
struct NoSync;

impl Timeout for NoSync {
    fn set_timeout(&mut self, _: Duration) {}
    fn clear_timeout(&mut self) {}
    fn pending_timeout(&self) -> bool {
        false
    }
}

impl<L: EventListener> Emulator<L> {
    fn with_listener(size: TermSize, history: usize, listener: L) -> Self {
        let config = Config {
            scrolling_history: history,
            osc52: Osc52::Disabled,
            default_cursor_style: UNSET_CURSOR,
            ..Config::default()
        };
        Self {
            term: Term::new(config, &size, listener),
            parser: Processor::new(),
            partial: Vec::new(),
        }
    }

    /// Characters are never split between calls to the parser: vte 0.15.0
    /// loses the character after a split one in text such as "\u{e9}a\u{e9}".
    pub fn advance(&mut self, bytes: &[u8]) {
        let joined;
        let mut bytes = bytes;
        if !self.partial.is_empty() {
            self.partial.extend_from_slice(bytes);
            joined = std::mem::take(&mut self.partial);
            bytes = &joined;
        }
        let (whole, partial) = bytes.split_at(bytes.len() - partial_utf8(bytes).len());
        self.parser.advance(&mut self.term, whole);
        self.partial = partial.to_vec();
    }

    pub fn is_alt(&self) -> bool {
        self.term.mode().contains(TermMode::ALT_SCREEN)
    }

    /// Run `f` with the primary screen active, then put everything back.
    ///
    /// The emulator exposes only the active screen, and entering the
    /// alternate screen clears it, so its contents are set aside meanwhile.
    pub fn with_primary<R>(&mut self, f: impl FnOnce(&mut Self) -> R) -> R {
        if !self.is_alt() {
            return f(self);
        }
        let alt = self.term.grid().clone();
        self.term.swap_alt();
        let result = f(self);
        self.term.swap_alt();
        *self.term.grid_mut() = alt;
        result
    }

    /// Give back memory a resize leaves in the active grid. Adding even one
    /// row makes the emulator allocate 1,000 spare ones (about 3 MB at 120
    /// columns) and keep them, and adding a column doubles the space per row.
    fn release_spare_rows(&mut self) {
        let grid = self.term.grid_mut();
        grid.truncate();
        // A copy has no spare capacity.
        let exact = grid.clone();
        *grid = exact;
    }

    /// The scroll region as inclusive, zero-based rows.
    ///
    /// Not exposed by the emulator, so it is read off where the cursor can go
    /// in origin mode.
    pub fn scroll_region(&mut self) -> (usize, usize) {
        let origin = PrivateMode::Named(NamedPrivateMode::Origin);
        let was_set = self.term.mode().contains(TermMode::ORIGIN);
        self.probe(|term| {
            term.set_private_mode(origin);
            let top = term.grid().cursor.point.line;
            term.goto(i32::from(u16::MAX), 0);
            let bottom = term.grid().cursor.point.line;
            if !was_set {
                term.unset_private_mode(origin);
            }
            (top.0 as usize, bottom.0 as usize)
        })
    }

    /// Tab stops, excluding the first and last columns, which always stop.
    pub fn tab_stops(&mut self) -> Vec<usize> {
        let last = self.term.columns() - 1;
        self.probe(|term| {
            term.carriage_return();
            let mut stops = Vec::new();
            loop {
                term.move_forward_tabs(1);
                let col = term.grid().cursor.point.column.0;
                if col >= last {
                    return stops;
                }
                stops.push(col);
            }
        })
    }

    /// True when G1 (shift out) is selected rather than G0.
    pub fn is_shifted_out(&mut self) -> bool {
        let first_row = self.term.grid()[Line(0)].clone();
        let shifted = self.probe(|term| {
            let grid = term.grid_mut();
            grid[Line(0)][Column(0)] = Cell::default();
            let cursor = &mut grid.cursor;
            cursor.input_needs_wrap = false;
            cursor.point = Default::default();
            cursor.charsets[CharsetIndex::G0] = StandardCharset::Ascii;
            cursor.charsets[CharsetIndex::G1] = StandardCharset::SpecialCharacterAndLineDrawing;
            term.input('q');
            term.grid()[Line(0)][Column(0)].c != 'q'
        });
        self.term.grid_mut()[Line(0)] = first_row;
        shifted
    }

    /// Run `f`, which may move the cursor, and restore the cursor afterwards.
    fn probe<R>(&mut self, f: impl FnOnce(&mut Term<L>) -> R) -> R {
        let cursor: Cursor<Cell> = self.term.grid().cursor.clone();
        let result = f(&mut self.term);
        self.term.grid_mut().cursor = cursor;
        result
    }
}

/// The unfinished character at the end of `bytes`, if there is one.
pub(crate) fn partial_utf8(bytes: &[u8]) -> &[u8] {
    let last = &bytes[bytes.len().saturating_sub(3)..];
    (0..last.len())
        .map(|at| &last[at..])
        .find(|tail| {
            std::str::from_utf8(tail)
                .is_err_and(|err| err.valid_up_to() == 0 && err.error_len().is_none())
        })
        .unwrap_or_default()
}

/// Stands for "the program never chose a cursor style". Programs cannot
/// select a hollow block, so it is unambiguous.
const UNSET_CURSOR: CursorStyle = CursorStyle {
    shape: CursorShape::HollowBlock,
    blinking: false,
};

/// An emulator that cannot answer anything.
pub(crate) type Replay = Emulator<VoidListener>;

impl Replay {
    pub fn new(size: TermSize, history: usize) -> Self {
        Self::with_listener(size, history, VoidListener)
    }
}

/// The live grid of one terminal.
pub(crate) struct Grid {
    pub emulator: Emulator<ReplyQueue>,
    replies: ReplyQueue,
    /// The title that the program has asked for, when it is not known outside yet.
    title: Option<Title>,
}

/// None when the program has taken it back.
pub(crate) type Title = Option<String>;

/// Bytes of a title that are kept. A program can send a longer one.
const TITLE_BYTES: usize = 2_048;

impl Grid {
    pub fn new(size: TermSize, history: usize) -> Self {
        let replies = ReplyQueue::default();
        Self {
            emulator: Emulator::with_listener(size, history, replies.clone()),
            replies,
            title: None,
        }
    }

    /// Apply program output and return the bytes to send back to the program,
    /// which is empty unless the output contained a query.
    pub fn advance(&mut self, bytes: &[u8]) -> Vec<u8> {
        self.emulator.advance(bytes);
        let mut answer = Vec::new();
        for reply in self.replies.take() {
            match reply {
                Reply::Text(text) => answer.extend_from_slice(text.as_bytes()),
                Reply::Color(index, format) => {
                    let set = self.emulator.term.colors()[index];
                    let rgb = set.unwrap_or_else(|| palette::default_color(index));
                    answer.extend_from_slice(format(rgb).as_bytes());
                }
                Reply::Title(title) => self.title = Some(title),
            }
        }
        answer
    }

    /// The title, if the program has set it since the last time.
    pub fn new_title(&mut self) -> Option<Title> {
        self.title.take()
    }

    pub fn resize(&mut self, size: TermSize) {
        self.emulator.term.resize(size);
        self.emulator.release_spare_rows();
        if self.emulator.is_alt() {
            self.emulator.with_primary(Emulator::release_spare_rows);
        } else {
            // Entering the alternate screen overwrites the saved cursor.
            let saved = self.emulator.term.grid().saved_cursor.clone();
            self.emulator.term.swap_alt();
            self.emulator.release_spare_rows();
            self.emulator.term.swap_alt();
            self.emulator.term.grid_mut().saved_cursor = saved;
        }
    }
}

/// Answers the emulator wants sent to the program, and the title of the terminal,
/// which is sent to nobody.
///
/// Everything else it reports is dropped here, clipboard requests included,
/// whatever the emulator's own clipboard setting says.
#[derive(Clone, Default)]
pub(crate) struct ReplyQueue(Arc<Mutex<Vec<Reply>>>);

enum Reply {
    Text(String),
    Color(usize, Arc<dyn Fn(Rgb) -> String + Send + Sync>),
    Title(Title),
}

impl ReplyQueue {
    fn take(&self) -> Vec<Reply> {
        std::mem::take(&mut *self.0.lock().unwrap_or_else(PoisonError::into_inner))
    }
}

impl EventListener for ReplyQueue {
    fn send_event(&self, event: Event) {
        let reply = match event {
            Event::PtyWrite(text) => Reply::Text(text),
            Event::ColorRequest(index, format) => Reply::Color(index, format),
            Event::Title(mut title) => {
                title.truncate(title.floor_char_boundary(TITLE_BYTES));
                title.shrink_to_fit();
                Reply::Title(Some(title))
            }
            Event::ResetTitle => Reply::Title(None),
            _ => return,
        };
        self.0
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .push(reply);
    }
}

/// What one cell shows.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ScreenCell {
    /// The character and any combining marks. A space when blank, empty for
    /// the second half of a wide character.
    pub text: String,
    pub fg: ScreenColor,
    pub bg: ScreenColor,
    pub bold: bool,
    pub dim: bool,
    pub italic: bool,
    pub underline: bool,
    pub inverse: bool,
    pub hidden: bool,
    pub strikeout: bool,
}

/// A cell colour as the program chose it, before any theme is applied.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ScreenColor {
    Default,
    /// Palette index: 0 to 7 normal, 8 to 15 bright, 16 to 255 extended.
    Indexed(u8),
    Rgb(u8, u8, u8),
}

/// The visible screen as data, for text previews and for checking a view
/// against the engine.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Screen {
    pub size: TermSize,
    /// Zero-based cursor row and column.
    pub cursor: (u16, u16),
    /// Rows top to bottom, each with `size.cols` cells.
    pub rows: Vec<Vec<ScreenCell>>,
}

impl Screen {
    /// The text of each row, trailing blanks removed.
    pub fn text(&self) -> Vec<String> {
        self.rows
            .iter()
            .map(|row| {
                let line: String = row.iter().map(|cell| cell.text.as_str()).collect();
                line.trim_end().to_owned()
            })
            .collect()
    }

    pub(crate) fn of<L: EventListener>(emulator: &Emulator<L>) -> Self {
        let term = &emulator.term;
        let point = term.grid().cursor.point;
        Self {
            size: TermSize::new(term.columns() as u16, term.screen_lines() as u16),
            cursor: (point.line.0 as u16, point.column.0 as u16),
            rows: (0..term.screen_lines() as i32)
                .map(|line| term.grid()[Line(line)].into_iter().map(cell).collect())
                .collect(),
        }
    }
}

fn cell(cell: &Cell) -> ScreenCell {
    let mut text = String::new();
    if !cell.flags.contains(Flags::WIDE_CHAR_SPACER) {
        text.push(visible_char(cell));
        text.extend(cell.zerowidth().into_iter().flatten());
    }
    ScreenCell {
        text,
        fg: palette::screen_color(cell.fg),
        bg: palette::screen_color(cell.bg),
        bold: cell.flags.contains(Flags::BOLD),
        dim: cell.flags.contains(Flags::DIM),
        italic: cell.flags.contains(Flags::ITALIC),
        underline: cell.flags.intersects(Flags::ALL_UNDERLINES),
        inverse: cell.flags.contains(Flags::INVERSE),
        hidden: cell.flags.contains(Flags::HIDDEN),
        strikeout: cell.flags.contains(Flags::STRIKEOUT),
    }
}

/// The emulator marks the cell a tab started from; on screen it is a blank.
pub(crate) fn visible_char(cell: &Cell) -> char {
    if cell.c == '\t' { ' ' } else { cell.c }
}
