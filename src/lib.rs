//! # Sonar
//!
//! Data transfer over sound: speakers and microphones as a modem.
//!
//! ```
//! use sonar::prelude::*;
//!
//! // `Simulated` needs no hardware; `Sound` uses real speakers and microphones.
//! let mut link = Link::new(Simulated::new(Fsk::default()));
//! link.send("hello")?;
//! assert_eq!(link.receive()?[0].text(), "hello");
//! # Ok::<(), sonar::Error>(())
//! ```
//!
//! Every part is a trait, so any of them can be swapped or written by you:
//!
//! | part             | trait              | included                                      |
//! | ---------------- | ------------------ | --------------------------------------------- |
//! | modulation       | [`modem::Modem`]   | [`modem::Fsk`], [`modem::Dbpsk`]              |
//! | medium           | [`dtp::Medium`]    | [`Sound`], [`Simulated`], [`dtp::Loopback`]   |
//! | error detection  | [`dtp::Check`]     | [`dtp::check`]                                |
//! | error correction | [`dtp::Fec`]       | [`dtp::fec`]                                  |
//!
//! Sonar provides the acoustic half and re-exports [`dtp`], which provides the
//! rest. Underneath, [`phy::SonarPhy`] converts bytes ⇄ audio without any I/O,
//! and [`audio`] talks to the sound card.
//!
//! ## Your own modulation
//!
//! ```
//! use sonar::prelude::*;
//!
//! part! {
//!     /// On-off keying: a tone for `1`, a quiet one for `0`.
//!     Modem for Ook { tone: f32 = 2_400.0 };
//!
//!     fn modulate(&self, signal: Signal, symbols: &[u8]) -> Vec<f32> {
//!         let step = signal.phase_step(self.tone);
//!         symbols.iter().zip(signal.symbol_bounds())
//!             .flat_map(|(&s, (start, end))| (start..end).map(move |n| {
//!                 (n as f32 * step).sin() * if s == 1 { 1.0 } else { 0.2 }
//!             }))
//!             .collect()
//!     }
//!
//!     fn detect(&self, _: Signal, samples: &[f32]) -> Symbol {
//!         let power = samples.iter().map(|s| s * s).sum::<f32>() / samples.len() as f32;
//!         Symbol::strongest([0.1, power])
//!     }
//! }
//!
//! // Nothing to register: use it anywhere a modem goes.
//! let link = Link::new(Sound::new(Ook::default()));
//! ```

pub mod audio;
pub mod modem;
pub mod phy;
pub mod testing;

mod simulated;
mod sound;

pub use dtp::{self, Error, Result, crc, part, protocol};
pub use simulated::Simulated;
pub use sound::Sound;

/// Everything needed to build, use and extend a [`dtp::Link`] over sound.
pub mod prelude {
    pub use crate::modem::{Dbpsk, Fsk, Modem, Signal, Symbol};
    pub use crate::{Simulated, Sound};
    pub use dtp::prelude::*;
}
