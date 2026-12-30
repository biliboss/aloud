//! Any sample rate to another, in pieces, with a low-pass so that high sounds do not fold into speech.

const HALF: usize = 24;
/// What the recognizer hears.
pub const RATE: f64 = 16_000.0;

pub struct Resampler {
    step: f64,
    cutoff: f64,
    /// Place of the next output sample, in `tail`.
    at: f64,
    tail: Vec<f32>,
}

impl Resampler {
    pub fn new(from: f64, to: f64) -> Self {
        Self { step: from / to, cutoff: (to / from).min(1.0) * 0.92, at: HALF as f64, tail: vec![0.0; HALF] }
    }

    pub fn push(&mut self, input: &[f32]) -> Vec<f32> {
        if self.step == 1.0 {
            return input.to_vec();
        }
        self.tail.extend_from_slice(input);
        let mut out = Vec::with_capacity((input.len() as f64 / self.step) as usize + 1);
        while self.at as usize + HALF < self.tail.len() {
            let center = self.at as usize;
            let mut sum = 0.0;
            for (i, &x) in self.tail[center + 1 - HALF..=center + HALF].iter().enumerate() {
                let t = (center + 1 - HALF + i) as f64 - self.at;
                let window = 0.5 + 0.5 * (std::f64::consts::PI * t / HALF as f64).cos();
                sum += f64::from(x) * window * self.cutoff * sinc(t * self.cutoff);
            }
            out.push(sum as f32);
            self.at += self.step;
        }
        let used = (self.at as usize).saturating_sub(HALF);
        self.tail.drain(..used);
        self.at -= used as f64;
        out
    }
}

fn sinc(x: f64) -> f64 {
    let x = x * std::f64::consts::PI;
    if x.abs() < 1e-9 { 1.0 } else { x.sin() / x }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tone(hz: f64, rate: f64) -> f32 {
        let mut resampler = Resampler::new(rate, RATE);
        let input: Vec<f32> =
            (0..rate as usize).map(|i| (std::f64::consts::TAU * hz * i as f64 / rate).sin() as f32).collect();
        let out: Vec<f32> = input.chunks(441).flat_map(|piece| resampler.push(piece)).collect();
        assert!((out.len() as f64 - RATE).abs() < 40.0, "{} samples", out.len());
        let middle = &out[1000..15_000];
        (middle.iter().map(|x| x * x).sum::<f32>() / middle.len() as f32).sqrt()
    }

    #[test]
    fn speech_passes_and_what_would_fold_does_not() {
        for rate in [22_050.0, 24_000.0, 44_100.0, 48_000.0] {
            assert!((tone(440.0, rate) - 0.707).abs() < 0.01);
            if rate >= 24_000.0 {
                assert!(tone(11_000.0, rate) < 0.01);
            }
        }
    }
}
