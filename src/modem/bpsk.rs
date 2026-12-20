use std::f32::consts::{FRAC_PI_2, PI, TAU};

use super::{BAUD_RATE, ModemTrait, SAMPLE_RATE, bit_bounds};

/// Differential binary PSK modem with an in-symbol phase reference.
///
/// Each bit is two half-bit chips of a continuous carrier. A `0` keeps the
/// phase across the two chips; a `1` flips it by π halfway through the bit.
/// The receiver compares the complex correlations of the two halves, so it
/// needs no carrier phase recovery and has no 180° ambiguity. Plain BPSK, which
/// is referenced to an absolute phase, would misread a window shifted by half a
/// carrier cycle as the inverted bits.
///
/// Every bit boundary also advances the phase by π/2. Without it, a window
/// shifted by half a bit (second chip of one bit + first chip of the next)
/// would decode just as well, leaving the receiver two equally good timing
/// grids. With it, such a window sees a 90° change and makes no decision.
///
/// Each chip should span at least one full carrier cycle.
#[derive(Debug, Clone, PartialEq)]
pub struct BPSK {
    sample_rate: u32,
    baud_rate: u32,
    carrier_freq: f32,
}

impl Default for BPSK {
    /// 48 kHz, 300 baud, 1200 Hz carrier (2 cycles per chip).
    fn default() -> Self {
        Self::new(SAMPLE_RATE, 1_200.0, BAUD_RATE)
    }
}

impl BPSK {
    pub fn new(sample_rate: u32, carrier_freq: f32, baud_rate: u32) -> Self {
        assert!(sample_rate > 0 && baud_rate > 0, "rates must be non-zero");
        Self {
            sample_rate,
            baud_rate,
            carrier_freq,
        }
    }

    fn step(&self) -> f32 {
        TAU * self.carrier_freq / self.sample_rate as f32
    }

    /// Complex correlation `(I, Q)` of `samples` with the carrier.
    fn correlate(&self, samples: &[f32]) -> (f32, f32) {
        let step = self.step();
        samples
            .iter()
            .enumerate()
            .fold((0.0, 0.0), |(i, q), (n, &s)| {
                let (sin, cos) = (n as f32 * step).sin_cos();
                (i + s * sin, q + s * cos)
            })
    }
}

impl ModemTrait for BPSK {
    fn sample_rate(&self) -> u32 {
        self.sample_rate
    }

    fn baud_rate(&self) -> u32 {
        self.baud_rate
    }

    fn modulate(&self, bits: &[bool]) -> Vec<f32> {
        let step = self.step();
        let mut signal = Vec::new();
        let mut carrier = 0.0f32;
        let mut offset = 0.0f32; // symbol phase on top of the carrier
        for (&bit, (start, end)) in bits.iter().zip(bit_bounds(self.samples_per_bit())) {
            let half = start + (end - start) / 2;
            let flip = if bit { PI } else { 0.0 };
            for n in start..end {
                let chip = if n >= half { flip } else { 0.0 };
                signal.push((carrier + offset + chip).sin());
                carrier = (carrier + step) % TAU;
            }
            offset = (offset + flip + FRAC_PI_2) % TAU;
        }
        signal
    }

    /// The phase change between the two halves decides the bit: the in-phase
    /// part of `z1 · conj(z2)` is the evidence (negative = flip = `1`) and the
    /// quadrature part is treated as noise. If the quadrature part dominates,
    /// both sides report it (no decision, signal-to-noise ratio 1).
    fn analyze_bit(&self, samples: &[f32]) -> (f32, f32) {
        let (a, b) = samples.split_at(samples.len() / 2);
        let ((i1, q1), (i2, q2)) = (self.correlate(a), self.correlate(b));
        let (n1, n2) = (a.len() as f32, b.len() as f32);
        // Second half's reference starts `n1` samples later: rotate it back.
        let (sin, cos) = (n1 * self.step()).sin_cos();
        let (i2, q2) = (i2 * cos + q2 * sin, q2 * cos - i2 * sin);
        let dot = (i1 * i2 + q1 * q2) / (n1 * n2);
        let cross = (i1 * q2 - q1 * i2) / (n1 * n2);
        let (signal, noise) = (dot * dot, cross * cross);
        if signal <= noise {
            (noise, noise) // no phase decision possible
        } else if dot < 0.0 {
            (signal, noise)
        } else {
            (noise, signal)
        }
    }
}
