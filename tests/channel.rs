//! End-to-end tests: encode, pass through a simulated channel, decode.

use sonar::modem::{BPSK, FSK, ModemTrait};
use sonar::stack::datalink::{CodecTrait, MAX_PAYLOAD, SonarCodec, SonarCodecConfig};

const SR: u32 = 48_000;
const MSG: &[u8] = b"Hello, sonar!";

fn fsk() -> Box<dyn ModemTrait> {
    Box::new(FSK::default())
}

fn codec(modem: Box<dyn ModemTrait>) -> SonarCodec {
    SonarCodec::new(modem, SonarCodecConfig::default())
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
fn receive(rx: &mut SonarCodec, audio: &[f32], chunk: usize) -> Vec<Vec<u8>> {
    audio.chunks(chunk).flat_map(|c| rx.decode(c)).collect()
}

#[test]
fn clean_signal_round_trips() {
    let tx = codec(fsk()).encode(MSG).unwrap();
    assert_eq!(codec(fsk()).decode(&tx), vec![MSG.to_vec()]);
}

#[test]
fn keeps_up_after_long_silence() {
    // Regression: the receiver used to consume only 1.5 bits of audio per
    // decode() call while hunting, so silence built an unbounded backlog.
    let tx = codec(fsk()).encode(MSG).unwrap();
    let audio = channel(&tx, 10.0, 0.0, 1);
    let mut rx = codec(fsk());
    for chunk in [480, 1024, 4800] {
        assert_eq!(
            receive(&mut rx, &audio, chunk),
            vec![MSG.to_vec()],
            "chunk {chunk}"
        );
        assert!(
            rx.buffered_samples() < SR as usize / 10,
            "backlog of {} samples with chunk {chunk}",
            rx.buffered_samples()
        );
    }
}

#[test]
fn survives_noise_and_rejects_garbage() {
    let tx = codec(fsk()).encode(MSG).unwrap();
    for seed in 1..=5 {
        let audio = channel(&tx, 2.0, 0.3, seed);
        let frames = receive(&mut codec(fsk()), &audio, 480);
        assert_eq!(frames, vec![MSG.to_vec()], "seed {seed}");
    }
}

#[test]
fn pure_noise_yields_nothing() {
    let audio = channel(&[], 5.0, 0.5, 42);
    assert!(receive(&mut codec(fsk()), &audio, 480).is_empty());
}

#[test]
fn several_frames_back_to_back() {
    let tx_codec = codec(fsk());
    let messages: [&[u8]; 3] = [b"one", &[0u8; 0], &[0xA5; MAX_PAYLOAD]];
    let mut audio = Vec::new();
    for m in messages {
        audio.extend(channel(
            &tx_codec.encode(m).unwrap(),
            0.3,
            0.05,
            m.len() as u64 + 7,
        ));
    }
    let frames = receive(&mut codec(fsk()), &audio, 480);
    assert_eq!(frames, messages.map(<[u8]>::to_vec));
}

#[test]
fn tolerates_sample_clock_mismatch() {
    // The transmitter's clock runs 0.3% fast relative to the receiver.
    let tx_modem = FSK::new(48_144, 1_200.0, 2_400.0, 300);
    let tx = codec(Box::new(tx_modem)).encode(&[b'x'; 64]).unwrap();
    let audio = channel(&tx, 0.5, 0.05, 3);
    assert_eq!(
        receive(&mut codec(fsk()), &audio, 480),
        vec![vec![b'x'; 64]]
    );
}

#[test]
fn fractional_samples_per_bit() {
    // 44.1 kHz at 1200 baud = 36.75 samples per bit.
    let modem = || Box::new(FSK::new(44_100, 2_450.0, 4_900.0, 1_200)) as Box<dyn ModemTrait>;
    let tx = codec(modem()).encode(MSG).unwrap();
    let audio = channel(&tx, 1.0, 0.05, 9);
    assert_eq!(
        receive(&mut codec(modem()), &audio, 441),
        vec![MSG.to_vec()]
    );
}

#[test]
fn bpsk_round_trips() {
    let modem = || Box::new(BPSK::default()) as Box<dyn ModemTrait>;
    let tx = codec(modem()).encode(MSG).unwrap();
    let audio = channel(&tx, 1.0, 0.1, 5);
    assert_eq!(
        receive(&mut codec(modem()), &audio, 480),
        vec![MSG.to_vec()]
    );
}

#[test]
fn oversized_payload_is_an_error() {
    assert!(codec(fsk()).encode(&[0; MAX_PAYLOAD + 1]).is_err());
}

#[test]
fn transmission_length_matches_estimate() {
    let c = codec(fsk());
    let secs = c.encode(MSG).unwrap().len() as f32 / SR as f32;
    assert!((secs - c.transmission_secs(MSG.len())).abs() < 1e-3);
}
