// src/audio/playback.rs

use std::error::Error;
use std::sync::Arc;

use cpal::traits::{DeviceTrait, HostTrait};

/// Plays mono sample buffers on an output device.
pub struct AudioPlayback {
    pub device: cpal::Device,
    pub config: cpal::StreamConfig,
}

impl std::fmt::Debug for AudioPlayback {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("AudioPlayback")
            .field("device", &self.device.name().unwrap_or_default())
            .field("config", &self.config)
            .finish()
    }
}

impl AudioPlayback {
    /// Uses the default output device at the default rate.
    pub fn new() -> Result<Self, Box<dyn Error>> {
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
        self.config.sample_rate.0
    }

    /// Builds a stream that plays `samples` once, then silence. The samples
    /// must be generated at [`Self::sample_rate`]. Call `play()` on the stream
    /// and keep it alive for the duration of the audio.
    pub fn transmit(&self, samples: &[f32]) -> Result<cpal::Stream, Box<dyn Error>> {
        self.transmit_with_volume(samples, 1.0)
    }

    /// Like [`Self::transmit`], scaling every sample by `volume`.
    pub fn transmit_with_volume(
        &self,
        samples: &[f32],
        volume: f32,
    ) -> Result<cpal::Stream, Box<dyn Error>> {
        let channels = usize::from(self.config.channels.max(1));
        let samples = Arc::new(samples.to_vec());
        let mut clock = 0usize;
        let stream = self.device.build_output_stream(
            &self.config,
            move |data: &mut [f32], _: &_| {
                for frame in data.chunks_mut(channels) {
                    let value = samples.get(clock).map_or(0.0, |s| s * volume);
                    frame.fill(value);
                    clock += 1;
                }
            },
            |err| eprintln!("output stream error: {err}"),
            None,
        )?;
        Ok(stream)
    }
}
