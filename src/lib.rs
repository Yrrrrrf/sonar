//! # Sonar
//!
//! Data transfer over sound: speakers and microphones as a modem.
//!
//! - [`modem`]: bits ⇄ audio samples ([`modem::FSK`], [`modem::BPSK`]).
//! - [`stack::datalink`]: payloads ⇄ CRC-checked frames ⇄ serial characters,
//!   with a receiver that finds and tracks the signal ([`stack::datalink::SonarCodec`]).
//! - [`audio`]: playback/capture through `cpal`, and a terminal signal meter.
//!
//! ```
//! use sonar::modem::FSK;
//! use sonar::stack::datalink::{CodecTrait, SonarCodec, SonarCodecConfig};
//!
//! let codec = || SonarCodec::new(Box::new(FSK::default()), SonarCodecConfig::default());
//! let audio = codec().encode(b"hello").unwrap();
//! assert_eq!(codec().decode(&audio), vec![b"hello".to_vec()]);
//! ```

pub mod audio;
pub mod modem;
pub mod stack;
