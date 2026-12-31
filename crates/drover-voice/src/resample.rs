use crate::wav::SAMPLE_RATE;
use std::f64::consts::PI;

const PHASES: usize = 256;
const LOBES: f64 = 16.0;
const PASSED: f64 = 0.45;
const LOWEST_RATE: u32 = 1_000;

pub struct Resampler {
    rate: u64,
    half: usize,
    kernels: Vec<f32>,
    held: Vec<f32>,
    position: u64,
}

fn kernel(offset: f64, half: f64, cutoff: f64) -> f64 {
    let angle = 2.0 * PI * cutoff * offset;
    let sinc = if angle == 0.0 {
        1.0
    } else {
        angle.sin() / angle
    };
    let edge = PI * offset / half;
    sinc * (0.42 + 0.5 * edge.cos() + 0.08 * (2.0 * edge).cos())
}

fn kernels(half: usize, cutoff: f64) -> Vec<f32> {
    (0..=PHASES)
        .flat_map(|phase| {
            let fraction = phase as f64 / PHASES as f64;
            let taps: Vec<f64> = (0..2 * half)
                .map(|tap| {
                    let offset = tap as f64 - (half - 1) as f64 - fraction;
                    kernel(offset, half as f64, cutoff)
                })
                .collect();
            let gain: f64 = taps.iter().sum();
            taps.into_iter().map(move |tap| (tap / gain) as f32)
        })
        .collect()
}

impl Resampler {
    pub fn new(rate: u32) -> Self {
        let rate = rate.max(LOWEST_RATE);
        let ratio = f64::from(rate) / f64::from(SAMPLE_RATE);
        let half = (LOBES * ratio.max(1.0)).ceil() as usize;
        Self {
            rate: u64::from(rate),
            half,
            kernels: kernels(half, PASSED / ratio.max(1.0)),
            held: vec![0.0; half - 1],
            position: (half - 1) as u64 * u64::from(SAMPLE_RATE),
        }
    }

    pub fn push(&mut self, samples: &[f32]) -> Vec<i16> {
        let unit = u64::from(SAMPLE_RATE);
        let width = 2 * self.half;
        self.held.extend_from_slice(samples);
        let mut made = Vec::new();
        loop {
            let at = (self.position / unit) as usize;
            if at + self.half >= self.held.len() {
                break;
            }
            let phase = ((self.position % unit) * PHASES as u64 + unit / 2) / unit;
            let kernel = &self.kernels[phase as usize * width..][..width];
            let around = &self.held[at + 1 - self.half..][..width];
            let value: f32 = around.iter().zip(kernel).map(|(a, b)| a * b).sum();
            made.push((value * 32_768.0).round().clamp(-32_768.0, 32_767.0) as i16);
            self.position += self.rate;
        }
        let used = ((self.position / unit) as usize + 1)
            .saturating_sub(self.half)
            .min(self.held.len());
        self.held.drain(..used);
        self.position -= used as u64 * unit;
        made
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const LEVEL: f64 = 0.5;

    fn tone(rate: u32, pitch: f64) -> Vec<f32> {
        (0..rate)
            .map(|at| (LEVEL * (2.0 * PI * pitch * f64::from(at) / f64::from(rate)).sin()) as f32)
            .collect()
    }

    fn peak(samples: &[i16]) -> f64 {
        let middle = &samples[1_000..samples.len() - 1_000];
        f64::from(middle.iter().map(|s| s.unsigned_abs()).max().unwrap_or(0)) / 32_768.0
    }

    #[test]
    fn brings_a_tone_to_16_khz_at_the_same_pitch_and_level() {
        for rate in [8_000, 16_000, 44_100, 48_000] {
            let made = Resampler::new(rate).push(&tone(rate, 1_000.0));
            assert!(
                (15_900..=16_000).contains(&made.len()),
                "{rate}: {}",
                made.len()
            );
            let expected: Vec<f64> = (0..made.len())
                .map(|at| LEVEL * (2.0 * PI * 1_000.0 * at as f64 / 16_000.0).sin())
                .collect();
            let worst = made
                .iter()
                .zip(&expected)
                .skip(100)
                .map(|(got, wanted)| (f64::from(*got) / 32_768.0 - wanted).abs())
                .fold(0.0, f64::max);
            assert!(worst < 0.01, "{rate}: {worst}");
        }
    }

    #[test]
    fn removes_what_16_khz_cannot_carry() {
        for rate in [44_100, 48_000] {
            let made = Resampler::new(rate).push(&tone(rate, 11_000.0));
            assert!(peak(&made) < 0.005, "{rate}: {}", peak(&made));
        }
    }

    #[test]
    fn gives_the_same_sound_whatever_the_blocks() {
        let sound = tone(44_100, 700.0);
        let whole = Resampler::new(44_100).push(&sound);
        let mut resampler = Resampler::new(44_100);
        let pieces: Vec<i16> = sound
            .chunks(441 + 7)
            .flat_map(|block| resampler.push(block))
            .collect();
        assert_eq!(pieces, whole);
    }
}
