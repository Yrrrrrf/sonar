use std::f32::consts::{FRAC_PI_2, PI, TAU};

use super::{Modem, Signal, Symbol};

crate::part! {
    /// Differential binary PSK with a phase reference inside each symbol. Uses
    /// a single carrier, so it fits in a narrow band.
    ///
    /// Each symbol is two half-symbol chips. A `0` keeps the phase across the
    /// two chips; a `1` flips it by π. The receiver compares the two halves, so
    /// it needs no carrier phase recovery and has no 180° ambiguity. Plain
    /// BPSK, which is referenced to an absolute phase, would misread a window
    /// shifted by half a carrier cycle as the inverted bits.
    ///
    /// Every symbol boundary also advances the phase by π/2. Without it, a
    /// window shifted by half a symbol would decode just as well, leaving the
    /// receiver two equally good timing grids. With it, such a window sees a
    /// 90° change and makes no decision.
    Modem for Dbpsk {
        /// In Hz. A chip should span at least one full cycle.
        carrier: f32 = 1_200.0,
    };

    fn modulate(&self, signal: Signal, symbols: &[u8]) -> Vec<f32> {
        let step = signal.phase_step(self.carrier);
        let mut audio = Vec::new();
        let mut carrier = 0.0f32;
        let mut offset = 0.0f32; // symbol phase on top of the carrier
        for (&symbol, (start, end)) in symbols.iter().zip(signal.symbol_bounds()) {
            let half = start + (end - start) / 2;
            let flip = if symbol == 1 { PI } else { 0.0 };
            for n in start..end {
                let chip = if n >= half { flip } else { 0.0 };
                audio.push((carrier + offset + chip).sin());
                carrier = (carrier + step) % TAU;
            }
            offset = (offset + flip + FRAC_PI_2) % TAU;
        }
        audio
    }

    /// The phase change between the two halves decides: the in-phase part of
    /// `z1 · conj(z2)` is the evidence (negative = flip = `1`) and the
    /// quadrature part is noise. If the latter dominates, there is no decision.
    fn detect(&self, signal: Signal, samples: &[f32]) -> Symbol {
        let step = signal.phase_step(self.carrier);
        let (a, b) = samples.split_at(samples.len() / 2);
        let ((i1, q1), (i2, q2)) = (correlate(a, step), correlate(b, step));
        let (n1, n2) = (a.len() as f32, b.len() as f32);
        // The second half's reference starts `n1` samples later: rotate it back.
        let (sin, cos) = (n1 * step).sin_cos();
        let (i2, q2) = (i2 * cos + q2 * sin, q2 * cos - i2 * sin);
        let dot = (i1 * i2 + q1 * q2) / (n1 * n2);
        let cross = (i1 * q2 - q1 * i2) / (n1 * n2);
        let noise = cross * cross;
        Symbol {
            value: u8::from(dot < 0.0),
            signal: (dot * dot).max(noise),
            noise,
        }
    }
}

/// Complex correlation `(I, Q)` of `samples` with a carrier.
fn correlate(samples: &[f32], phase_step: f32) -> (f32, f32) {
    samples
        .iter()
        .enumerate()
        .fold((0.0, 0.0), |(i, q), (n, &s)| {
            let (sin, cos) = (n as f32 * phase_step).sin_cos();
            (i + s * sin, q + s * cos)
        })
}

#[cfg(test)]
mod tests {
    #[test]
    fn round_trips() {
        crate::testing::assert_modem(super::Dbpsk::default());
    }
}
