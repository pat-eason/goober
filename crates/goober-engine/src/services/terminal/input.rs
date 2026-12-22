//! What the user types, on its way to the program.
//!
//! A program that does not read makes whoever writes to it wait. So input is
//! queued in the order it came, and one thread at a time writes it: a terminal
//! that takes nothing holds up one thread of the engine and never more.
//!
//! Of what was typed one thing is remembered, for as long as the terminal is
//! there: whether something may stand at the prompt that was not sent.

use std::collections::VecDeque;
use std::io::ErrorKind;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

use goober_protocol::terminal::{TerminalLimits, Typed};
use goober_pty::PtyError;
use tokio::sync::oneshot;

use super::Live;

/// Input of one terminal that may wait.
const MAX_WAITING: usize = 4 * TerminalLimits::INPUT_BYTES;

#[derive(Default)]
pub(super) struct Input(Mutex<State>);

#[derive(Default)]
pub(super) struct State {
    waiting: VecDeque<Piece>,
    bytes: usize,
    /// There is a thread that writes what is waiting.
    writing: bool,
    /// How many pieces there were.
    typed: u64,
    /// When the last of them was written.
    last: Option<Instant>,
    /// Something was typed at the prompt after the last command was sent.
    unsent: bool,
    /// The program is on its way out, and takes nothing any more.
    shut: bool,
}

struct Piece {
    text: Typed,
    done: oneshot::Sender<Result<(), PtyError>>,
}

/// Tells whether one piece of input has reached the program.
pub(super) type Written = oneshot::Receiver<Result<(), PtyError>>;

impl State {
    /// All that was typed has reached the terminal, and nothing of it stands at
    /// the prompt.
    pub(super) fn is_quiet(&self) -> bool {
        !self.writing && self.waiting.is_empty() && !self.unsent
    }

    pub(super) fn typed(&self) -> u64 {
        self.typed
    }

    pub(super) fn since_last(&self) -> Duration {
        self.last.map_or(Duration::MAX, |last| last.elapsed())
    }

    /// Refuse all that is typed from here on, so that nobody takes it for
    /// something that was sent.
    pub(super) fn shut(&mut self) {
        self.shut = true;
    }
}

impl Input {
    /// Nothing reaches the terminal while this is held, so not for long.
    pub(super) fn lock(&self) -> MutexGuard<'_, State> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Queue `text` for `live`, behind everything that came before it. Never
    /// waits, so that the order of the requests is the order on the terminal.
    pub(super) fn add(live: &Arc<Live>, text: Typed) -> Result<Written, PtyError> {
        let (done, written) = oneshot::channel();
        let mut state = live.input.lock();
        if state.shut {
            return Err(PtyError::Io(ErrorKind::BrokenPipe.into()));
        }
        let length = text.as_bytes().len();
        if state.bytes + length > MAX_WAITING {
            return Err(PtyError::InputStalled);
        }
        state.typed += 1;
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

    /// `text` was written, for the prompt or for a program in front of it. Or
    /// only some of it, and nobody knows how much.
    fn wrote(&self, text: &[u8], for_the_prompt: bool, failed: bool) {
        let mut state = self.lock();
        state.last = Some(Instant::now());
        if for_the_prompt {
            state.unsent = failed || is_unsent(text, state.unsent);
        }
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
        let text = piece.text.as_bytes();
        // Before it is there, because it can change who is in front.
        let for_the_prompt = live.is_for_the_prompt();
        let written = live.terminal.write_input(text);
        let failed = written.is_err();
        live.input.wrote(text, for_the_prompt, failed);
        // Nobody may be waiting for it any more.
        let _ = piece.done.send(written);
        if failed {
            live.input.give_up();
        }
    }
}

/// Whether something can stand at the prompt after `text` was typed there, when
/// it was so `before` or not. Return sends all there is, and Ctrl-C throws it
/// away. After any other key something may be there, whatever that key did.
fn is_unsent(text: &[u8], before: bool) -> bool {
    match text {
        // Escape, Backspace, Ctrl-D, Ctrl-L and Ctrl-Z add nothing. The last two
        // are what a terminal says when it gets or loses the keyboard.
        b"" | b"\x1b" | b"\x7f" | b"\x04" | b"\x0c" | b"\x1a" | b"\x1b[I" | b"\x1b[O" => before,
        // With Option, Return makes a new line in the same command.
        [.., 0x1b, b'\r' | b'\n'] => true,
        // A paste ends with a sign of its own, so its last line is not sent.
        [.., last] => !matches!(last, b'\r' | b'\n' | b'\x03'),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_stands_at_the_prompt() {
        let sends = [
            "\r",
            "\n",
            "\x03",
            "make\r",
            "rm\x03",
            "one\rtwo\r",
            "\x1b[A\r",
        ];
        let paste = "\x1b[200~one\ntwo\n\x1b[201~";
        let adds = [
            "m", " ", "one\rtwo", "\x1b[A", "\t", "\x1b\r", "\x15", paste,
        ];
        let neither = [
            "", "\x1b", "\x7f", "\x04", "\x0c", "\x1a", "\x1b[I", "\x1b[O",
        ];
        for before in [false, true] {
            let after = |text: &str| is_unsent(text.as_bytes(), before);
            for text in sends {
                assert!(!after(text), "{text:?}");
            }
            for text in adds {
                assert!(after(text), "{text:?}");
            }
            for text in neither {
                assert_eq!(after(text), before, "{text:?}");
            }
        }
    }
}
