//! Turns what a microphone delivers (any rate, any number of channels) into
//! 16 kHz mono, in a stream.

use super::audio::SAMPLE_RATE;

/// Sinc lobes on each side of the filter. More is sharper and slower.
const LOBES: f64 = 16.0;
/// Start cutting a little below the highest frequency the output can hold.
const ROLLOFF: f64 = 0.92;

/// A windowed-sinc filter. It removes what 16 kHz audio cannot hold instead
/// of letting it fold back as noise that speech recognition would hear.
pub struct Resampler {
    channels: usize,
    /// The output has `up` samples for every `down` input samples.
    up: usize,
    down: usize,
    /// Input samples the filter reaches to each side.
    reach: usize,
    /// One set of weights per position between two input samples.
    weights: Vec<Vec<f32>>,
    /// Mono input still needed.
    input: Vec<f32>,
    /// Next output position: an index into `input` plus `phase / up`.
    center: usize,
    phase: usize,
    /// Samples of a frame split across two calls.
    partial: Vec<f32>,
}

fn gcd(a: u32, b: u32) -> u32 {
    if b == 0 {
        a
    } else {
        gcd(b, a % b)
    }
}

impl Resampler {
    pub fn new(input_rate: u32, channels: u16) -> Self {
        let input_rate = input_rate.max(1);
        let g = gcd(input_rate, SAMPLE_RATE);
        let (up, down) = ((SAMPLE_RATE / g) as usize, (input_rate / g) as usize);
        // Cut-off as a fraction of the input rate.
        let cutoff = 0.5 * ROLLOFF * f64::from(SAMPLE_RATE.min(input_rate)) / f64::from(input_rate);
        let reach = if up == down {
            0
        } else {
            (LOBES / (2.0 * cutoff)).ceil() as usize
        };
        let weights = if up == down {
            Vec::new()
        } else {
            (0..up)
                .map(|p| weights(p as f64 / up as f64, reach, cutoff))
                .collect()
        };
        Self {
            channels: usize::from(channels.max(1)),
            up,
            down,
            reach,
            weights,
            // Silence before the first sample.
            input: vec![0.0; reach],
            center: reach,
            phase: 0,
            partial: Vec::new(),
        }
    }

    /// Takes interleaved samples, returns the mono output they complete.
    pub fn push(&mut self, interleaved: &[f32]) -> Vec<f32> {
        self.mix_down(interleaved);
        if self.up == self.down {
            return std::mem::take(&mut self.input);
        }
        let mut out = Vec::with_capacity(interleaved.len() * self.up / self.down + 1);
        while self.center + self.reach < self.input.len() {
            let span = &self.input[self.center - self.reach..=self.center + self.reach];
            let w = &self.weights[self.phase];
            out.push(span.iter().zip(w).map(|(s, w)| s * w).sum());
            self.phase += self.down;
            self.center += self.phase / self.up;
            self.phase %= self.up;
        }
        let used = (self.center - self.reach).min(self.input.len());
        self.input.drain(..used);
        self.center -= used;
        out
    }

    fn mix_down(&mut self, interleaved: &[f32]) {
        if self.channels == 1 {
            self.input.extend_from_slice(interleaved);
            return;
        }
        self.partial.extend_from_slice(interleaved);
        let whole = self.partial.len() / self.channels * self.channels;
        let scale = 1.0 / self.channels as f32;
        self.input.extend(
            self.partial[..whole]
                .chunks_exact(self.channels)
                .map(|f| f.iter().sum::<f32>() * scale),
        );
        self.partial.drain(..whole);
    }
}

/// Filter weights for an output `offset` (0..1) past an input sample.
fn weights(offset: f64, reach: usize, cutoff: f64) -> Vec<f32> {
    use std::f64::consts::PI;
    let width = reach as f64 + 1.0;
    let w: Vec<f64> = (0..=2 * reach)
        .map(|i| {
            let x = i as f64 - reach as f64 - offset;
            let sinc = if x.abs() < 1e-9 {
                1.0
            } else {
                let a = 2.0 * PI * cutoff * x;
                a.sin() / a
            };
            // Hann window.
            sinc * 0.5 * (1.0 + (PI * x / width).cos())
        })
        .collect();
    // Keep the volume the same at every position.
    let sum: f64 = w.iter().sum();
    w.into_iter().map(|v| (v / sum) as f32).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tone(rate: u32, hz: f64, seconds: f64) -> Vec<f32> {
        let n = (f64::from(rate) * seconds) as usize;
        (0..n)
            .map(|i| {
                (2.0 * std::f64::consts::PI * hz * i as f64 / f64::from(rate)).sin() as f32 * 0.5
            })
            .collect()
    }

    fn rms(s: &[f32]) -> f32 {
        (s.iter().map(|x| x * x).sum::<f32>() / s.len() as f32).sqrt()
    }

    /// Without the filter's run-in and run-out.
    fn middle(s: &[f32]) -> &[f32] {
        &s[500..s.len() - 500]
    }

    #[test]
    fn speech_frequencies_keep_shape_and_volume() {
        for rate in [8_000, 22_050, 44_100, 48_000, 96_000] {
            let out = Resampler::new(rate, 1).push(&tone(rate, 440.0, 1.0));
            assert!(
                (out.len() as i64 - 16_000).abs() < 100,
                "{rate}: {}",
                out.len()
            );
            let want = tone(SAMPLE_RATE, 440.0, 1.0);
            let error: Vec<f32> = out.iter().zip(&want).map(|(a, b)| a - b).collect();
            assert!(
                rms(middle(&error)) < 0.005,
                "{rate}: {}",
                rms(middle(&error))
            );
        }
    }

    #[test]
    fn what_does_not_fit_is_removed_not_folded_back() {
        for rate in [44_100, 48_000] {
            for hz in [9_500.0, 12_000.0, 15_000.0] {
                let out = Resampler::new(rate, 1).push(&tone(rate, hz, 1.0));
                assert!(rms(middle(&out)) < 0.002, "{rate} {hz}");
            }
        }
    }

    #[test]
    fn pieces_give_the_same_result_as_one_block() {
        let input = tone(44_100, 300.0, 0.5);
        let whole = Resampler::new(44_100, 1).push(&input);
        let mut r = Resampler::new(44_100, 1);
        let pieces: Vec<f32> = input.chunks(333).flat_map(|c| r.push(c)).collect();
        assert_eq!(whole, pieces);
    }

    #[test]
    fn channels_are_mixed_even_when_a_frame_is_split() {
        let stereo: Vec<f32> = (0..200).flat_map(|_| [0.2, 0.6]).collect();
        let mut r = Resampler::new(SAMPLE_RATE, 2);
        let out: Vec<f32> = stereo.chunks(7).flat_map(|c| r.push(c)).collect();
        assert_eq!(out.len(), 200);
        assert!(out.iter().all(|s| (s - 0.4).abs() < 1e-6));
    }

    #[test]
    fn right_rate_passes_through() {
        let input = tone(SAMPLE_RATE, 1_000.0, 0.1);
        assert_eq!(Resampler::new(SAMPLE_RATE, 1).push(&input), input);
    }
}
