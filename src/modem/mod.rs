//! Modulation layer: turns bits into audio samples and measures bits in audio.
//!
//! A modem knows nothing about bytes or framing. It only maps a bit stream onto
//! a waveform ([`ModemTrait::modulate`]) and, given one bit's worth of audio,
//! reports how strongly each symbol is present ([`ModemTrait::analyze_bit`]).
//! Byte framing and synchronisation live in [`crate::stack::datalink`].

pub mod bpsk;
pub mod fsk;

pub use bpsk::BPSK;
pub use fsk::FSK;

/// Default sample rate used by the modems' `Default` implementations.
pub const SAMPLE_RATE: u32 = 48_000;
/// Default symbol rate used by the modems' `Default` implementations.
pub const BAUD_RATE: u32 = 300;

/// A binary modem: one symbol per bit.
pub trait ModemTrait: Send {
    /// Sample rate (Hz) the modem generates and expects.
    fn sample_rate(&self) -> u32;

    /// Symbol rate (bits per second).
    fn baud_rate(&self) -> u32;

    /// Exact (possibly fractional) number of samples per bit.
    fn samples_per_bit(&self) -> f32 {
        self.sample_rate() as f32 / self.baud_rate() as f32
    }

    /// Coarsest offset (in samples) the receiver may step by while searching
    /// for character alignment; it refines around the best coarse hit. Default:
    /// an eighth of a bit.
    fn search_step(&self) -> f32 {
        self.samples_per_bit() / 8.0
    }

    /// Encodes bits into audio samples in the range `[-1.0, 1.0]`.
    ///
    /// Bit `i` occupies samples `round(i * spb) .. round((i + 1) * spb)`, so a
    /// fractional `samples_per_bit` never accumulates timing drift.
    fn modulate(&self, bits: &[bool]) -> Vec<f32>;

    /// Measures one bit's worth of audio.
    ///
    /// Returns `(mark, space)`: the evidence for a `1` and for a `0`. The bit is
    /// `mark > space`; the ratio between them is a signal-quality estimate.
    fn analyze_bit(&self, samples: &[f32]) -> (f32, f32);

    /// Naive demodulation: slices the samples on the ideal bit grid starting at
    /// sample 0. Useful for tests; real receivers should use
    /// [`crate::stack::datalink::SonarCodec`], which searches for alignment.
    fn demodulate(&self, samples: &[f32]) -> Vec<bool> {
        bit_bounds(self.samples_per_bit())
            .take_while(|&(_, end)| end <= samples.len())
            .map(|(start, end)| {
                let (mark, space) = self.analyze_bit(&samples[start..end]);
                mark > space
            })
            .collect()
    }
}

/// Infinite iterator over `(start, end)` sample ranges of consecutive bits.
pub fn bit_bounds(samples_per_bit: f32) -> impl Iterator<Item = (usize, usize)> {
    (0usize..).map(move |i| {
        let start = (i as f32 * samples_per_bit).round() as usize;
        let end = ((i + 1) as f32 * samples_per_bit).round() as usize;
        (start, end)
    })
}

/// Expands bytes into bits, least significant bit first (UART order).
pub fn bytes_to_bits(bytes: &[u8]) -> Vec<bool> {
    bytes
        .iter()
        .flat_map(|&b| (0..8).map(move |i| (b >> i) & 1 == 1))
        .collect()
}

/// Packs bits (least significant bit first) back into bytes. Trailing bits that
/// do not fill a whole byte are ignored.
pub fn bits_to_bytes(bits: &[bool]) -> Vec<u8> {
    bits.as_chunks::<8>()
        .0
        .iter()
        .map(|chunk| {
            chunk
                .iter()
                .enumerate()
                .fold(0u8, |acc, (i, &bit)| acc | (u8::from(bit) << i))
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bit_packing_round_trips() {
        let data = [0x00, 0xFF, 0xA5, 0x01, 0x80];
        let bits = bytes_to_bits(&data);
        assert_eq!(bits.len(), 40);
        assert!(bits[16] && !bits[17]); // 0xA5 = 1010_0101, LSB first
        assert_eq!(bits_to_bytes(&bits), data);
    }

    #[test]
    fn bit_bounds_do_not_drift() {
        // 44_100 / 1_200 = 36.75 samples per bit.
        let (_, end) = bit_bounds(36.75).nth(399).unwrap();
        assert_eq!(end, 14_700); // exactly 400 * 36.75
    }

    #[test]
    fn modems_round_trip_on_the_bit_grid() {
        let bits = bytes_to_bits(b"sonar");
        let modems: [Box<dyn ModemTrait>; 3] = [
            Box::new(FSK::default()),
            Box::new(FSK::new(44_100, 1_200.0, 2_400.0, 1_200)),
            Box::new(BPSK::default()),
        ];
        for modem in modems {
            let signal = modem.modulate(&bits);
            assert_eq!(modem.demodulate(&signal), bits);
        }
    }
}
