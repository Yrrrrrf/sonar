use std::f32::consts::TAU;

use super::{Modem, Signal, Symbol};

crate::part! {
    /// Binary FSK (frequency-shift keying): one tone for `0`, another for `1`.
    /// Simple and robust over the air, so it is the usual choice.
    ///
    /// The phase is continuous across symbols, which keeps the spectrum clean.
    /// For best separation, each tone should complete a whole number of cycles
    /// per symbol.
    Modem for Fsk {
        /// Tone of a `0`, in Hz.
        space: f32 = 1_200.0,
        /// Tone of a `1`, in Hz.
        mark: f32 = 2_400.0,
    };

    fn modulate(&self, signal: Signal, symbols: &[u8]) -> Vec<f32> {
        let mut audio = Vec::new();
        let mut phase = 0.0f32;
        for (&symbol, (start, end)) in symbols.iter().zip(signal.symbol_bounds()) {
            let step = signal.phase_step(if symbol == 1 { self.mark } else { self.space });
            for _ in start..end {
                audio.push(phase.sin());
                phase = (phase + step) % TAU;
            }
        }
        audio
    }

    fn detect(&self, signal: Signal, samples: &[f32]) -> Symbol {
        Symbol::strongest([self.space, self.mark].map(|f| tone_power(samples, signal.phase_step(f))))
    }
}

/// Goertzel algorithm: power of one tone in `samples`.
fn tone_power(samples: &[f32], phase_step: f32) -> f32 {
    let coeff = 2.0 * phase_step.cos();
    let (s1, s2) = samples
        .iter()
        .fold((0.0f32, 0.0f32), |(s1, s2), &x| (x + coeff * s1 - s2, s1));
    s1 * s1 + s2 * s2 - coeff * s1 * s2
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::assert_modem;

    #[test]
    fn round_trips() {
        assert_modem(Fsk::default());
        assert_modem(Fsk {
            space: 1_800.0,
            mark: 3_000.0,
        });
    }
}
