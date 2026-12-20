//! # Sonar
//!
//! Data transfer over sound: speakers and microphones as a modem.
//!
//! Sonar is the **physical layer** of a [`dtp`] stack, which it re-exports:
//!
//! - [`modem`]: bits ⇄ audio samples ([`modem::FSK`], [`modem::BPSK`]).
//! - [`phy`]: bytes ⇄ audio as async-serial characters, with a receiver that
//!   finds and tracks the signal ([`phy::SonarPhy`], a [`dtp::PhysicalLayer`]).
//! - [`audio`]: playback/capture through `cpal`, and a terminal signal meter.
//!
//! Framing, fragmentation and reliable delivery come from [`dtp`].
//! [`AcousticLink`] is the usual pairing: CRC-checked frames over sound.
//!
//! ```
//! use sonar::modem::FSK;
//! use sonar::phy::SonarPhyConfig;
//!
//! let link = || sonar::acoustic_link(Box::new(FSK::default()), SonarPhyConfig::default());
//! let audio = link().send(b"hello").unwrap(); // f32 samples at 48 kHz
//! assert_eq!(link().receive(&audio), [&b"hello"[..]]);
//! ```

pub mod audio;
pub mod modem;
pub mod phy;

pub use dtp;

use dtp::datalink::{FrameKind, Framer};

use crate::modem::ModemTrait;
use crate::phy::{SonarPhy, SonarPhyConfig};

/// Frame format used over sound: a 2-byte sync word, a length byte and a CRC
/// ([`FrameKind::LengthPrefixed`]). The sync word makes noise much less likely
/// to look like the start of a frame than a single flag byte would.
pub const FRAME_KIND: FrameKind = FrameKind::LengthPrefixed;

/// CRC-checked frames ([`dtp::datalink::Framer`]) over sound ([`SonarPhy`]).
/// `send` takes a payload of up to [`dtp::datalink::MAX_PAYLOAD`] bytes and
/// returns audio; `receive` takes audio and returns verified payloads.
pub type AcousticLink = dtp::Link<Framer, SonarPhy>;

/// Builds an [`AcousticLink`] on `modem`.
pub fn acoustic_link(modem: Box<dyn ModemTrait>, config: SonarPhyConfig) -> AcousticLink {
    dtp::Link::new(Framer::new(FRAME_KIND), SonarPhy::new(modem, config))
}
