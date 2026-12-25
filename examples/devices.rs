//! Lists the audio devices sonar can use (0 is the system default) and the
//! stream configuration it would pick for each.
//!
//! ```text
//! cargo run --example devices
//! ```

use std::error::Error;

use dev_utils::format::{BLUE, Style, Stylize};
use sonar::audio;

fn main() -> Result<(), Box<dyn Error>> {
    println!("host: {:?}", cpal::default_host().id());
    for (input, title) in [(true, "Input devices"), (false, "Output devices")] {
        println!("\n{}", title.color(BLUE).style(Style::Bold));
        for (i, device) in audio::devices(input)?.iter().enumerate() {
            let config = audio::stream_config(device, input, Some(48_000))?;
            println!(
                "{i:>3}. {}  ({} ch @ {} Hz)",
                audio::device_name(device),
                config.channels,
                config.sample_rate
            );
        }
    }
    Ok(())
}
