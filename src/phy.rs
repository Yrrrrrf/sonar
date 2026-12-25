//! The acoustic physical layer: bytes ⇄ audio samples.
//!
//! Every byte is sent like a UART character: a start symbol (the lowest), the
//! eight data bits (least significant first, padded to whole symbols) and a stop
//! symbol (the highest), modulated by any [`Modem`]. A transmission is:
//!
//! ```text
//! leader (idle) | one character per byte | trailer (idle)
//! ```
//!
//! The receiver slides a character-sized window over the incoming audio, keeps
//! the best-scoring alignment, then tracks character boundaries. It recovers a
//! raw byte stream: delimiting and checking frames is the job of the layer
//! above, normally [`dtp::datalink::Framer`] (inside a [`dtp::Link`]).

use dev_utils::{debug, trace};
use dtp::PhysicalLayer;

use crate::modem::{Modem, Signal, Symbol};

/// Idle (stop symbol) characters sent before the data so the receiver can settle.
pub const LEADER_CHARS: usize = 5;
/// Idle characters sent after the data so the last stop symbol is not cut off.
pub const TRAILER_CHARS: usize = 2;
/// How far around the expected position (in symbols) tracking mode looks.
const TRACKING_SLACK: f32 = 0.25;
/// Width (in symbols) of each search step while hunting for a signal.
const SEARCH_WINDOW: f32 = 1.5;

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct SonarPhyConfig {
    /// Minimum character score accepted as signal. Roughly the ratio between
    /// the winning and losing symbol energies, discounted for inconsistent symbols.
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

/// Async-serial characters over a [`Modem`]: a [`PhysicalLayer`] whose symbols
/// are `f32` audio samples at the signal's sample rate.
pub struct SonarPhy<M> {
    modem: M,
    signal: Signal,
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

impl<M: Modem> SonarPhy<M> {
    /// # Panics
    /// If a rate is zero, or the modem's symbols do not carry 1 to 8 bits.
    pub fn new(modem: M, signal: Signal, config: SonarPhyConfig) -> Self {
        assert!(
            signal.sample_rate > 0 && signal.baud > 0,
            "rates must be non-zero"
        );
        assert!(
            (1..=8).contains(&modem.bits_per_symbol()),
            "1 to 8 bits per symbol"
        );
        Self {
            modem,
            signal,
            config,
            audio_buffer: Vec::with_capacity(signal.sample_rate as usize),
            cursor: 0,
            is_receiving: false,
            lock_start: 0,
            pending: Vec::new(),
            confirmed: false,
        }
    }

    pub fn signal(&self) -> Signal {
        self.signal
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
        (chars * self.character_len()) as f32 / self.signal.baud as f32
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
        self.symbols_to_samples(self.character_len() as f32)
    }

    fn symbols_to_samples(&self, symbols: f32) -> usize {
        (self.signal.samples_per_symbol() * symbols).round() as usize
    }

    /// Symbols per character: start, data, stop.
    fn character_len(&self) -> usize {
        1 + 8usize.div_ceil(self.modem.bits_per_symbol()) + 1
    }

    /// The highest symbol: idle and stop. The start symbol is the lowest, 0.
    fn idle_symbol(&self) -> u8 {
        u8::MAX >> (8 - self.modem.bits_per_symbol())
    }

    /// Scores the character that would start at `start`, if it is well formed.
    fn analyze_character(&self, start: usize) -> Option<Character> {
        let audio = &self.audio_buffer[start..start + self.samples_per_character()];
        let detect = |(start, end): (usize, usize)| {
            let samples = &audio[start..end.min(audio.len())];
            self.modem.detect(self.signal, samples)
        };
        let is = |s: &Symbol, value: u8| s.value == value && s.signal > s.noise;
        let len = self.character_len();
        let mut bounds = self.signal.symbol_bounds().take(len);

        // Cheap rejection first: a start symbol and a stop symbol.
        let first = detect(bounds.next()?);
        if !is(&first, 0) {
            return None;
        }
        let last = detect(self.signal.symbol_bounds().nth(len - 1)?);
        if !is(&last, self.idle_symbol()) {
            return None;
        }
        let mut symbols = vec![first];
        symbols.extend(bounds.take(len - 2).map(detect));
        symbols.push(last);

        // Equal symbols should arrive with similar energy.
        let divergence = symbols
            .iter()
            .map(|s| {
                let equal = symbols.iter().filter(|o| o.value == s.value);
                let (sum, n) = equal.fold((0.0, 0.0), |(sum, n), o| (sum + o.signal, n + 1.0));
                let expected = sum / n;
                (s.signal - expected).abs() / (expected + f32::EPSILON)
            })
            .sum::<f32>()
            / len as f32;

        let total = |energy: fn(&Symbol) -> f32| symbols.iter().map(energy).sum::<f32>();
        let snr = total(|s| s.signal) / (total(|s| s.noise) + f32::EPSILON);
        let bits = self.modem.bits_per_symbol();
        let data = &symbols[1..len - 1];
        let byte = (0..8).fold(0, |byte, i| {
            byte | (((data[i / bits].value >> (i % bits)) & 1) << i)
        });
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
        let step = (self.modem.search_step(self.signal).round() as usize).max(1);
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

impl<M: Modem> PhysicalLayer for SonarPhy<M> {
    type Symbol = f32;

    /// One burst: leader, a character per byte, trailer.
    fn transmit(&mut self, bytes: &[u8]) -> Vec<f32> {
        let idle = self.idle_symbol();
        let bits = self.modem.bits_per_symbol();
        let mut symbols = vec![idle; LEADER_CHARS * self.character_len()];
        for &byte in bytes {
            symbols.push(0);
            symbols.extend((0..8).step_by(bits).map(|i| (byte >> i) & idle));
            symbols.push(idle);
        }
        symbols.extend(vec![idle; TRAILER_CHARS * self.character_len()]);
        self.modem.modulate(self.signal, &symbols)
    }

    /// Feeds audio (any chunk size); returns the bytes recovered so far.
    fn receive(&mut self, samples: &[f32]) -> Vec<u8> {
        self.audio_buffer.extend_from_slice(samples);
        let samples_per_char = self.samples_per_character();
        let slack = self.symbols_to_samples(TRACKING_SLACK);
        let search_width = self.symbols_to_samples(SEARCH_WINDOW);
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
                        self.lock_start + self.symbols_to_samples(1.0)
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
