//! Every modem over a noisy simulated room; no audio hardware needed.
//!
//! ```text
//! cargo run --example simulate -- [message] [noise amplitude, default 0.3]
//! ```

use sonar::prelude::*;

fn main() -> Result<()> {
    let mut args = std::env::args().skip(1);
    let message = args.next().unwrap_or_else(|| "Hello from sonar!".into());
    let noise = args.next().map_or(Ok(0.3), |n| n.parse())?;

    try_modem("fsk", Fsk::default(), &message, noise)?;
    try_modem("dbpsk", Dbpsk::default(), &message, noise)
}

fn try_modem(name: &str, modem: impl Modem, message: &str, noise: f32) -> Result<()> {
    let mut link = Link::new(Simulated::new(modem).noise(noise));
    link.send(message)?;
    println!("{name:<6} noise {noise:.2} → {:?}", link.receive()?);
    Ok(())
}
