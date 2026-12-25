//! The engine seen from another crate: new parts, with nothing to register.

use sonar::prelude::*;
use sonar::testing::assert_modem;

part! {
    /// Four tones, so each symbol carries two bits.
    Modem for Fsk4 { lowest: f32 = 1_200.0, spacing: f32 = 600.0 };

    fn bits_per_symbol(&self) -> usize { 2 }

    fn modulate(&self, signal: Signal, symbols: &[u8]) -> Vec<f32> {
        let mut phase = 0.0f32;
        symbols
            .iter()
            .zip(signal.symbol_bounds())
            .flat_map(|(&s, (start, end))| vec![self.tone(s); end - start])
            .map(|freq| {
                phase = (phase + signal.phase_step(freq)) % std::f32::consts::TAU;
                phase.sin()
            })
            .collect()
    }

    fn detect(&self, signal: Signal, samples: &[f32]) -> Symbol {
        Symbol::strongest((0..4).map(|value| {
            let step = signal.phase_step(self.tone(value));
            let (i, q) = samples.iter().enumerate().fold((0.0, 0.0), |(i, q), (n, s)| {
                let (sin, cos) = (n as f32 * step).sin_cos();
                (i + s * sin, q + s * cos)
            });
            i * i + q * q
        }))
    }
}

impl Fsk4 {
    fn tone(&self, symbol: u8) -> f32 {
        self.lowest + f32::from(symbol) * self.spacing
    }
}

protocol! {
    /// A custom modem in a named protocol.
    Fast { over: Simulated::new(Fsk4::default()).noise(0.2), check: Crc32, fec: Hamming74 }
}

#[test]
fn two_bits_per_symbol() {
    assert_modem(Fsk4::default());
}

#[test]
fn custom_modem_in_a_protocol() {
    let mut link = Fast::open();
    link.send("four tones").unwrap();
    assert_eq!(link.receive().unwrap()[0].text(), "four tones");
}

#[test]
fn modem_chosen_at_runtime() {
    for dbpsk in [false, true] {
        let modem: Box<dyn Modem> = if dbpsk {
            Box::new(Dbpsk::default())
        } else {
            Box::new(Fsk::default())
        };
        let mut link = Link::new(Simulated::new(modem));
        link.send("runtime").unwrap();
        assert_eq!(link.receive().unwrap()[0].text(), "runtime");
    }
}
