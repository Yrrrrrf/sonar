//! Sends a numbered message on a fixed output every few seconds.
//!
//! ```text
//! cargo run --example beacon -- [output name] [seconds between messages, default 30]
//! ```
//!
//! The setup differs from `chat`'s, so only a link with the same check and
//! correction understands it.

use std::{thread::sleep, time::Duration};

use sonar::prelude::*;

fn main() -> Result<()> {
    let mut args = std::env::args().skip(1);
    let output = args.next().unwrap_or_default(); // empty: the default output
    let seconds = args.next().map_or(Ok(30), |s| s.parse())?;

    let sound = Sound::new(Fsk::default()).output(output).volume(0.6);
    let mut link = Link::new(sound).check(Crc32).fec(Hamming74);

    for n in 1.. {
        link.send(format!("beacon #{n}"))?; // returns when the sound ends
        println!("sent beacon #{n}");
        sleep(Duration::from_secs(seconds));
    }
    Ok(())
}
