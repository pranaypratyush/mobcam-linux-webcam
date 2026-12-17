//! Mobcam v1 records, all integers big-endian.

use std::io::{self, BufRead, Read, Write};

pub(super) fn invalid(reason: &'static str) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, reason)
}

pub(super) enum Message<'a> {
    Hello,
    Config { width: u16, height: u16, avcc: &'a [u8] },
    Video { pts_us: u64, data: &'a [u8] },
    Audio,
    Unknown,
}

pub(super) fn greet(stream: &mut impl Write) -> io::Result<()> {
    stream.write_all(&[1, 0, 0, 0, 1, 1])?;
    stream.flush()
}

fn counted(mut bytes: &[u8]) -> io::Result<&[u8]> {
    let mut count = [0; 4];
    bytes.read_exact(&mut count)?;
    bytes.get(..u32::from_be_bytes(count) as usize).ok_or_else(|| invalid("Wrong Mobcam field length"))
}

/// Only EOF between records is a clean close. Reuse one buffer even for interleaved audio.
pub(super) fn next<'a>(stream: &mut impl BufRead, body: &'a mut Vec<u8>) -> io::Result<Option<Message<'a>>> {
    if stream.fill_buf()?.is_empty() {
        return Ok(None);
    }
    let mut header = [0; 5];
    stream.read_exact(&mut header)?;
    let [kind, a, b, c, d] = header;
    let size = u32::from_be_bytes([a, b, c, d]) as usize;
    // Leave room for a whole uncompressed 1080p I420 picture even on a large IDR.
    let budget = match kind {
        2 => 6..=16 * 1024,
        3 => 9..=64 * 1024,
        4 => 10..=4 * 1024 * 1024,
        5 => 10..=64 * 1024,
        6 => 8..=64 * 1024,
        1 => return Err(invalid("Unexpected Mobcam host hello")),
        _ => 0..=64 * 1024,
    };
    if !budget.contains(&size) {
        return Err(invalid("Invalid Mobcam message length"));
    }
    body.resize(size, 0);
    stream.read_exact(body)?;
    let message = match kind {
        2 => {
            if body[0] != 1 {
                return Err(invalid("Unsupported Mobcam version"));
            }
            let json = counted(&body[1..])?;
            let info = serde_json::from_slice::<serde_json::Map<String, serde_json::Value>>(json)
                .map_err(|_| invalid("Invalid Mobcam device hello"))?;
            if ["name", "version"].iter().any(|key| info.get(*key).is_some_and(|v| !v.is_string())) {
                return Err(invalid("Invalid Mobcam device details"));
            }
            Message::Hello
        }
        3 => {
            let width = u16::from_be_bytes([body[1], body[2]]);
            let height = u16::from_be_bytes([body[3], body[4]]);
            if !(1..=1080).contains(&width.min(height)) || width.max(height) > 1920 {
                return Err(invalid("Invalid Mobcam video dimensions"));
            }
            let avcc = counted(&body[5..])?;
            match body[0] {
                0 => Message::Config { width, height, avcc },
                1 => return Err(invalid("HEVC is unsupported. Choose H.264 in Moblin")),
                _ => return Err(invalid("Unknown Mobcam video codec")),
            }
        }
        4 => {
            // The sync flag at byte 8 is advisory. Only an IDR lets the reader start afresh.
            let pts_us = u64::from_be_bytes(*body.first_chunk().ok_or_else(|| invalid("Missing Mobcam timestamp"))?);
            Message::Video { pts_us, data: &body[9..] }
        }
        5 => {
            counted(&body[6..])?;
            Message::Audio
        }
        6 => Message::Audio,
        _ => Message::Unknown,
    };
    Ok(Some(message))
}
