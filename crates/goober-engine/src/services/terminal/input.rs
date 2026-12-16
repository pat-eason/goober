//! What the user types, on its way to the program.
//!
//! A program that does not read makes whoever writes to it wait. So input is
//! queued in the order it came, and one thread at a time writes it: a terminal
//! that takes nothing holds up one thread of the engine and never more.

use std::collections::VecDeque;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use goober_protocol::terminal::{TerminalLimits, Typed};
use goober_pty::PtyError;
use tokio::sync::oneshot;

use super::Live;

/// Input of one terminal that may wait.
const MAX_WAITING: usize = 4 * TerminalLimits::INPUT_BYTES;

#[derive(Default)]
pub(super) struct Input(Mutex<State>);

#[derive(Default)]
struct State {
    waiting: VecDeque<Piece>,
    bytes: usize,
    /// There is a thread that writes what is waiting.
    writing: bool,
}

struct Piece {
    text: Typed,
    done: oneshot::Sender<Result<(), PtyError>>,
}

/// Tells whether one piece of input has reached the program.
pub(super) type Written = oneshot::Receiver<Result<(), PtyError>>;

impl Input {
    fn lock(&self) -> MutexGuard<'_, State> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Queue `text` for `live`, behind everything that came before it. Never
    /// waits, so that the order of the requests is the order on the terminal.
    pub(super) fn add(live: &Arc<Live>, text: Typed) -> Result<Written, PtyError> {
        let (done, written) = oneshot::channel();
        let mut state = live.input.lock();
        let length = text.as_bytes().len();
        if state.bytes + length > MAX_WAITING {
            return Err(PtyError::InputStalled);
        }
        state.bytes += length;
        state.waiting.push_back(Piece { text, done });
        if !std::mem::replace(&mut state.writing, true) {
            let live = Arc::clone(live);
            tokio::task::spawn_blocking(move || write(&live));
        }
        Ok(written)
    }

    /// The next piece to write. `None` when there is none, and then the caller
    /// is no longer the one who writes.
    fn next(&self) -> Option<Piece> {
        let mut state = self.lock();
        let piece = state.waiting.pop_front();
        match &piece {
            Some(piece) => state.bytes -= piece.text.as_bytes().len(),
            None => state.writing = false,
        }
        piece
    }

    /// Part of the last piece may be missing. What was typed after it would
    /// mean something else now: the beginning of a paste and then Return is a
    /// command that nobody wrote.
    fn give_up(&self) {
        let dropped = {
            let mut state = self.lock();
            state.bytes = 0;
            std::mem::take(&mut state.waiting)
        };
        for piece in dropped {
            let _ = piece.done.send(Err(PtyError::InputStalled));
        }
    }
}

fn write(live: &Live) {
    while let Some(piece) = live.input.next() {
        let written = live.terminal.write_input(piece.text.as_bytes());
        let failed = written.is_err();
        // Nobody may be waiting for it any more.
        let _ = piece.done.send(written);
        if failed {
            live.input.give_up();
        }
    }
}
