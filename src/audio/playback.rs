// src/audio/playback.rs

use std::sync::mpsc;
use std::thread;
use std::time::Duration;

use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use dtp::Result;

/// Plays mono sample buffers on an output device.
pub struct AudioPlayback {
    pub device: cpal::Device,
    pub config: cpal::StreamConfig,
}

impl std::fmt::Debug for AudioPlayback {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("AudioPlayback")
            .field("device", &super::device_name(&self.device))
            .field("config", &self.config)
            .finish()
    }
}

impl AudioPlayback {
    /// Uses the default output device at the default rate.
    pub fn new() -> Result<Self> {
        let device = cpal::default_host()
            .default_output_device()
            .ok_or("no default output device available")?;
        let config = super::stream_config(&device, false, None)?;
        Ok(Self::with_config(device, config))
    }

    /// Uses `device` with an explicit stream configuration.
    pub fn with_config(device: cpal::Device, config: cpal::StreamConfig) -> Self {
        Self { device, config }
    }

    pub fn sample_rate(&self) -> u32 {
        self.config.sample_rate
    }

    /// Plays `samples`, scaled by `volume`, and returns once they have been
    /// heard. They must be generated at [`Self::sample_rate`].
    pub fn play_to_end(&self, samples: &[f32], volume: f32) -> Result<()> {
        let channels = usize::from(self.config.channels.max(1));
        let rate = self.sample_rate() as f32;
        let secs = samples.len() as f32 / rate;
        let mut audio: Vec<f32> = samples.iter().map(|s| s * volume).collect();
        // Trailing silence, so that stopping the stream never cuts the signal.
        audio.resize(audio.len() + self.sample_rate() as usize / 10, 0.0);

        let (done, finished) = mpsc::channel::<Result<Duration>>();
        let failed = done.clone();
        let mut clock = 0;
        let stream = self.device.build_output_stream(
            self.config,
            move |data: &mut [f32], info: &cpal::OutputCallbackInfo| {
                for frame in data.chunks_mut(channels) {
                    frame.fill(audio.get(clock).copied().unwrap_or(0.0));
                    clock += 1;
                }
                if clock >= audio.len() {
                    // What was just written is heard after the device's latency.
                    let time = info.timestamp();
                    let latency = time.playback.saturating_duration_since(time.callback);
                    let written = (data.len() / channels) as f32 / rate;
                    let _ = done.send(Ok(latency + Duration::from_secs_f32(written)));
                }
            },
            move |e| match e.kind() {
                // The stream goes on after these.
                cpal::ErrorKind::Xrun
                | cpal::ErrorKind::RealtimeDenied
                | cpal::ErrorKind::DeviceChanged => {
                    eprintln!("output stream: {e}")
                }
                _ => {
                    let _ = failed.send(Err(e.into()));
                }
            },
            None,
        )?;
        stream.play()?;
        let deadline = Duration::from_secs_f32(secs + 5.0);
        let remaining = finished
            .recv_timeout(deadline)
            .map_err(|_| "the output device stopped playing")??;
        thread::sleep(remaining);
        Ok(())
    }
}
