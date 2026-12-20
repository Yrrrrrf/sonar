//! Byte-level framing with CRC protection.
//!
//! Wire format, before async-serial encoding:
//!
//! ```text
//! +------+------+-----+-----------------+-------------+
//! | 0x2D | 0xD4 | LEN | payload[LEN]    | CRC-16 (LE) |
//! +------+------+-----+-----------------+-------------+
//! ```
//!
//! The CRC is CRC-16/IBM-SDLC (X.25) over `LEN` and the payload. The decoder
//! keeps every byte that has not been resolved yet, so after a corrupt frame it
//! resynchronises on the next sync word, even one inside the rejected bytes.

use std::fmt;

use crc::{CRC_16_IBM_SDLC, Crc};

/// Sync word that starts every frame.
pub const SYNC: [u8; 2] = [0x2D, 0xD4];
/// Largest payload a single frame can carry.
pub const MAX_PAYLOAD: usize = u8::MAX as usize;
/// Bytes a frame adds around its payload: sync word, length, CRC.
pub const FRAME_OVERHEAD: usize = SYNC.len() + 1 + 2;

const CRC16: Crc<u16> = Crc::<u16>::new(&CRC_16_IBM_SDLC);

/// Error returned when a payload cannot be framed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FrameError {
    /// The payload exceeds [`MAX_PAYLOAD`] bytes.
    PayloadTooLarge { len: usize },
}

impl fmt::Display for FrameError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::PayloadTooLarge { len } => {
                write!(
                    f,
                    "payload is {len} bytes; a frame carries at most {MAX_PAYLOAD}"
                )
            }
        }
    }
}

impl std::error::Error for FrameError {}

fn checksum(len_and_payload: &[u8]) -> u16 {
    CRC16.checksum(len_and_payload)
}

/// Wraps `payload` in a frame: sync word, length, payload, CRC.
pub fn encode_frame(payload: &[u8]) -> Result<Vec<u8>, FrameError> {
    let len = u8::try_from(payload.len())
        .map_err(|_| FrameError::PayloadTooLarge { len: payload.len() })?;
    let mut frame = Vec::with_capacity(payload.len() + FRAME_OVERHEAD);
    frame.extend_from_slice(&SYNC);
    frame.push(len);
    frame.extend_from_slice(payload);
    let crc = checksum(&frame[SYNC.len()..]);
    frame.extend_from_slice(&crc.to_le_bytes());
    Ok(frame)
}

/// Incremental frame parser: feed it bytes, get back verified payloads.
#[derive(Debug, Default, Clone)]
pub struct FrameDecoder {
    buffer: Vec<u8>,
    rejected: usize,
}

impl FrameDecoder {
    pub fn new() -> Self {
        Self::default()
    }

    /// Number of candidate frames discarded because their CRC did not match.
    pub fn rejected(&self) -> usize {
        self.rejected
    }

    /// Drops any partially received frame.
    pub fn reset(&mut self) {
        self.buffer.clear();
    }

    /// Feeds one byte; returns every frame it completes (usually zero or one).
    pub fn push(&mut self, byte: u8) -> Vec<Vec<u8>> {
        self.buffer.push(byte);
        let mut frames = Vec::new();
        loop {
            // Discard everything before the first possible sync word.
            let sync_at = self
                .buffer
                .windows(SYNC.len())
                .position(|w| w == SYNC)
                .unwrap_or_else(|| {
                    // Keep a trailing byte that could start a sync word.
                    let keep = usize::from(self.buffer.last() == Some(&SYNC[0]));
                    self.buffer.len() - keep
                });
            self.buffer.drain(..sync_at);

            let Some(&len) = self.buffer.get(SYNC.len()) else {
                return frames;
            };
            let total = usize::from(len) + FRAME_OVERHEAD;
            if self.buffer.len() < total {
                return frames;
            }

            let body = &self.buffer[SYNC.len()..total - 2];
            let crc = u16::from_le_bytes([self.buffer[total - 2], self.buffer[total - 1]]);
            if checksum(body) == crc {
                frames.push(body[1..].to_vec());
                self.buffer.drain(..total);
            } else {
                self.rejected += 1;
                self.buffer.drain(..1); // slide past this sync word and rescan
            }
        }
    }

    /// Feeds several bytes; returns every frame they complete.
    pub fn extend(&mut self, bytes: &[u8]) -> Vec<Vec<u8>> {
        bytes.iter().flat_map(|&b| self.push(b)).collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn round_trip() {
        let frame = encode_frame(b"hello").unwrap();
        assert_eq!(frame.len(), 5 + FRAME_OVERHEAD);
        assert_eq!(FrameDecoder::new().extend(&frame), vec![b"hello".to_vec()]);
    }

    #[test]
    fn empty_and_max_payloads() {
        let max = vec![0xAB; MAX_PAYLOAD];
        let mut dec = FrameDecoder::new();
        let mut stream = encode_frame(&[]).unwrap();
        stream.extend(encode_frame(&max).unwrap());
        assert_eq!(dec.extend(&stream), vec![vec![], max]);
        assert_eq!(
            encode_frame(&[0; MAX_PAYLOAD + 1]),
            Err(FrameError::PayloadTooLarge {
                len: MAX_PAYLOAD + 1
            })
        );
    }

    #[test]
    fn skips_garbage_and_corrupt_frames() {
        let mut stream = vec![0x00, 0x2D, 0x2D, 0xD4, 0xFF, 0x13]; // fake sync, huge LEN
        let mut corrupt = encode_frame(b"bad").unwrap();
        corrupt[4] ^= 0x01;
        stream.extend(&corrupt);
        stream.extend(encode_frame(b"good").unwrap());
        stream.extend([0x2D]);
        stream.extend(encode_frame(b"again").unwrap());

        let mut dec = FrameDecoder::new();
        let mut frames = dec.extend(&stream);
        // The fake 255-byte frame stays pending until enough bytes arrive; pad to resolve it.
        frames.extend(dec.extend(&[0u8; 300]));
        assert_eq!(frames, vec![b"good".to_vec(), b"again".to_vec()]);
        assert!(dec.rejected() >= 2);
    }
}
