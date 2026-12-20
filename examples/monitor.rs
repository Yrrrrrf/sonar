//! Live input level meter: check that the microphone hears the transmitter.
//!
//! ```text
//! cargo run --example monitor
//! ```

use std::error::Error;
use std::thread;
use std::time::Duration;

use cpal::traits::{DeviceTrait, StreamTrait};
use sonar::audio::{self, capture::AudioCapture, signal::SignalMonitor};

fn main() -> Result<(), Box<dyn Error>> {
    let device = audio::select_device(true)?;
    let config = audio::stream_config(&device, true, Some(48_000))?;
    println!(
        "monitoring {} @ {} Hz (Ctrl+C to stop)\n",
        device.name()?,
        config.sample_rate.0
    );

    let capture = AudioCapture::with_config(device, config);
    let stream = capture.start_listening()?;
    stream.play()?;

    let mut monitor = SignalMonitor::new(50);
    monitor.print_header();
    loop {
        thread::sleep(Duration::from_millis(50));
        monitor.process_samples(&capture.get_samples());
    }
}
