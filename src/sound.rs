use std::sync::Arc;
use std::thread;
use std::time::{Duration, Instant};

use cpal::traits::StreamTrait;
use dtp::{Medium, PhysicalLayer, Result};

use crate::audio::{self, capture::AudioCapture, playback::AudioPlayback};
use crate::modem::{Modem, Signal};
use crate::phy::SonarPhy;

/// Real speakers and microphones.
///
/// Uses the system's default devices unless told otherwise. Each one is opened
/// the first time it is needed, so a program that only sends never touches the
/// microphone. One end should talk at a time: a device hears itself too.
///
/// ```no_run
/// use sonar::prelude::*;
///
/// let sound = Sound::new(Fsk::default()).output("USB Speaker").volume(0.6);
/// Link::new(sound).send("hello")?;
/// # Ok::<(), sonar::Error>(())
/// ```
pub struct Sound<M> {
    modem: Arc<M>,
    baud: u32,
    volume: f32,
    input: Option<String>,
    output: Option<String>,
    speaker: Option<(AudioPlayback, SonarPhy<Arc<M>>)>,
    microphone: Option<(AudioCapture, cpal::Stream, SonarPhy<Arc<M>>)>,
}

impl<M: Modem> Sound<M> {
    pub fn new(modem: M) -> Self {
        Self {
            modem: Arc::new(modem),
            baud: Signal::default().baud,
            volume: 1.0,
            input: None,
            output: None,
            speaker: None,
            microphone: None,
        }
    }

    /// Symbols per second (default 300). Both ends must agree.
    pub fn baud(mut self, baud: u32) -> Self {
        self.baud = baud;
        self
    }

    /// Playback volume, `0.0` to `1.0` (default).
    pub fn volume(mut self, volume: f32) -> Self {
        self.volume = volume;
        self
    }

    /// Listens on the first input whose name contains `name`, ignoring case.
    /// If there is none, warns and uses the system default.
    pub fn input(mut self, name: impl Into<String>) -> Self {
        self.input = Some(name.into());
        self
    }

    /// Plays on the first output whose name contains `name`, ignoring case. If
    /// there is none, warns and uses the system default.
    pub fn output(mut self, name: impl Into<String>) -> Self {
        self.output = Some(name.into());
        self
    }

    fn phy(&self, sample_rate: u32) -> SonarPhy<Arc<M>> {
        let signal = Signal {
            sample_rate,
            baud: self.baud,
        };
        SonarPhy::new(Arc::clone(&self.modem), signal, Default::default())
    }

    fn open_speaker(&self) -> Result<(AudioPlayback, SonarPhy<Arc<M>>)> {
        let device = audio::find_device(false, self.output.as_deref())?;
        let config = audio::stream_config(&device, false, Some(48_000))?;
        let playback = AudioPlayback::with_config(device, config);
        let phy = self.phy(playback.sample_rate());
        Ok((playback, phy))
    }

    fn open_microphone(&self) -> Result<(AudioCapture, cpal::Stream, SonarPhy<Arc<M>>)> {
        let device = audio::find_device(true, self.input.as_deref())?;
        let config = audio::stream_config(&device, true, Some(48_000))?;
        let capture = AudioCapture::with_config(device, config);
        let stream = capture.start_listening()?;
        stream.play()?;
        wait_until_settled(&capture);
        eprintln!("listening on {}", audio::device_name(&capture.device));
        let phy = self.phy(capture.sample_rate());
        Ok((capture, stream, phy))
    }
}

/// Some microphones start with a large offset that takes about two seconds to
/// fade, and hide any signal meanwhile. Discards audio until the average level
/// has stayed near zero for 0.3 s (3 s at most).
fn wait_until_settled(capture: &AudioCapture) {
    let start = Instant::now();
    let mut settled = 0;
    while settled < 3 && start.elapsed() < Duration::from_secs(3) {
        thread::sleep(Duration::from_millis(100));
        let samples = capture.get_samples();
        if samples.is_empty() {
            continue;
        }
        let mean = samples.iter().sum::<f32>() / samples.len() as f32;
        settled = if mean.abs() < 0.1 { settled + 1 } else { 0 };
    }
}

impl<M: Modem> Medium for Sound<M> {
    fn transmit(&mut self, bytes: &[u8]) -> Result<()> {
        if self.speaker.is_none() {
            self.speaker = Some(self.open_speaker()?);
        }
        let volume = self.volume;
        let (playback, phy) = self.speaker.as_mut().ok_or("speaker not open")?;
        playback.play_to_end(&phy.transmit(bytes), volume)
    }

    fn receive(&mut self) -> Result<Vec<u8>> {
        if self.microphone.is_none() {
            self.microphone = Some(self.open_microphone()?);
        }
        let (capture, _, phy) = self.microphone.as_mut().ok_or("microphone not open")?;
        Ok(phy.receive(&capture.get_samples()))
    }
}
