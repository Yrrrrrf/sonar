use dtp::{Medium, PhysicalLayer, Result};

use crate::modem::{Modem, Signal};
use crate::phy::SonarPhy;

/// Sound without hardware: transmissions come back at half volume, surrounded
/// by silence and buried in white noise. Noise is the same on every run.
///
/// ```
/// use sonar::prelude::*;
///
/// let mut link = Link::new(Simulated::new(Fsk::default()).noise(0.3));
/// link.send("hello")?;
/// assert_eq!(link.receive()?[0].text(), "hello");
/// # Ok::<(), sonar::Error>(())
/// ```
pub struct Simulated<M> {
    phy: SonarPhy<M>,
    air: Vec<f32>,
    noise: f32,
    rng: u64,
}

impl<M: Modem> Simulated<M> {
    pub fn new(modem: M) -> Self {
        Self {
            phy: SonarPhy::new(modem, Signal::default(), Default::default()),
            air: Vec::new(),
            noise: 0.0,
            rng: 0x9E37_79B9_7F4A_7C15,
        }
    }

    /// Noise amplitude; the signal's is 0.5.
    pub fn noise(mut self, amplitude: f32) -> Self {
        self.noise = amplitude;
        self
    }

    /// Picks another noise sequence.
    pub fn seed(mut self, seed: u64) -> Self {
        self.rng = seed.max(1); // xorshift is stuck at 0
        self
    }

    /// Uniform in `-1.0..1.0` (xorshift64).
    fn random(&mut self) -> f32 {
        self.rng ^= self.rng << 13;
        self.rng ^= self.rng >> 7;
        self.rng ^= self.rng << 17;
        (self.rng >> 40) as f32 / (1u64 << 23) as f32 - 1.0
    }
}

impl<M: Modem> Medium for Simulated<M> {
    fn transmit(&mut self, bytes: &[u8]) -> Result<()> {
        let second = self.phy.signal().sample_rate as usize;
        self.air.resize(self.air.len() + second, 0.0);
        let audio = self.phy.transmit(bytes);
        self.air.extend(audio.iter().map(|s| s * 0.5));
        self.air.resize(self.air.len() + second / 2, 0.0);
        Ok(())
    }

    fn receive(&mut self) -> Result<Vec<u8>> {
        let mut air = std::mem::take(&mut self.air);
        for sample in &mut air {
            *sample += self.noise * self.random();
        }
        let chunk = self.phy.signal().sample_rate as usize / 100; // like a sound card
        Ok(air
            .chunks(chunk)
            .flat_map(|c| self.phy.receive(c))
            .collect())
    }
}
