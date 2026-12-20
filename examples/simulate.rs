//! Offline channel simulation, no audio hardware needed.
//!
//! Encodes a message, buries it in silence and white noise, feeds the result
//! to the receiver in realistic 10 ms chunks, and reports what came out.
//!
//! ```text
//! cargo run --example simulate -- [message] [noise amplitude, default 0.3]
//! ```

use std::error::Error;

use dev_utils::format::{GREEN, RED, Style, Stylize};
use sonar::modem::{BPSK, FSK, ModemTrait, SAMPLE_RATE};
use sonar::stack::datalink::{CodecTrait, SonarCodec, SonarCodecConfig};

type MakeModem = fn() -> Box<dyn ModemTrait>;

fn main() -> Result<(), Box<dyn Error>> {
    let mut args = std::env::args().skip(1);
    let message = args.next().unwrap_or_else(|| "Hello from sonar!".into());
    let noise: f32 = args.next().map(|n| n.parse()).transpose()?.unwrap_or(0.3);

    let modems: [(&str, MakeModem); 2] = [
        ("FSK", || Box::new(FSK::default())),
        ("BPSK", || Box::new(BPSK::default())),
    ];
    for (name, make) in modems {
        let codec = || SonarCodec::new(make(), SonarCodecConfig::default());
        let mut audio = vec![0.0; SAMPLE_RATE as usize]; // 1 s of silence
        audio.extend(codec().encode(message.as_bytes())?.iter().map(|s| s * 0.5));
        audio.extend(vec![0.0; SAMPLE_RATE as usize / 2]);
        let mut rng = 0x9E37_79B9_7F4A_7C15u64;
        for s in &mut audio {
            rng ^= rng << 13;
            rng ^= rng >> 7;
            rng ^= rng << 17;
            *s += noise * ((rng >> 40) as f32 / (1u64 << 23) as f32 - 1.0);
        }

        let mut rx = codec();
        let received: Vec<_> = audio
            .chunks(SAMPLE_RATE as usize / 100)
            .flat_map(|chunk| rx.decode(chunk))
            .collect();

        let ok = received.iter().any(|p| p == message.as_bytes());
        let verdict = if ok {
            "OK".color(GREEN)
        } else {
            "FAIL".color(RED)
        };
        println!(
            "{} {name:<4} noise {noise:.2} | {:.2} s audio | frames {:?} | CRC rejects {}",
            verdict.style(Style::Bold),
            audio.len() as f32 / SAMPLE_RATE as f32,
            received
                .iter()
                .map(|p| String::from_utf8_lossy(p).into_owned())
                .collect::<Vec<_>>(),
            rx.rejected_frames(),
        );
    }
    Ok(())
}
