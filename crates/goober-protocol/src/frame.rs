//! Framing: a 4-byte big-endian payload length, one type byte, the payload.
//!
//! Every [`FrameError`] is final. The stream has no way to find the next frame
//! after a bad one, so whoever gets an error closes the connection.

use std::ops::Range;
use std::{error, fmt, mem};

use zeroize::Zeroize;

/// Length and type byte.
pub const HEADER_LEN: usize = 5;

/// Largest payload of a control frame: 4 MiB.
pub const MAX_CONTROL: usize = 4 * 1024 * 1024;

/// Largest payload of a terminal output frame, view number included: 256 KiB.
pub const MAX_TERMINAL: usize = 256 * 1024;

/// What a frame carries. The discriminant is the type byte.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(u8)]
pub enum FrameKind {
    /// JSON, in both directions.
    Control = 0x01,
    /// Terminal output, engine to client.
    Output = 0x02,
    /// Permission to send more terminal output, client to engine.
    Credit = 0x03,
}

impl FrameKind {
    fn from_byte(byte: u8) -> Option<Self> {
        [Self::Control, Self::Output, Self::Credit]
            .into_iter()
            .find(|kind| *kind as u8 == byte)
    }

    /// Largest payload this kind may have.
    pub fn max_payload(self) -> usize {
        match self {
            Self::Control => MAX_CONTROL,
            Self::Output => MAX_TERMINAL,
            Self::Credit => Credit::LEN,
        }
    }
}

/// Overwrites its payload when it is dropped. Printing one shows no more than
/// how long it is.
#[derive(Clone, PartialEq, Eq)]
pub struct Frame {
    pub kind: FrameKind,
    pub payload: Vec<u8>,
}

impl fmt::Debug for Frame {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{:?} frame of {} bytes", self.kind, self.payload.len())
    }
}

impl Drop for Frame {
    fn drop(&mut self) {
        self.payload.zeroize();
    }
}

/// Why a stream of frames cannot go on.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FrameError {
    UnknownType(u8),
    TooLarge {
        length: usize,
        limit: usize,
    },
    /// A credit frame that is not exactly [`Credit::LEN`] bytes.
    BadCredit,
}

impl fmt::Display for FrameError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::UnknownType(byte) => write!(f, "unknown frame type {byte:#04x}"),
            Self::TooLarge { length, limit } => {
                write!(f, "frame of {length} bytes is over the limit of {limit}")
            }
            Self::BadCredit => write!(f, "a credit frame has {} bytes", Credit::LEN),
        }
    }
}

impl error::Error for FrameError {}

/// Build one frame from the parts of its payload.
pub fn encode(kind: FrameKind, parts: &[&[u8]]) -> Result<Vec<u8>, FrameError> {
    let length = parts.iter().map(|part| part.len()).sum();
    let limit = kind.max_payload();
    if length > limit {
        return Err(FrameError::TooLarge { length, limit });
    }
    let mut frame = Vec::with_capacity(HEADER_LEN + length);
    // Every limit is far below u32::MAX.
    frame.extend_from_slice(&(length as u32).to_be_bytes());
    frame.push(kind as u8);
    for part in parts {
        frame.extend_from_slice(part);
    }
    Ok(frame)
}

/// Splits received bytes into frames.
///
/// A header is judged as soon as its five bytes are in. Memory grows with the
/// bytes that arrived, never with the length a header claims.
///
/// A frame can hold an API key or a password that somebody types. So bytes are
/// overwritten here as soon as they have become a [`Frame`], and where they
/// were kept before there was more of them.
pub struct FrameDecoder {
    /// All zeros except for what is in `waiting`.
    buffer: Vec<u8>,
    /// Where the bytes are that are not part of a frame yet.
    waiting: Range<usize>,
    /// Extra limit on every payload, below the limit of its kind.
    max_payload: usize,
    failed: Option<FrameError>,
}

/// Leaves out what was received.
impl fmt::Debug for FrameDecoder {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("FrameDecoder")
            .field("waiting", &self.waiting.len())
            .field("failed", &self.failed)
            .finish_non_exhaustive()
    }
}

/// Room an empty decoder may keep.
const KEPT_BUFFER: usize = 64 * 1024;

impl Drop for FrameDecoder {
    fn drop(&mut self) {
        self.forget();
    }
}

impl Default for FrameDecoder {
    fn default() -> Self {
        Self::with_max_payload(usize::MAX)
    }
}

impl FrameDecoder {
    /// A decoder that also refuses any payload over `max_payload`, for a peer
    /// that has not earned the full limits yet.
    pub fn with_max_payload(max_payload: usize) -> Self {
        Self {
            buffer: Vec::new(),
            waiting: 0..0,
            max_payload,
            failed: None,
        }
    }

    /// Go back to the limits of each kind. Bytes already received are kept.
    pub fn lift_max_payload(&mut self) {
        self.max_payload = usize::MAX;
    }

    pub fn feed(&mut self, bytes: &[u8]) {
        if self.failed.is_some() {
            return;
        }
        if self.waiting.end + bytes.len() > self.buffer.len() {
            self.make_room(bytes.len());
        }
        let end = self.waiting.end + bytes.len();
        self.buffer[self.waiting.end..end].copy_from_slice(bytes);
        self.waiting.end = end;
    }

    /// Put what is waiting at the front, with room for `more` behind it.
    fn make_room(&mut self, more: usize) {
        let waiting = self.waiting.clone();
        let length = waiting.len();
        if length + more > self.buffer.len() {
            // Not left to `Vec`, which would give the old memory back as it is.
            let size = (length + more).next_power_of_two();
            let mut larger = vec![0; size];
            larger[..length].copy_from_slice(&self.buffer[waiting.clone()]);
            let mut old = mem::replace(&mut self.buffer, larger);
            old[waiting].zeroize();
        } else {
            self.buffer.copy_within(waiting.clone(), 0);
            self.buffer[length.max(waiting.start)..waiting.end].zeroize();
        }
        self.waiting = 0..length;
    }

    /// Overwrite and drop what is waiting.
    fn forget(&mut self) {
        self.buffer[self.waiting.clone()].zeroize();
        self.waiting = 0..0;
    }

    /// The next whole frame, or `None` until more bytes arrive. Once this has
    /// failed it returns the same error for ever.
    pub fn next_frame(&mut self) -> Result<Option<Frame>, FrameError> {
        if let Some(err) = self.failed {
            return Err(err);
        }
        self.parse().inspect_err(|err| {
            self.failed = Some(*err);
            self.forget();
            self.buffer = Vec::new();
        })
    }

    fn parse(&mut self) -> Result<Option<Frame>, FrameError> {
        let received = &self.buffer[self.waiting.clone()];
        let Some((&[a, b, c, d, kind], rest)) = received.split_first_chunk() else {
            return Ok(None);
        };
        let kind = FrameKind::from_byte(kind).ok_or(FrameError::UnknownType(kind))?;
        let length = u32::from_be_bytes([a, b, c, d]) as usize;
        let limit = kind.max_payload().min(self.max_payload);
        if length > limit {
            return Err(FrameError::TooLarge { length, limit });
        }
        let Some(payload) = rest.get(..length) else {
            return Ok(None);
        };
        let payload = payload.to_vec();
        let after = self.waiting.start + HEADER_LEN + length;
        self.buffer[self.waiting.start..after].zeroize();
        self.waiting.start = after;
        if self.waiting.is_empty() {
            self.waiting = 0..0;
            // One large frame does not cost its size for ever.
            if self.buffer.len() > KEPT_BUFFER {
                self.buffer = Vec::new();
            }
        }
        Ok(Some(Frame { kind, payload }))
    }
}

/// The payload of a [`FrameKind::Credit`] frame: the number of a view and the
/// number of further output bytes the client will take for it, both 4-byte
/// big-endian.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Credit {
    pub view: u32,
    pub bytes: u32,
}

impl Credit {
    /// Bytes on the wire.
    pub const LEN: usize = 8;

    pub fn encode(self) -> Vec<u8> {
        let mut frame = Vec::with_capacity(HEADER_LEN + Self::LEN);
        frame.extend_from_slice(&(Self::LEN as u32).to_be_bytes());
        frame.push(FrameKind::Credit as u8);
        frame.extend_from_slice(&self.view.to_be_bytes());
        frame.extend_from_slice(&self.bytes.to_be_bytes());
        frame
    }

    pub fn decode(payload: &[u8]) -> Result<Self, FrameError> {
        let &[a, b, c, d, e, f, g, h] = payload else {
            return Err(FrameError::BadCredit);
        };
        Ok(Self {
            view: u32::from_be_bytes([a, b, c, d]),
            bytes: u32::from_be_bytes([e, f, g, h]),
        })
    }
}

/// Build a [`FrameKind::Output`] frame: the 4-byte big-endian view number, then
/// the output.
pub fn encode_output(view: u32, output: &[u8]) -> Result<Vec<u8>, FrameError> {
    encode(FrameKind::Output, &[&view.to_be_bytes(), output])
}

#[cfg(test)]
mod tests {
    use super::*;

    fn decode_all(wire: &[u8]) -> Result<Vec<Frame>, FrameError> {
        let mut decoder = FrameDecoder::default();
        decoder.feed(wire);
        let mut frames = Vec::new();
        while let Some(frame) = decoder.next_frame()? {
            frames.push(frame);
        }
        Ok(frames)
    }

    /// Feed only a header and expect it to be refused at once and for good.
    fn refused_by_header(length: usize, kind: u8) -> FrameError {
        let mut decoder = FrameDecoder::default();
        decoder.feed(&(length as u32).to_be_bytes());
        assert_eq!(decoder.next_frame(), Ok(None));
        decoder.feed(&[kind]);
        let err = decoder.next_frame().expect_err("refused");
        // A good frame afterwards does not bring the stream back.
        decoder.feed(&encode(FrameKind::Control, &[b"{}"]).expect("encode"));
        assert_eq!(decoder.next_frame(), Err(err));
        assert!(decoder.buffer.is_empty());
        err
    }

    #[test]
    fn round_trip() {
        let wire = [
            encode(FrameKind::Control, &[b"{\"a\":", b"1}"]).expect("control"),
            encode(FrameKind::Control, &[]).expect("empty"),
            encode_output(7, b"abc").expect("output"),
            Credit {
                view: 7,
                bytes: 65_536,
            }
            .encode(),
        ]
        .concat();
        assert_eq!(wire[..HEADER_LEN], [0, 0, 0, 7, 1]);

        let frames = decode_all(&wire).expect("decode");
        let kinds: Vec<_> = frames.iter().map(|frame| frame.kind).collect();
        assert_eq!(
            kinds,
            [
                FrameKind::Control,
                FrameKind::Control,
                FrameKind::Output,
                FrameKind::Credit
            ]
        );
        assert_eq!(frames[0].payload, b"{\"a\":1}");
        assert_eq!(frames[1].payload, b"");
        assert_eq!(frames[2].payload, b"\0\0\0\x07abc");
        let credit = Credit::decode(&frames[3].payload).expect("credit");
        assert_eq!((credit.view, credit.bytes), (7, 65_536));
    }

    #[test]
    fn round_trip_split_anywhere() {
        let wire = [
            encode(FrameKind::Control, &[b"{}"]).expect("control"),
            encode_output(1, b"xyz").expect("output"),
        ]
        .concat();
        let whole = decode_all(&wire).expect("decode");
        for split in 0..=wire.len() {
            let mut decoder = FrameDecoder::default();
            let mut frames = Vec::new();
            for part in [&wire[..split], &wire[split..]] {
                decoder.feed(part);
                while let Some(frame) = decoder.next_frame().expect("decode") {
                    frames.push(frame);
                }
            }
            assert_eq!(frames, whole, "split at {split}");
        }
    }

    #[test]
    fn largest_frames_round_trip() {
        let control = vec![b' '; MAX_CONTROL];
        let output = vec![0x1b; MAX_TERMINAL - 4];
        let wire = [
            encode(FrameKind::Control, &[&control]).expect("control"),
            encode_output(1, &output).expect("output"),
        ]
        .concat();
        let frames = decode_all(&wire).expect("decode");
        assert_eq!(frames[0].payload.len(), MAX_CONTROL);
        assert_eq!(frames[1].payload.len(), MAX_TERMINAL);
    }

    #[test]
    fn oversize_control() {
        let length = MAX_CONTROL + 1;
        let limit = MAX_CONTROL;
        let too_large = FrameError::TooLarge { length, limit };
        assert_eq!(refused_by_header(length, 0x01), too_large);
        let payload = vec![0; length];
        assert_eq!(encode(FrameKind::Control, &[&payload]), Err(too_large));
    }

    #[test]
    fn oversize_terminal() {
        let length = MAX_TERMINAL + 1;
        let limit = MAX_TERMINAL;
        let too_large = FrameError::TooLarge { length, limit };
        assert_eq!(refused_by_header(length, 0x02), too_large);
        assert_eq!(encode_output(1, &vec![0; length - 4]), Err(too_large));
        assert_eq!(
            refused_by_header(9, 0x03),
            FrameError::TooLarge {
                length: 9,
                limit: 8
            }
        );
    }

    #[test]
    fn unknown_type() {
        for kind in (0..=u8::MAX).filter(|kind| !(1..=3).contains(kind)) {
            assert_eq!(refused_by_header(0, kind), FrameError::UnknownType(kind));
        }
    }

    #[test]
    fn a_lower_limit_can_be_lifted() {
        let hello = encode(FrameKind::Control, &[b"12345678"]).expect("encode");
        let request = encode(FrameKind::Control, &[b"123456789"]).expect("encode");

        let mut decoder = FrameDecoder::with_max_payload(8);
        decoder.feed(&request);
        assert!(decoder.next_frame().is_err());

        let mut decoder = FrameDecoder::with_max_payload(8);
        decoder.feed(&[hello, request].concat());
        assert!(decoder.next_frame().expect("hello").is_some());
        decoder.lift_max_payload();
        assert!(decoder.next_frame().expect("request").is_some());
    }

    #[test]
    fn credit_has_one_length() {
        for length in (0..20).filter(|length| *length != Credit::LEN) {
            let decoded = Credit::decode(&vec![0; length]);
            assert_eq!(decoded, Err(FrameError::BadCredit));
        }
    }

    /// Everything the decoder holds that is not waiting to become a frame.
    fn spent(decoder: &FrameDecoder) -> impl Iterator<Item = &u8> {
        let Range { start, end } = decoder.waiting;
        decoder.buffer[..start].iter().chain(&decoder.buffer[end..])
    }

    /// A frame may hold an API key. What happens to memory the decoder gave
    /// back is tested with an allocator of its own, in the engine's tests.
    #[test]
    fn what_became_a_frame_is_overwritten() {
        let secret = [0xab; 300];
        let key = encode(FrameKind::Control, &[&secret]).expect("encode");
        // Pieces of these sizes start and end frames in every place, and make
        // the decoder move what is left and grow.
        for size in [1, 4, 5, 299, 304, 305, 306, 610, 700, 5_000] {
            let mut decoder = FrameDecoder::default();
            let mut frames = 0;
            for piece in key.repeat(40).chunks(size) {
                decoder.feed(piece);
                while let Some(frame) = decoder.next_frame().expect("decode") {
                    assert_eq!(frame.payload, secret);
                    frames += 1;
                    assert!(spent(&decoder).all(|byte| *byte == 0), "{size}");
                }
                assert!(spent(&decoder).all(|byte| *byte == 0), "{size}");
            }
            assert_eq!(frames, 40);
            assert!(decoder.waiting.is_empty());
        }
    }

    #[test]
    fn printing_shows_nothing_that_was_received() {
        let frame = encode(FrameKind::Control, &[b"AAAA"]).expect("encode");
        let mut decoder = FrameDecoder::default();
        decoder.feed(&[&frame[..], b"AA"].concat());
        let frame = decoder.next_frame().expect("decode").expect("a frame");
        for printed in [format!("{decoder:?}"), format!("{frame:?}")] {
            assert!(!printed.contains("65"), "{printed}");
        }
    }

    /// Random bytes, and valid frames with random damage, in random pieces. The
    /// decoder may refuse them, and must neither panic nor hold on to more than
    /// it was given.
    #[test]
    fn hostile_bytes_never_panic() {
        let mut random = Xorshift(0x9e37_79b9_7f4a_7c15);
        for round in 0..20_000 {
            let mut wire: Vec<u8> = if round % 2 == 0 {
                (0..random.below(64)).map(|_| random.byte()).collect()
            } else {
                let payload = vec![b'x'; random.below(64)];
                encode(FrameKind::Control, &[&payload]).expect("encode")
            };
            if round % 2 == 1 {
                for _ in 0..random.below(4) {
                    let at = random.below(wire.len());
                    wire[at] = random.byte();
                }
                wire.truncate(random.below(wire.len() + 1));
            }
            let mut decoder = FrameDecoder::default();
            let mut rest = &wire[..];
            while !rest.is_empty() {
                let (piece, after) = rest.split_at(1 + random.below(rest.len()));
                rest = after;
                decoder.feed(piece);
                while let Ok(Some(frame)) = decoder.next_frame() {
                    assert!(frame.payload.len() <= wire.len());
                }
                assert!(decoder.waiting.len() <= wire.len());
            }
        }
    }

    /// Enough randomness for a test, and the same every run.
    struct Xorshift(u64);

    impl Xorshift {
        fn next(&mut self) -> u64 {
            self.0 ^= self.0 << 13;
            self.0 ^= self.0 >> 7;
            self.0 ^= self.0 << 17;
            self.0
        }

        fn byte(&mut self) -> u8 {
            (self.next() >> 32) as u8
        }

        fn below(&mut self, limit: usize) -> usize {
            (self.next() >> 8) as usize % limit
        }
    }
}
