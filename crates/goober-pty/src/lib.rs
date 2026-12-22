//! Pseudo-terminal hosting.
//!
//! A [`Terminal`] looks after one program on a pseudo-terminal and keeps running
//! whether or not anyone is looking. A view attaches at any time and gets a
//! [`Snapshot`] that redraws the terminal, followed by its live output.
//!
//! This crate starts no programs. The engine has one place for that, with rules
//! about what a program inherits, and passes the running program in as a
//! [`Process`]:
//!
//! ```no_run
//! use std::path::Path;
//!
//! use goober_pty::{GridMode, Process, Pty, PtyError, TermSize, Terminal};
//!
//! fn shell(start: fn(&Path) -> Box<dyn Process>) -> Result<(), PtyError> {
//!     let pty = Pty::open(TermSize::new(120, 40))?;
//!     let program = start(pty.device());
//!     let terminal = Terminal::host(pty, program, GridMode::default())?;
//!     terminal.write_input(b"ls\r")?;
//!     let view = terminal.attach();
//!     // Write view.snapshot.vt to the view, then whatever view.output yields.
//!     # drop(view);
//!     Ok(())
//! }
//! ```
//!
//! # Memory
//!
//! A terminal keeps the visible screen and the last [`RING_CAPACITY`] bytes of
//! raw output, and no scrollback. On attach the raw output is replayed through
//! a temporary grid with [`ATTACH_HISTORY`] lines to rebuild the scrollback,
//! and that grid is thrown away. The visible screen always comes from the live
//! grid, so it is right even when the output that drew it has left the ring.
//! Scrollback is best effort: lines printed before a resize are wrapped to the
//! current width.
//!
//! # One responder
//!
//! Programs ask their terminal questions (device attributes, cursor position,
//! colours) and the answer arrives as input. The live grid is the only thing
//! that answers. Snapshots are built on a grid that has no way to, and contain
//! no query themselves. Live output passed to a view does contain the
//! program's queries, so a view must not answer them.
//!
//! Clipboard requests (OSC 52) are dropped.
//!
//! # The last output
//!
//! A program that has ended stays until everything it printed has been read,
//! and only then is there an exit status. So a view that stops reading
//! ([`HIGH_WATERMARK`]) or Ctrl-S can delay the end of a program, but its last
//! words are not lost. [`Terminal::terminate`] and dropping the terminal wait
//! for neither.
//!
//! What background children print after the program has ended is lost: macOS
//! takes the terminal away from them at that moment.
//!
//! # Known limits
//!
//! The emulator puts no bound on the length of an unterminated escape string
//! or on the number of combining marks in one cell, so a hostile program can
//! still make its terminal use memory without limit.

// The tests share a module with those in `tests/`, which name this crate as an
// outside user would.
#[cfg(test)]
extern crate self as goober_pty;

mod error;
#[cfg(test)]
mod last_output_tests;
mod limits;
mod palette;
mod pty;
mod ring;
mod screen;
mod snapshot;
#[cfg(test)]
mod snapshot_tests;
mod stream;
mod terminal;
#[cfg(test)]
mod terminal_tests;
#[cfg(test)]
mod testing;

pub use error::PtyError;
pub use limits::{NofileLimit, raise_nofile};
pub use pty::{End, Line, Process, Pty};
pub use screen::{Screen, ScreenCell, ScreenColor, TermSize};
pub use snapshot::Snapshot;
pub use stream::{HIGH_WATERMARK, OutputStream, Received};
pub use terminal::{
    ATTACH_HISTORY, Attachment, ExitStatus, GridMode, RING_CAPACITY, Terminal, TerminalStats,
};
