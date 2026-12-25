//! One-line tests for new modems (and [`dtp::testing`]'s for the other parts).

pub use dtp::testing::*;

use dtp::{Link, PhysicalLayer};

use crate::modem::{Modem, Signal};
use crate::phy::SonarPhy;
use crate::simulated::Simulated;

/// Checks that `modem` recognises every symbol it plays at the exact timing,
/// that a receiver finds and tracks its signal at an unknown offset, and that
/// messages survive moderate noise.
pub fn assert_modem(modem: impl Modem) {
    let count = 1usize << modem.bits_per_symbol();
    // Steps of every size, so each symbol follows many different ones.
    let symbols: Vec<u8> = (0..4 * count)
        .map(|i| (i * (i + 1) / 2 % count) as u8)
        .collect();
    let signal = Signal::default();
    let audio = modem.modulate(signal, &symbols);
    assert!(audio.iter().all(|s| s.abs() <= 1.0), "audio out of range");
    let bounds = signal.symbol_bounds().take_while(|b| b.1 <= audio.len());
    let heard: Vec<u8> = bounds
        .map(|(start, end)| modem.detect(signal, &audio[start..end]).value)
        .collect();
    assert_eq!(heard, symbols, "symbols at the exact timing");

    let bytes: Vec<u8> = (0..=255).collect();
    for offset in [0, 1, 37, 1_000] {
        let mut phy = SonarPhy::new(&modem, signal, Default::default());
        let mut audio = vec![0.0; offset];
        audio.extend(phy.transmit(&bytes));
        assert_eq!(phy.receive(&audio), bytes, "offset of {offset} samples");
    }

    let mut link = Link::new(Simulated::new(&modem).noise(0.1));
    for message in ["", "hello", "a longer message, 0123456789"] {
        link.send(message).unwrap();
        let received = link.receive().unwrap();
        assert_eq!(received.len(), 1, "{message:?} arrived as {received:?}");
        assert_eq!(received[0].text(), message);
    }
}
