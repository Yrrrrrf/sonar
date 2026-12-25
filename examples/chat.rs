//! Sends a message through the speaker, or listens for them.
//!
//! ```text
//! cargo run --example chat              # listen
//! cargo run --example chat -- "hello"   # send, from another terminal or machine
//! ```

use sonar::prelude::*;

fn main() -> Result<()> {
    let mut link = Link::new(Sound::new(Fsk::default())); // default devices, CRC-16
    match std::env::args().nth(1) {
        Some(text) => link.send(text),
        None => link.listen(|message| println!("{}", message.text())),
    }
}
