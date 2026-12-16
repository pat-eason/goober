//! Live output on its way to an attached view.

use std::collections::VecDeque;
use std::sync::{Arc, Condvar, Mutex, MutexGuard, PoisonError};
use std::task::{Context, Poll, Waker};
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
    /// Without a timeout it takes what is there.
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
        if state.bytes.is_empty() && state.bytes.capacity() > KEPT_CAPACITY {
            // A view that fell behind once does not keep the memory for it.
            state.bytes = VecDeque::new();
        }
        self.queue.drained.notify_all();
        Received::Data(data)
    }

    /// For async code: ready once `at_least` bytes are waiting or the terminal
    /// has ended. Only the last task that asked is woken.
    pub fn poll_ready(&self, cx: &mut Context<'_>, at_least: usize) -> Poll<()> {
        let mut state = self.queue.lock();
        if state.ended || state.bytes.len() >= at_least {
            state.waiting = None;
            return Poll::Ready(());
        }
        state.waiting = Some((at_least, cx.waker().clone()));
        Poll::Pending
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

/// What a view that does not read keeps of a program that was told to end and
/// goes on printing. Nothing holds that program back any more.
const MAX_UNREAD: usize = 2 * HIGH_WATERMARK;

/// Space an empty queue may hold on to.
const KEPT_CAPACITY: usize = 64 * 1024;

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
    /// The view gets nothing of what is printed from here on.
    cut: bool,
    /// The task to wake, and how many bytes it waits for.
    waiting: Option<(usize, Waker)>,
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
        state.cut |= state.unthrottled && state.bytes.len() >= MAX_UNREAD;
        if state.cut {
            return true;
        }
        state.bytes.extend(bytes);
        let length = state.bytes.len();
        let waker = state.waiting.take_if(|(at_least, _)| length >= *at_least);
        drop(state);
        self.readable.notify_all();
        if let Some((_, waker)) = waker {
            waker.wake();
        }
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
        let mut state = self.lock();
        state.ended = true;
        let waker = state.waiting.take();
        drop(state);
        self.readable.notify_all();
        if let Some((_, waker)) = waker {
            waker.wake();
        }
    }
}
