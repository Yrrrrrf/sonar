//! Modulation: turns symbols into audio and recognises symbols in audio.
//!
//! A [`Modem`] knows nothing about bytes or framing. To add one, create a file
//! here (or in your own crate) and implement the trait, with
//! [`part!`](crate::part) or by hand. [`crate::testing::assert_modem`] tests it.
//!
//! Finding and tracking the signal is the job of [`crate::phy`].

mod dbpsk;
mod fsk;

pub use dbpsk::Dbpsk;
pub use fsk::Fsk;

/// The timing of an audio signal. The sound card decides the sample rate, so
/// it is handed to the modem instead of being one of its parameters.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Signal {
    /// Samples per second.
    pub sample_rate: u32,
    /// Symbols per second.
    pub baud: u32,
}

impl Default for Signal {
    /// 48 kHz, 300 baud.
    fn default() -> Self {
        Self {
            sample_rate: 48_000,
            baud: 300,
        }
    }
}

impl Signal {
    /// Exact (possibly fractional) number of samples per symbol.
    pub fn samples_per_symbol(&self) -> f32 {
        self.sample_rate as f32 / self.baud as f32
    }

    /// Phase advance per sample, in radians, of a tone at `freq` Hz.
    pub fn phase_step(&self, freq: f32) -> f32 {
        std::f32::consts::TAU * freq / self.sample_rate as f32
    }

    /// `(start, end)` sample ranges of consecutive symbols, without end. Each
    /// is rounded on its own, so fractional lengths never accumulate drift.
    pub fn symbol_bounds(self) -> impl Iterator<Item = (usize, usize)> {
        let at = move |i: usize| (i as f32 * self.samples_per_symbol()).round() as usize;
        (0..).map(move |i| (at(i), at(i + 1)))
    }
}

/// A symbol recognised in audio.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Symbol {
    /// Which symbol: below `2^bits_per_symbol`.
    pub value: u8,
    /// Evidence for `value`.
    pub signal: f32,
    /// Evidence against it, in the same unit. Equal to `signal` when no
    /// decision was possible.
    pub noise: f32,
}

impl Symbol {
    /// Picks the strongest candidate, where `energies[v]` is the evidence for
    /// symbol `v`; the runner-up is the noise.
    pub fn strongest(energies: impl IntoIterator<Item = f32>) -> Self {
        let start = Self {
            value: 0,
            signal: 0.0,
            noise: 0.0,
        };
        energies
            .into_iter()
            .zip(0u8..)
            .fold(start, |best, (energy, value)| {
                if energy > best.signal {
                    Self {
                        value,
                        signal: energy,
                        noise: best.signal,
                    }
                } else {
                    Self {
                        noise: best.noise.max(energy),
                        ..best
                    }
                }
            })
    }

    /// Ratio of evidence for and against (1 = no decision).
    pub fn confidence(&self) -> f32 {
        self.signal / (self.noise + f32::EPSILON)
    }
}

/// A modulation scheme.
pub trait Modem {
    /// Bits each symbol carries, 1 to 8: there are `2^bits` symbols.
    fn bits_per_symbol(&self) -> usize {
        1
    }

    /// Audio in `[-1.0, 1.0]` for `symbols`, on [`Signal::symbol_bounds`].
    fn modulate(&self, signal: Signal, symbols: &[u8]) -> Vec<f32>;

    /// The symbol in `samples`, which span one symbol.
    fn detect(&self, signal: Signal, samples: &[f32]) -> Symbol;

    /// Coarsest offset (in samples) the receiver may step by while hunting for
    /// a signal; it refines around the best hit. Default: 1/8 symbol.
    fn search_step(&self, signal: Signal) -> f32 {
        signal.samples_per_symbol() / 8.0
    }
}

/// Lets borrowed, shared and boxed (`Box<dyn Modem>`) modems be modems.
macro_rules! forward_modem {
    ($($pointer:ty),*) => {$(
        impl<T: Modem + ?Sized> Modem for $pointer {
            fn bits_per_symbol(&self) -> usize {
                (**self).bits_per_symbol()
            }
            fn modulate(&self, signal: Signal, symbols: &[u8]) -> Vec<f32> {
                (**self).modulate(signal, symbols)
            }
            fn detect(&self, signal: Signal, samples: &[f32]) -> Symbol {
                (**self).detect(signal, samples)
            }
            fn search_step(&self, signal: Signal) -> f32 {
                (**self).search_step(signal)
            }
        }
    )*};
}
forward_modem!(&T, Box<T>, std::sync::Arc<T>);

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn symbol_bounds_do_not_drift() {
        // 44_100 / 1_200 = 36.75 samples per symbol.
        let signal = Signal {
            sample_rate: 44_100,
            baud: 1_200,
        };
        let (_, end) = signal.symbol_bounds().nth(399).unwrap();
        assert_eq!(end, 14_700); // exactly 400 * 36.75
    }

    #[test]
    fn strongest_symbol_wins() {
        let s = Symbol::strongest([1.0, 5.0, 2.0]);
        assert_eq!((s.value, s.signal, s.noise), (1, 5.0, 2.0));
        assert!(Symbol::strongest([3.0, 3.0]).confidence() <= 1.0);
    }
}
