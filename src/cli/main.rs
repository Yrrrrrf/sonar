//! `sonar <message>` plays a message; `sonar` alone listens for them.

use sonar::prelude::*;

protocol! {
    /// Both ends run this program, so they always agree on the setup.
    Chat { over: Sound::new(Fsk::default()) }
}

fn main() -> Result<()> {
    let mut link = Chat::open();
    match std::env::args().nth(1) {
        Some(message) => link.send(message),
        None => link.listen(|message| println!("{}", message.text())),
    }
}
