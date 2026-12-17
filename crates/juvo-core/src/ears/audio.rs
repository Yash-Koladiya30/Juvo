use std::time::Duration;

/// Every part of Juvo that hears works on 16 kHz mono audio.
pub const SAMPLE_RATE: u32 = 16_000;

/// What the user said while holding the key.
#[derive(Clone, Default, PartialEq)]
pub struct Utterance {
    samples: Vec<f32>,
}

impl Utterance {
    pub fn new(samples: Vec<f32>) -> Self {
        Self { samples }
    }

    /// 16 kHz mono, -1.0..=1.0.
    pub fn samples(&self) -> &[f32] {
        &self.samples
    }

    pub fn push(&mut self, samples: &[f32]) {
        self.samples.extend_from_slice(samples);
    }

    pub fn is_empty(&self) -> bool {
        self.samples.is_empty()
    }

    pub fn duration(&self) -> Duration {
        Duration::from_secs_f64(self.samples.len() as f64 / f64::from(SAMPLE_RATE))
    }
}

impl std::fmt::Debug for Utterance {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        // Never print audio.
        write!(f, "Utterance({:.1?})", self.duration())
    }
}

/// How loud `samples` are, from 0.0 (quiet room) to 1.0 (loud speech), on a
/// scale that follows hearing. For the waveform in the bar.
pub fn level(samples: &[f32]) -> f32 {
    const QUIET_DB: f32 = -50.0;
    const LOUD_DB: f32 = -10.0;
    if samples.is_empty() {
        return 0.0;
    }
    let mean = samples.iter().map(|s| s * s).sum::<f32>() / samples.len() as f32;
    let db = 10.0 * mean.max(1e-10).log10();
    ((db - QUIET_DB) / (LOUD_DB - QUIET_DB)).clamp(0.0, 1.0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn duration_counts_samples() {
        let mut u = Utterance::default();
        assert!(u.is_empty());
        u.push(&vec![0.0; 8_000]);
        u.push(&vec![0.0; 16_000]);
        assert_eq!(u.duration(), Duration::from_millis(1500));
    }

    #[test]
    fn debug_hides_audio() {
        let u = Utterance::new(vec![0.123_456; 16_000]);
        assert_eq!(format!("{u:?}"), "Utterance(1.0s)");
    }

    #[test]
    fn level_follows_loudness() {
        assert_eq!(level(&[]), 0.0);
        assert_eq!(level(&[0.0; 100]), 0.0);
        let soft = level(&[0.01; 100]);
        let loud = level(&[0.2; 100]);
        assert!(0.0 < soft && soft < loud && loud < 1.0, "{soft} {loud}");
        assert_eq!(level(&[1.0; 100]), 1.0);
    }
}
