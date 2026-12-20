//! Lists audio devices and the stream configuration sonar would use for each.
//!
//! ```text
//! cargo run --example devices
//! ```

use std::error::Error;

use cpal::traits::HostTrait;
use dev_utils::format::{BLUE, Style, Stylize};
use sonar::audio::{self, stream_config};

fn main() -> Result<(), Box<dyn Error>> {
    let host = cpal::default_host();
    println!("host: {:?}", host.id());
    for (input, title) in [(true, "Input devices"), (false, "Output devices")] {
        println!("\n{}", title.color(BLUE).style(Style::Bold));
        let devices = if input {
            host.input_devices()?
        } else {
            host.output_devices()?
        };
        for (i, device) in devices.enumerate() {
            let name = audio::device_name(&device);
            match stream_config(&device, input, Some(48_000)) {
                Ok(c) => println!("{i:>3}. {name}  ({} ch @ {} Hz)", c.channels, c.sample_rate),
                Err(e) => println!("{i:>3}. {name}  (unusable: {e})"),
            }
        }
    }
    Ok(())
}
