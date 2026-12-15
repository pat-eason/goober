//! Live output on its way to an attached view.

use std::collections::VecDeque;
use std::sync::{Arc, Condvar, Mutex, MutexGuard, PoisonError};
use std::time::Duration;

/// Output a view may leave unread before the program is made to wait.
pub const HIGH_WATERMARK: usize = 1024 * 1024;

/// The live output of one attached view, starting where its snapshot ends.
///
/// Read it at the pace the view can take. Once [`HIGH_WATERMARK`] bytes are
/// waiting, Goober stops reading the terminal and the operating system makes
/// the program wait. Dropping the stream detaches the view and lets the
/// program run freely again.
pub struct OutputStream {
    queue: Arc<Queue>,
}

/// What [`OutputStream::recv`] found.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Received {
    Data(Vec<u8>),
    /// Nothing arrived in time.
    TimedOut,
    /// The terminal has ended and everything it printed was delivered.
    Ended,
}

impl OutputStream {
    pub(crate) fn new() -> (Self, Arc<Queue>) {
        let queue = Arc::new(Queue::default());
        let stream = Self {
            queue: Arc::clone(&queue),
        };
        (stream, queue)
    }

    /// Wait up to `timeout` for output and take at most `max` bytes of it.
    pub fn recv(&self, max: usize, timeout: Duration) -> Received {
        let state = self.queue.lock();
        let (mut state, _) = self
            .queue
            .readable
            .wait_timeout_while(state, timeout, |s| s.bytes.is_empty() && !s.ended)
            .unwrap_or_else(PoisonError::into_inner);
        if state.bytes.is_empty() {
            return if state.ended {
                Received::Ended
            } else {
                Received::TimedOut
            };
        }
        let take = max.max(1).min(state.bytes.len());
        let data = state.bytes.drain(..take).collect();
        self.queue.drained.notify_all();
        Received::Data(data)
    }

    /// Bytes waiting to be read.
    pub fn pending(&self) -> usize {
        self.queue.lock().bytes.len()
    }
}

impl Drop for OutputStream {
    fn drop(&mut self) {
        let mut state = self.queue.lock();
        state.detached = true;
        state.bytes = VecDeque::new();
        self.queue.drained.notify_all();
    }
}

/// The terminal's side of an [`OutputStream`].
#[derive(Default)]
pub(crate) struct Queue {
    state: Mutex<QueueState>,
    readable: Condvar,
    drained: Condvar,
}

#[derive(Default)]
struct QueueState {
    bytes: VecDeque<u8>,
    ended: bool,
    detached: bool,
    /// Set when the terminal is closing and must not wait for the view.
    unthrottled: bool,
}

impl Queue {
    fn lock(&self) -> MutexGuard<'_, QueueState> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Append output. Returns false once the view has detached.
    pub fn push(&self, bytes: &[u8]) -> bool {
        let mut state = self.lock();
        if state.detached {
            return false;
        }
        state.bytes.extend(bytes);
        self.readable.notify_all();
        true
    }

    pub fn is_detached(&self) -> bool {
        self.lock().detached
    }

    /// Block while the view is too far behind.
    pub fn wait_for_room(&self) {
        let full =
            |s: &mut QueueState| s.bytes.len() >= HIGH_WATERMARK && !s.detached && !s.unthrottled;
        drop(self.drained.wait_while(self.lock(), full));
    }

    pub fn stop_throttling(&self) {
        self.lock().unthrottled = true;
        self.drained.notify_all();
    }

    pub fn end(&self) {
        self.lock().ended = true;
        self.readable.notify_all();
    }
}
