//! Acoustic modem over real speakers and microphones.
//!
//! Run it on two machines (one TX, one RX), or pick "both" to transmit and
//! listen on the same machine.
//!
//! ```text
//! cargo run --release --example loopback
//! ```

use std::error::Error;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::thread;
use std::time::Duration;

use cpal::traits::StreamTrait;
use dev_utils::{
    app_dt,
    dlog::*,
    format::{CYAN, GREEN, Style, Stylize, YELLOW},
    read_input,
};
use sonar::audio::{self, capture::AudioCapture, playback::AudioPlayback};
use sonar::dtp::datalink::MAX_PAYLOAD;
use sonar::modem::{BAUD_RATE, FSK};
use sonar::phy::SonarPhyConfig;
use sonar::{AcousticLink, acoustic_link};

const FREQ_SPACE: f32 = 1_200.0; // bit 0
const FREQ_MARK: f32 = 2_400.0; // bit 1

fn link(sample_rate: u32) -> AcousticLink {
    let modem = FSK::new(sample_rate, FREQ_SPACE, FREQ_MARK, BAUD_RATE);
    acoustic_link(Box::new(modem), SonarPhyConfig::default())
}

fn main() -> Result<(), Box<dyn Error>> {
    app_dt!(file!());
    set_max_level(Level::Info);
    println!(
        "{}",
        "Sonar acoustic modem".style(Style::Bold).color(YELLOW)
    );
    println!("  1. Transmit (TX)\n  2. Listen (RX)\n  3. Both on this machine");
    match read_input::<u32>(Some("Choice: "))? {
        1 => transmit_loop(open_playback()?),
        2 => listen(open_capture()?, None),
        3 => {
            let capture = open_capture()?;
            let playback = open_playback()?;
            let done = Arc::new(AtomicBool::new(false));
            let flag = Arc::clone(&done);
            let tx = thread::spawn(move || {
                let result = transmit_loop(playback).map_err(|e| e.to_string());
                flag.store(true, Ordering::SeqCst);
                result
            });
            listen(capture, Some(done))?;
            tx.join().map_err(|_| "transmitter panicked")??;
            Ok(())
        }
        _ => Err("invalid choice: pick 1, 2 or 3".into()),
    }
}

fn open_playback() -> Result<AudioPlayback, Box<dyn Error>> {
    let device = audio::select_device(false)?;
    let config = audio::stream_config(&device, false, Some(48_000))?;
    info!(
        "output: {} @ {} Hz",
        audio::device_name(&device),
        config.sample_rate
    );
    Ok(AudioPlayback::with_config(device, config))
}

fn open_capture() -> Result<AudioCapture, Box<dyn Error>> {
    let device = audio::select_device(true)?;
    let config = audio::stream_config(&device, true, Some(48_000))?;
    info!(
        "input: {} @ {} Hz",
        audio::device_name(&device),
        config.sample_rate
    );
    Ok(AudioCapture::with_config(device, config))
}

/// Reads lines and transmits each one; an empty line quits.
fn transmit_loop(playback: AudioPlayback) -> Result<(), Box<dyn Error>> {
    let mut link = link(playback.sample_rate());
    loop {
        let message = read_input::<String>(Some("Message (empty to quit): "))?;
        if message.is_empty() {
            return Ok(());
        }
        let bytes = &message.as_bytes()[..message.len().min(MAX_PAYLOAD)];
        let samples = link.send(bytes)?;
        let secs = samples.len() as f32 / playback.sample_rate() as f32;
        info!("transmitting {} bytes ({secs:.2} s)", bytes.len());
        let stream = playback.transmit(&samples)?;
        stream.play()?;
        thread::sleep(Duration::from_secs_f32(secs + 0.3));
        info!("{}", "sent".color(GREEN));
    }
}

/// Prints every frame received, until `stop` is set (or forever).
fn listen(capture: AudioCapture, stop: Option<Arc<AtomicBool>>) -> Result<(), Box<dyn Error>> {
    let mut link = link(capture.sample_rate());
    let stream = capture.start_listening()?;
    stream.play()?;
    info!("listening... (Ctrl+C to stop)");
    while !stop.as_ref().is_some_and(|s| s.load(Ordering::SeqCst)) {
        let samples = capture.get_samples();
        if samples.is_empty() {
            thread::sleep(Duration::from_millis(10));
            continue;
        }
        for payload in link.receive(&samples) {
            let text = String::from_utf8_lossy(&payload);
            info!("{} {}", "received:".color(GREEN), text.color(CYAN));
        }
    }
    Ok(())
}
