//! End-to-end tests: framed payloads over simulated sound, through dtp + sonar.

use sonar::dtp::datalink::{FrameKind, Framer, MAX_PAYLOAD};
use sonar::dtp::{Bytes, DtpError, PhysicalLayer};
use sonar::phy::SonarPhy;
use sonar::prelude::*;

const SR: u32 = 48_000;
const MSG: &[u8] = b"Hello, sonar!";

/// Frames ⇄ audio, without any medium in between.
struct Peer {
    framer: Framer,
    phy: SonarPhy<Box<dyn Modem>>,
}

impl Peer {
    fn new(modem: impl Modem + 'static, signal: Signal) -> Self {
        Self {
            framer: Framer::new(FrameKind::LengthPrefixed),
            phy: SonarPhy::new(Box::new(modem), signal, Default::default()),
        }
    }

    fn send(&mut self, payload: &[u8]) -> Result<Vec<f32>, DtpError> {
        Ok(self.phy.transmit(&self.framer.encode_frame(payload)?))
    }

    fn receive(&mut self, audio: &[f32]) -> Vec<Bytes> {
        self.framer.extend(&self.phy.receive(audio))
    }
}

fn fsk() -> Peer {
    Peer::new(Fsk::default(), Signal::default())
}

/// Deterministic uniform noise in `[-amp, amp]` (xorshift64).
struct Noise(u64);
impl Noise {
    fn next(&mut self, amp: f32) -> f32 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        amp * ((self.0 >> 40) as f32 / (1u64 << 23) as f32 - 1.0)
    }
}

/// `lead` seconds of silence, the transmission at half scale, 0.5 s of tail,
/// plus noise of amplitude `noise`.
fn channel(tx: &[f32], lead: f32, noise: f32, seed: u64) -> Vec<f32> {
    let mut audio = vec![0.0; (lead * SR as f32) as usize];
    audio.extend(tx.iter().map(|s| s * 0.5));
    audio.extend(vec![0.0; SR as usize / 2]);
    let mut rng = Noise(seed);
    audio.iter_mut().for_each(|s| *s += rng.next(noise));
    audio
}

/// Feeds `audio` in `chunk`-sized pieces like a sound card callback.
fn receive(rx: &mut Peer, audio: &[f32], chunk: usize) -> Vec<Vec<u8>> {
    audio
        .chunks(chunk)
        .flat_map(|c| rx.receive(c))
        .map(|p| p.to_vec())
        .collect()
}

#[test]
fn clean_signal_round_trips() {
    let tx = fsk().send(MSG).unwrap();
    assert_eq!(fsk().receive(&tx), [MSG]);
}

#[test]
fn keeps_up_after_long_silence() {
    // Regression: the receiver used to consume only 1.5 bits of audio per
    // receive() call while hunting, so silence built an unbounded backlog.
    let tx = fsk().send(MSG).unwrap();
    let audio = channel(&tx, 10.0, 0.0, 1);
    let mut rx = fsk();
    for chunk in [480, 1024, 4800] {
        assert_eq!(
            receive(&mut rx, &audio, chunk),
            vec![MSG.to_vec()],
            "chunk {chunk}"
        );
        assert!(
            rx.phy.buffered_samples() < SR as usize / 10,
            "backlog of {} samples with chunk {chunk}",
            rx.phy.buffered_samples()
        );
    }
}

#[test]
fn survives_noise_and_rejects_garbage() {
    let tx = fsk().send(MSG).unwrap();
    for seed in 1..=5 {
        let audio = channel(&tx, 2.0, 0.3, seed);
        let frames = receive(&mut fsk(), &audio, 480);
        assert_eq!(frames, vec![MSG.to_vec()], "seed {seed}");
    }
}

#[test]
fn pure_noise_yields_nothing() {
    let audio = channel(&[], 5.0, 0.5, 42);
    assert!(receive(&mut fsk(), &audio, 480).is_empty());
}

#[test]
fn several_frames_back_to_back() {
    let mut tx_link = fsk();
    let messages: [&[u8]; 3] = [b"one", &[0u8; 0], &[0xA5; MAX_PAYLOAD]];
    let mut audio = Vec::new();
    for m in messages {
        audio.extend(channel(
            &tx_link.send(m).unwrap(),
            0.3,
            0.05,
            m.len() as u64 + 7,
        ));
    }
    let frames = receive(&mut fsk(), &audio, 480);
    assert_eq!(frames, messages.map(<[u8]>::to_vec));
}

#[test]
fn tolerates_sample_clock_mismatch() {
    // The transmitter's clock runs 0.3% fast relative to the receiver.
    let fast = Signal {
        sample_rate: 48_144,
        baud: 300,
    };
    let tx = Peer::new(Fsk::default(), fast).send(&[b'x'; 64]).unwrap();
    let audio = channel(&tx, 0.5, 0.05, 3);
    assert_eq!(receive(&mut fsk(), &audio, 480), vec![vec![b'x'; 64]]);
}

#[test]
fn fractional_samples_per_symbol() {
    // 44.1 kHz at 1200 baud = 36.75 samples per symbol.
    let signal = Signal {
        sample_rate: 44_100,
        baud: 1_200,
    };
    let modem = Fsk {
        space: 2_450.0,
        mark: 4_900.0,
    };
    let peer = || Peer::new(modem.clone(), signal);
    let tx = peer().send(MSG).unwrap();
    let audio = channel(&tx, 1.0, 0.05, 9);
    assert_eq!(receive(&mut peer(), &audio, 441), vec![MSG.to_vec()]);
}

#[test]
fn dbpsk_round_trips() {
    let peer = || Peer::new(Dbpsk::default(), Signal::default());
    let tx = peer().send(MSG).unwrap();
    let audio = channel(&tx, 1.0, 0.1, 5);
    assert_eq!(receive(&mut peer(), &audio, 480), vec![MSG.to_vec()]);
}

#[test]
fn oversized_payload_is_an_error() {
    assert!(fsk().send(&[0; MAX_PAYLOAD + 1]).is_err());
}

#[test]
fn transmission_length_matches_estimate() {
    let mut c = fsk();
    let secs = c.send(MSG).unwrap().len() as f32 / SR as f32;
    assert!((secs - c.phy.transmission_secs(c.framer.frame_len(MSG.len()))).abs() < 1e-3);
}
