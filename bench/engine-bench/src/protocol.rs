//! Framing for the bench stream server, as the plan describes it for the real
//! one: a 4-byte big-endian payload length, one type byte, then the payload.

use std::io::{self, Read, Write};

/// JSON: requests from the client, responses and events from the server.
pub const CONTROL: u8 = 0x01;
/// 4-byte big-endian terminal id, then output bytes. Server to client.
pub const OUTPUT: u8 = 0x02;
/// 4-byte big-endian terminal id, then a 4-byte big-endian number of bytes the
/// client is ready to take. Client to server.
pub const CREDIT: u8 = 0x03;

const MAX_CONTROL: usize = 4 * 1024 * 1024;
const MAX_TERMINAL: usize = 256 * 1024;

/// Output bytes per frame.
pub const MAX_OUTPUT: usize = 128 * 1024;

pub struct Frame {
    pub kind: u8,
    pub payload: Vec<u8>,
}

/// Read one frame. `None` when the peer has closed between frames.
pub fn read_frame(from: &mut impl Read) -> io::Result<Option<Frame>> {
    let mut head = [0; 5];
    if from.read(&mut head[..1])? == 0 {
        return Ok(None);
    }
    from.read_exact(&mut head[1..])?;
    let [a, b, c, d, kind] = head;
    let length = u32::from_be_bytes([a, b, c, d]) as usize;
    let limit = match kind {
        CONTROL => MAX_CONTROL,
        OUTPUT | CREDIT => MAX_TERMINAL,
        _ => return Err(invalid(format!("unknown frame type {kind:#04x}"))),
    };
    if length > limit {
        return Err(invalid(format!("frame of {length} bytes is too large")));
    }
    let mut payload = vec![0; length];
    from.read_exact(&mut payload)?;
    Ok(Some(Frame { kind, payload }))
}

pub fn write_frame(to: &mut impl Write, kind: u8, parts: &[&[u8]]) -> io::Result<()> {
    let length: usize = parts.iter().map(|part| part.len()).sum();
    let mut frame = Vec::with_capacity(5 + length);
    frame.extend_from_slice(&(length as u32).to_be_bytes());
    frame.push(kind);
    for part in parts {
        frame.extend_from_slice(part);
    }
    to.write_all(&frame)
}

/// Terminal id and byte count of a [`CREDIT`] frame.
pub fn parse_credit(payload: &[u8]) -> io::Result<(u32, u32)> {
    let [a, b, c, d, e, f, g, h] = payload else {
        return Err(invalid("a credit frame has 8 bytes".to_owned()));
    };
    let terminal = u32::from_be_bytes([*a, *b, *c, *d]);
    Ok((terminal, u32::from_be_bytes([*e, *f, *g, *h])))
}

fn invalid(message: String) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, message)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn frames_round_trip() {
        let mut wire = Vec::new();
        write_frame(&mut wire, OUTPUT, &[&7_u32.to_be_bytes(), b"abc"]).expect("write");
        write_frame(&mut wire, CONTROL, &[b"{}"]).expect("write");
        assert_eq!(wire[..5], [0, 0, 0, 7, OUTPUT]);
        let mut from = &wire[..];
        let first = read_frame(&mut from).expect("read").expect("frame");
        assert_eq!((first.kind, &first.payload[4..]), (OUTPUT, &b"abc"[..]));
        let second = read_frame(&mut from).expect("read").expect("frame");
        assert_eq!((second.kind, &second.payload[..]), (CONTROL, &b"{}"[..]));
        assert!(read_frame(&mut from).expect("read").is_none());
    }

    #[test]
    fn oversize_unknown_and_cut_off_frames_are_errors() {
        for wire in [
            &[0xff, 0, 0, 0, CONTROL][..],
            &[0, 5, 0, 0, OUTPUT],
            &[0, 0, 0, 0, 9],
            &[0, 0, 0, 4, CONTROL, b'{'],
            &[0, 0],
        ] {
            assert!(read_frame(&mut &wire[..]).is_err(), "{wire:?}");
        }
        assert!(parse_credit(&[0; 7]).is_err());
    }
}
