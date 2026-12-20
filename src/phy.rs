//! The acoustic physical layer: bytes ⇄ audio samples.
//!
//! Every byte is sent like a UART character: one start bit (`0`), eight data
//! bits (least significant first) and one stop bit (`1`), modulated by any
//! [`ModemTrait`]. A transmission is:
//!
//! ```text
//! leader (idle 1s) | one character per byte | trailer (idle 1s)
//! ```
//!
//! The receiver slides a character-sized window over the incoming audio, keeps
//! the best-scoring alignment, then tracks character boundaries. It recovers a
//! raw byte stream: delimiting and checking frames is the job of the layer
//! above, normally [`dtp::datalink::Framer`] (see [`crate::AcousticLink`]).

use dev_utils::{debug, trace};
use dtp::PhysicalLayer;

use crate::modem::{ModemTrait, bit_bounds};

/// Bits per serial character: start + 8 data + stop.
pub const BITS_PER_CHARACTER: usize = 10;
/// Idle (mark) characters sent before the data so the receiver can settle.
pub const LEADER_CHARS: usize = 5;
/// Idle (mark) characters sent after the data so the last stop bit is not cut off.
pub const TRAILER_CHARS: usize = 2;
/// How far around the expected position (in bits) tracking mode looks.
const TRACKING_SLACK_BITS: f32 = 0.25;
/// Width (in bits) of each search step while hunting for a signal.
const SEARCH_WINDOW_BITS: f32 = 1.5;

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct SonarPhyConfig {
    /// Minimum character score accepted as signal. Roughly the ratio between
    /// the winning and losing symbol energies, discounted for inconsistent bits.
    pub confidence_threshold: f32,
    /// Characters a new lock must decode before its bytes are released. A
    /// lock that breaks earlier is treated as noise: its bytes are dropped and
    /// the search resumes just after where it began, in case it hid the real
    /// start of a transmission.
    pub min_lock_chars: usize,
}

impl Default for SonarPhyConfig {
    fn default() -> Self {
        Self {
            confidence_threshold: 4.0,
            min_lock_chars: 3,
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

/// Async-serial characters over a [`ModemTrait`]: a [`PhysicalLayer`] whose
/// symbols are `f32` audio samples at the modem's sample rate.
pub struct SonarPhy {
    modem: Box<dyn ModemTrait>,
    config: SonarPhyConfig,
    audio_buffer: Vec<f32>,
    /// Buffer offset where the next search starts (searching) or where the
    /// next character is expected (tracking).
    cursor: usize,
    is_receiving: bool,
    /// Where the current lock began.
    lock_start: usize,
    /// Bytes of a lock that has not reached `min_lock_chars` yet.
    pending: Vec<u8>,
    confirmed: bool,
}

impl SonarPhy {
    pub fn new(modem: Box<dyn ModemTrait>, config: SonarPhyConfig) -> Self {
        let capacity = modem.sample_rate() as usize;
        Self {
            modem,
            config,
            audio_buffer: Vec::with_capacity(capacity),
            cursor: 0,
            is_receiving: false,
            lock_start: 0,
            pending: Vec::new(),
            confirmed: false,
        }
    }

    pub fn modem(&self) -> &dyn ModemTrait {
        self.modem.as_ref()
    }

    pub fn config(&self) -> SonarPhyConfig {
        self.config
    }

    /// Whether the receiver is currently locked onto a signal.
    pub fn is_receiving(&self) -> bool {
        self.is_receiving
    }

    /// Number of samples received but not yet consumed.
    pub fn buffered_samples(&self) -> usize {
        self.audio_buffer.len()
    }

    /// Audio length in seconds of a transmission of `bytes` bytes.
    pub fn transmission_secs(&self, bytes: usize) -> f32 {
        let chars = LEADER_CHARS + bytes + TRAILER_CHARS;
        (chars * BITS_PER_CHARACTER) as f32 / self.modem.baud_rate() as f32
    }

    /// Forgets any partial reception (buffered audio is kept).
    pub fn reset(&mut self) {
        if self.is_receiving {
            debug!("signal reset");
        }
        self.is_receiving = false;
        self.pending.clear();
        self.confirmed = false;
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

impl PhysicalLayer for SonarPhy {
    type Symbol = f32;

    /// One burst: leader, a character per byte, trailer.
    fn transmit(&mut self, bytes: &[u8]) -> Vec<f32> {
        let idle = |chars: usize| std::iter::repeat_n(true, chars * BITS_PER_CHARACTER);
        let mut bits: Vec<bool> = idle(LEADER_CHARS).collect();
        for &byte in bytes {
            bits.push(false);
            bits.extend((0..8).map(|i| (byte >> i) & 1 == 1));
            bits.push(true);
        }
        bits.extend(idle(TRAILER_CHARS));
        self.modem.modulate(&bits)
    }

    /// Feeds audio (any chunk size); returns the bytes recovered so far.
    fn receive(&mut self, samples: &[f32]) -> Vec<u8> {
        self.audio_buffer.extend_from_slice(samples);
        let samples_per_char = self.samples_per_character();
        let slack = self.bits_to_samples(TRACKING_SLACK_BITS);
        let search_width = self.bits_to_samples(SEARCH_WINDOW_BITS);
        let mut bytes = Vec::new();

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
                        self.lock_start = c.start;
                        self.confirmed = false;
                    }
                    trace!("byte 0x{:02X} (confidence {:.2})", c.byte, c.confidence);
                    if self.confirmed {
                        bytes.push(c.byte);
                    } else {
                        self.pending.push(c.byte);
                        if self.pending.len() >= self.config.min_lock_chars {
                            self.confirmed = true;
                            bytes.append(&mut self.pending);
                        }
                    }
                    self.cursor = c.start + samples_per_char;
                }
                _ if self.is_receiving => {
                    // Lost the character grid; rescan in wide search mode.
                    debug!("signal lost");
                    self.is_receiving = false;
                    self.cursor = if self.confirmed {
                        from
                    } else {
                        // Too short to trust: maybe noise that hid the real start.
                        self.pending.clear();
                        self.lock_start + self.bits_to_samples(1.0)
                    };
                    self.confirmed = false;
                }
                _ => self.cursor = from + width,
            }
        }

        // Drop audio that no future search can reach.
        let keep_from = match (self.is_receiving, self.confirmed) {
            (true, false) => self.lock_start.min(self.cursor.saturating_sub(slack)),
            (true, true) => self.cursor.saturating_sub(slack),
            (false, _) => self.cursor,
        };
        let consumed = keep_from.min(self.audio_buffer.len());
        self.audio_buffer.drain(..consumed);
        self.cursor -= consumed;
        self.lock_start = self.lock_start.saturating_sub(consumed);

        bytes
    }
}
