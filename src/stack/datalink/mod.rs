//! Data-link layer: CRC-checked frames sent as asynchronous serial characters.
//!
//! Every byte is sent like a UART character: one start bit (`0`), eight data
//! bits (least significant first) and one stop bit (`1`). A transmission is:
//!
//! ```text
//! leader (idle 1s) | characters of the frame (see [`frame`]) | trailer (idle 1s)
//! ```
//!
//! The receiver ([`SonarCodec::decode`]) slides a character-sized window over
//! the incoming audio, keeps the best-scoring alignment, and then tracks
//! character boundaries. Decoded bytes go through a [`FrameDecoder`], so only
//! frames whose CRC matches are returned.

pub mod frame;

pub use frame::{FRAME_OVERHEAD, FrameDecoder, FrameError, MAX_PAYLOAD, SYNC, encode_frame};

use dev_utils::{debug, trace};

use crate::modem::{ModemTrait, bit_bounds};

/// Bits per serial character: start + 8 data + stop.
pub const BITS_PER_CHARACTER: usize = 10;
/// Idle (mark) characters sent before a frame so the receiver can settle.
const LEADER_CHARS: usize = 5;
/// Idle (mark) characters sent after a frame so the last stop bit is not cut off.
const TRAILER_CHARS: usize = 2;
/// How far around the expected position (in bits) tracking mode looks.
const TRACKING_SLACK_BITS: f32 = 0.25;
/// Width (in bits) of each search step while hunting for a signal.
const SEARCH_WINDOW_BITS: f32 = 1.5;

/// Turns payloads into audio and audio back into payloads.
pub trait CodecTrait {
    /// Encodes one payload (at most [`MAX_PAYLOAD`] bytes) as one transmission.
    fn encode(&self, payload: &[u8]) -> Result<Vec<f32>, FrameError>;

    /// Feeds incoming audio; returns the payloads of every verified frame it
    /// completes. Call it repeatedly with consecutive chunks of any size.
    fn decode(&mut self, samples: &[f32]) -> Vec<Vec<u8>>;

    /// Forgets any partial reception (buffered audio is kept).
    fn reset_state(&mut self);
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct SonarCodecConfig {
    /// Minimum character score accepted as signal. Roughly the ratio between
    /// the winning and losing symbol energies, discounted for inconsistent bits.
    pub confidence_threshold: f32,
}

impl Default for SonarCodecConfig {
    fn default() -> Self {
        Self {
            confidence_threshold: 4.0,
        }
    }
}

/// A character found in the audio.
#[derive(Debug, Clone, Copy)]
struct Character {
    start: usize,
    byte: u8,
    confidence: f32,
}

pub struct SonarCodec {
    modem: Box<dyn ModemTrait>,
    config: SonarCodecConfig,
    audio_buffer: Vec<f32>,
    /// Buffer offset where the next search starts (searching) or where the
    /// next character is expected (tracking).
    cursor: usize,
    is_receiving: bool,
    /// Where the current lock began, while it has not produced a frame yet.
    /// If such a lock breaks (often a noise burst that resembled a character),
    /// the search resumes just after this point instead of after the lock.
    unconfirmed_lock: Option<usize>,
    frames: FrameDecoder,
}

impl SonarCodec {
    pub fn new(modem: Box<dyn ModemTrait>, config: SonarCodecConfig) -> Self {
        let capacity = modem.sample_rate() as usize;
        Self {
            modem,
            config,
            audio_buffer: Vec::with_capacity(capacity),
            cursor: 0,
            is_receiving: false,
            unconfirmed_lock: None,
            frames: FrameDecoder::new(),
        }
    }

    pub fn modem(&self) -> &dyn ModemTrait {
        self.modem.as_ref()
    }

    /// Whether the decoder is currently locked onto a signal.
    pub fn is_receiving(&self) -> bool {
        self.is_receiving
    }

    /// Number of samples received but not yet consumed.
    pub fn buffered_samples(&self) -> usize {
        self.audio_buffer.len()
    }

    /// Number of candidate frames discarded because their CRC did not match.
    pub fn rejected_frames(&self) -> usize {
        self.frames.rejected()
    }

    /// Audio length in seconds of a transmission carrying `payload_len` bytes.
    pub fn transmission_secs(&self, payload_len: usize) -> f32 {
        let chars = LEADER_CHARS + payload_len + FRAME_OVERHEAD + TRAILER_CHARS;
        (chars * BITS_PER_CHARACTER) as f32 / self.modem.baud_rate() as f32
    }

    fn samples_per_character(&self) -> usize {
        (self.modem.samples_per_bit() * BITS_PER_CHARACTER as f32).round() as usize
    }

    fn bits_to_samples(&self, bits: f32) -> usize {
        (self.modem.samples_per_bit() * bits).round() as usize
    }

    /// Scores the character that would start at `start`, if it is well formed.
    fn analyze_character(&self, start: usize) -> Option<Character> {
        let frame = &self.audio_buffer[start..start + self.samples_per_character()];
        let bounds: Vec<_> = bit_bounds(self.modem.samples_per_bit())
            .take(BITS_PER_CHARACTER)
            .collect();
        let measure = |i: usize| {
            let (s, e) = bounds[i];
            self.modem.analyze_bit(&frame[s..e.min(frame.len())])
        };

        // Cheap rejection first: a start bit (space) and a stop bit (mark).
        let first = measure(0);
        if first.0 >= first.1 {
            return None;
        }
        let last = measure(BITS_PER_CHARACTER - 1);
        if last.0 <= last.1 {
            return None;
        }

        let mut bits = [false; BITS_PER_CHARACTER];
        let mut signal = [0.0f32; BITS_PER_CHARACTER];
        let mut noise = [0.0f32; BITS_PER_CHARACTER];
        for i in 0..BITS_PER_CHARACTER {
            let (mark, space) = match i {
                0 => first,
                i if i == BITS_PER_CHARACTER - 1 => last,
                i => measure(i),
            };
            bits[i] = mark > space;
            (signal[i], noise[i]) = if bits[i] {
                (mark, space)
            } else {
                (space, mark)
            };
        }

        // Bits of the same symbol should arrive with similar energy.
        let mean = |want: bool| {
            let (sum, n) = (0..BITS_PER_CHARACTER)
                .filter(|&i| bits[i] == want)
                .fold((0.0, 0), |(s, n), i| (s + signal[i], n + 1));
            sum / n as f32
        };
        let (mean_mark, mean_space) = (mean(true), mean(false));
        let divergence = (0..BITS_PER_CHARACTER)
            .map(|i| {
                let expected = if bits[i] { mean_mark } else { mean_space };
                (signal[i] - expected).abs() / (expected + f32::EPSILON)
            })
            .sum::<f32>()
            / BITS_PER_CHARACTER as f32;

        let snr = signal.iter().sum::<f32>() / (noise.iter().sum::<f32>() + f32::EPSILON);
        let byte = (0..8).fold(0u8, |acc, i| acc | (u8::from(bits[i + 1]) << i));
        Some(Character {
            start,
            byte,
            confidence: snr * (1.0 - divergence).max(0.0),
        })
    }

    /// Best character starting in `from .. from + width`. Scans on a coarse
    /// grid first, then refines around the best coarse hit.
    ///
    /// With `expected` (tracking mode), candidates are ranked by confidence
    /// discounted by up to half for their distance from the expected start, so
    /// noise cannot make the character grid random-walk away from the signal.
    fn best_character(
        &self,
        from: usize,
        width: usize,
        expected: Option<usize>,
    ) -> Option<Character> {
        let step = (self.modem.search_step().round() as usize).max(1);
        let score = |c: &Character| match expected {
            Some(e) => {
                let off = c.start.abs_diff(e) as f32 / (width as f32 / 2.0).max(1.0);
                c.confidence * (1.0 - 0.5 * off.min(1.0))
            }
            None => c.confidence,
        };
        let best_of = |positions: &mut dyn Iterator<Item = usize>| {
            positions
                .filter_map(|p| self.analyze_character(p))
                .max_by(|a, b| score(a).total_cmp(&score(b)))
        };
        let coarse = best_of(&mut (from..from + width).step_by(step))?;
        let lo = coarse.start.saturating_sub(step).max(from);
        let hi = (coarse.start + step).min(from + width - 1);
        best_of(&mut (lo..=hi))
    }
}

impl CodecTrait for SonarCodec {
    fn encode(&self, payload: &[u8]) -> Result<Vec<f32>, FrameError> {
        let frame = encode_frame(payload)?;
        let idle = |chars: usize| std::iter::repeat_n(true, chars * BITS_PER_CHARACTER);
        let mut bits: Vec<bool> = idle(LEADER_CHARS).collect();
        for byte in frame {
            bits.push(false);
            bits.extend((0..8).map(|i| (byte >> i) & 1 == 1));
            bits.push(true);
        }
        bits.extend(idle(TRAILER_CHARS));
        Ok(self.modem.modulate(&bits))
    }

    fn decode(&mut self, samples: &[f32]) -> Vec<Vec<u8>> {
        self.audio_buffer.extend_from_slice(samples);
        let samples_per_char = self.samples_per_character();
        let slack = self.bits_to_samples(TRACKING_SLACK_BITS);
        let search_width = self.bits_to_samples(SEARCH_WINDOW_BITS);
        let mut payloads = Vec::new();

        loop {
            let (from, width) = if self.is_receiving {
                (self.cursor.saturating_sub(slack), 2 * slack + 1)
            } else {
                (self.cursor, search_width)
            };
            if from + width + samples_per_char > self.audio_buffer.len() {
                break; // wait for more audio
            }

            let expected = self.is_receiving.then_some(self.cursor);
            match self.best_character(from, width, expected) {
                Some(c) if c.confidence > self.config.confidence_threshold => {
                    if !self.is_receiving {
                        debug!("signal detected (confidence {:.2})", c.confidence);
                        self.is_receiving = true;
                        self.unconfirmed_lock = Some(c.start);
                    }
                    trace!("byte 0x{:02X} (confidence {:.2})", c.byte, c.confidence);
                    let completed = self.frames.push(c.byte);
                    if !completed.is_empty() {
                        self.unconfirmed_lock = None;
                    }
                    payloads.extend(completed);
                    self.cursor = c.start + samples_per_char;
                }
                _ if self.is_receiving => {
                    // Lost the character grid. Rescan in wide search mode: from just
                    // after where the lock began if it never produced a frame (it may
                    // have been noise hiding the real start), else from here.
                    debug!("signal lost");
                    self.is_receiving = false;
                    self.frames.reset();
                    self.cursor = match self.unconfirmed_lock.take() {
                        Some(start) => start + self.bits_to_samples(1.0),
                        None => from,
                    };
                }
                _ => self.cursor = from + width,
            }
        }

        // Drop audio that no future search can reach.
        let keep_from = match (self.is_receiving, self.unconfirmed_lock) {
            (true, Some(start)) => start.min(self.cursor.saturating_sub(slack)),
            (true, None) => self.cursor.saturating_sub(slack),
            (false, _) => self.cursor,
        };
        let consumed = keep_from.min(self.audio_buffer.len());
        self.audio_buffer.drain(..consumed);
        self.cursor -= consumed;
        if let Some(start) = &mut self.unconfirmed_lock {
            *start -= consumed;
        }

        payloads
    }

    fn reset_state(&mut self) {
        if self.is_receiving {
            debug!("signal reset");
        }
        self.is_receiving = false;
        self.unconfirmed_lock = None;
        self.frames.reset();
    }
}
