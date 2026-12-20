// src/audio/capture.rs

use std::error::Error;
use std::sync::{Arc, Mutex};

use cpal::traits::{DeviceTrait, HostTrait};

/// Records audio from an input device into a shared mono buffer.
pub struct AudioCapture {
    pub device: cpal::Device,
    pub config: cpal::StreamConfig,
    samples: Arc<Mutex<Vec<f32>>>,
}

impl std::fmt::Debug for AudioCapture {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("AudioCapture")
            .field("device", &self.device.name().unwrap_or_default())
            .field("config", &self.config)
            .finish()
    }
}

impl AudioCapture {
    /// Uses the default input device at the default rate.
    pub fn new() -> Result<Self, Box<dyn Error>> {
        let device = cpal::default_host()
            .default_input_device()
            .ok_or("no default input device available")?;
        let config = super::stream_config(&device, true, None)?;
        Ok(Self::with_config(device, config))
    }

    /// Uses `device` with an explicit stream configuration.
    pub fn with_config(device: cpal::Device, config: cpal::StreamConfig) -> Self {
        Self {
            device,
            config,
            samples: Arc::new(Mutex::new(Vec::new())),
        }
    }

    pub fn sample_rate(&self) -> u32 {
        self.config.sample_rate.0
    }

    /// Builds the input stream. Call `play()` on it to start recording; the
    /// recording stops when the stream is dropped.
    ///
    /// Multi-channel input is averaged down to mono.
    pub fn start_listening(&self) -> Result<cpal::Stream, Box<dyn Error>> {
        let samples = Arc::clone(&self.samples);
        let channels = usize::from(self.config.channels.max(1));
        let stream = self.device.build_input_stream(
            &self.config,
            move |data: &[f32], _: &_| {
                let mut buf = samples.lock().unwrap_or_else(|e| e.into_inner());
                buf.extend(
                    data.chunks(channels)
                        .map(|frame| frame.iter().sum::<f32>() / frame.len() as f32),
                );
            },
            |err| eprintln!("input stream error: {err}"),
            None,
        )?;
        Ok(stream)
    }

    /// Takes every sample recorded since the previous call.
    pub fn get_samples(&self) -> Vec<f32> {
        std::mem::take(&mut *self.samples.lock().unwrap_or_else(|e| e.into_inner()))
    }
}
