//! The raw output ring: the newest bytes a terminal printed.

/// Holds the last `capacity` bytes written to it.
///
/// Memory grows with use, doubling up to the capacity, so a quiet terminal
/// costs what it printed and a busy one costs `capacity`.
pub(crate) struct OutputRing {
    buf: Vec<u8>,
    capacity: usize,
    /// Index of the oldest byte once the buffer is full.
    start: usize,
    /// Bytes ever written.
    written: u64,
}

const INITIAL_ALLOCATION: usize = 16 * 1024;

impl OutputRing {
    pub fn new(capacity: usize) -> Self {
        assert!(capacity > 0, "ring capacity must not be zero");
        Self {
            buf: Vec::new(),
            capacity,
            start: 0,
            written: 0,
        }
    }

    pub fn push(&mut self, bytes: &[u8]) {
        self.written += bytes.len() as u64;
        // Only the newest `capacity` bytes can survive.
        let mut rest = &bytes[bytes.len().saturating_sub(self.capacity)..];

        let room = self.capacity - self.buf.len();
        if room > 0 {
            let (fits, overflow) = rest.split_at(rest.len().min(room));
            self.grow_for(fits.len());
            self.buf.extend_from_slice(fits);
            rest = overflow;
        }
        while !rest.is_empty() {
            let run = rest.len().min(self.capacity - self.start);
            self.buf[self.start..self.start + run].copy_from_slice(&rest[..run]);
            self.start = (self.start + run) % self.capacity;
            rest = &rest[run..];
        }
    }

    /// Reserve exactly the next doubling, never past the capacity.
    fn grow_for(&mut self, extra: usize) {
        let needed = self.buf.len() + extra;
        if needed > self.buf.capacity() {
            let target = needed.max(INITIAL_ALLOCATION).next_power_of_two();
            let target = target.min(self.capacity);
            self.buf.reserve_exact(target - self.buf.len());
        }
    }

    /// The retained bytes, oldest first.
    pub fn to_vec(&self) -> Vec<u8> {
        let (newer, older) = self.buf.split_at(self.start);
        [older, newer].concat()
    }

    /// Bytes ever written, including those already overwritten.
    pub fn written(&self) -> u64 {
        self.written
    }

    pub fn len(&self) -> usize {
        self.buf.len()
    }

    /// True when older output has been overwritten.
    pub fn is_truncated(&self) -> bool {
        self.written > self.buf.len() as u64
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keeps_everything_until_full() {
        let mut ring = OutputRing::new(8);
        ring.push(b"abc");
        ring.push(b"defgh");
        assert_eq!(ring.to_vec(), b"abcdefgh");
        assert!(!ring.is_truncated());
    }

    #[test]
    fn keeps_the_newest_bytes_for_any_chunking() {
        let data: Vec<u8> = (0..=255).cycle().take(1_000).collect();
        for chunk in [1, 3, 7, 8, 9, 64, 1_000] {
            let mut ring = OutputRing::new(8);
            for c in data.chunks(chunk) {
                ring.push(c);
            }
            assert_eq!(ring.to_vec(), data[992..], "chunk size {chunk}");
            assert_eq!(ring.written(), 1_000);
            assert!(ring.is_truncated());
        }
    }

    #[test]
    fn never_allocates_past_the_capacity() {
        let mut ring = OutputRing::new(100_000);
        for _ in 0..50 {
            ring.push(&[b'x'; 7_001]);
            assert!(ring.buf.capacity() <= 100_000);
        }
        assert_eq!(ring.len(), 100_000);
    }
}
