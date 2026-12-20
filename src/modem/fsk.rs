use std::f32::consts::TAU;

use super::{BAUD_RATE, ModemTrait, SAMPLE_RATE, bit_bounds};

/// Binary FSK (frequency-shift keying) modem.
///
/// A `1` (mark) is a tone at `freq_mark`, a `0` (space) a tone at
/// `freq_space`. The phase is continuous across bit boundaries, which keeps the
/// spectrum clean. Detection uses the Goertzel algorithm, so for best
/// separation each tone should complete a whole number of cycles per bit.
#[derive(Debug, Clone, PartialEq)]
pub struct FSK {
    sample_rate: u32,
    baud_rate: u32,
    freq_space: f32,
    freq_mark: f32,
}

impl Default for FSK {
    /// 48 kHz, 300 baud, space 1200 Hz, mark 2400 Hz.
    fn default() -> Self {
        Self::new(SAMPLE_RATE, 1_200.0, 2_400.0, BAUD_RATE)
    }
}

impl FSK {
    pub fn new(sample_rate: u32, freq_space: f32, freq_mark: f32, baud_rate: u32) -> Self {
        assert!(sample_rate > 0 && baud_rate > 0, "rates must be non-zero");
        Self {
            sample_rate,
            baud_rate,
            freq_space,
            freq_mark,
        }
    }

    /// Goertzel power of `target_freq` in `samples`.
    fn goertzel(&self, samples: &[f32], target_freq: f32) -> f32 {
        let omega = TAU * target_freq / self.sample_rate as f32;
        let coeff = 2.0 * omega.cos();
        let (mut s1, mut s2) = (0.0f32, 0.0f32);
        for &sample in samples {
            let s0 = sample + coeff * s1 - s2;
            s2 = s1;
            s1 = s0;
        }
        s1 * s1 + s2 * s2 - coeff * s1 * s2
    }
}

impl ModemTrait for FSK {
    fn sample_rate(&self) -> u32 {
        self.sample_rate
    }

    fn baud_rate(&self) -> u32 {
        self.baud_rate
    }

    fn modulate(&self, bits: &[bool]) -> Vec<f32> {
        let spb = self.samples_per_bit();
        let mut signal = Vec::with_capacity((bits.len() as f32 * spb).ceil() as usize);
        let mut phase = 0.0f32;
        for (&bit, (start, end)) in bits.iter().zip(bit_bounds(spb)) {
            let freq = if bit { self.freq_mark } else { self.freq_space };
            let step = TAU * freq / self.sample_rate as f32;
            for _ in start..end {
                signal.push(phase.sin());
                phase = (phase + step) % TAU;
            }
        }
        signal
    }

    fn analyze_bit(&self, samples: &[f32]) -> (f32, f32) {
        (
            self.goertzel(samples, self.freq_mark),
            self.goertzel(samples, self.freq_space),
        )
    }
}
