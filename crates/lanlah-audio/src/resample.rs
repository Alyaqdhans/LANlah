//! Converts between sample rates.

use std::f64::consts::PI;

/// How many samples on each side of a point have a say in it.
const REACH: usize = 16;
/// Share of the usable frequencies that is kept.
const KEPT: f64 = 0.92;
/// Shape of the window. Larger values let less noise through.
const SHAPE: f64 = 9.0;

/// Converts between sample rates. What it makes of sounds that the new rate can
/// hold differs from the original by less than the noise of 16 bit samples.
#[derive(Debug)]
pub(crate) struct Resampler {
    /// The rates as a reduced fraction: this many samples come out ...
    out: usize,
    /// ... for this many that go in.
    into: usize,
    /// For every position between two samples the weights of its neighbours.
    weights: Vec<f32>,
    /// Number of neighbours.
    taps: usize,
    /// Samples that still have a say.
    past: Vec<f32>,
    /// Position of the next sample to come out, in units of `1 / out`.
    position: usize,
}

impl Resampler {
    pub(crate) fn new(from: u32, to: u32) -> Self {
        let divisor = greatest_common_divisor(from, to);
        let (out, into) = ((to / divisor) as usize, (from / divisor) as usize);
        if out == into {
            return Self {
                out,
                into,
                weights: Vec::new(),
                taps: 0,
                past: Vec::new(),
                position: 0,
            };
        }
        // Frequencies that the lower one of both rates cannot hold must go.
        let cutoff = (out as f64 / into as f64).min(1.0) * KEPT;
        let reach = (REACH as f64 / cutoff).ceil() as usize;
        let taps = 2 * reach;
        let mut weights = Vec::with_capacity(out * taps);
        for phase in 0..out {
            let start = weights.len();
            let mut sum = 0.0;
            for tap in 0..taps {
                let distance = tap as f64 - (reach as f64 - 1.0) - phase as f64 / out as f64;
                let weight = sinc(distance * cutoff) * window(distance / reach as f64);
                sum += weight;
                weights.push(weight as f32);
            }
            for weight in &mut weights[start..] {
                *weight /= sum as f32;
            }
        }
        Self {
            out,
            into,
            weights,
            taps,
            past: vec![0.0; reach - 1],
            position: 0,
        }
    }

    /// Adds the converted samples to `output`.
    pub(crate) fn process(&mut self, input: &[f32], output: &mut Vec<f32>) {
        if self.taps == 0 {
            output.extend_from_slice(input);
            return;
        }
        self.past.extend_from_slice(input);
        loop {
            let (first, phase) = (self.position / self.out, self.position % self.out);
            let Some(samples) = self.past.get(first..first + self.taps) else {
                break;
            };
            let weights = &self.weights[phase * self.taps..][..self.taps];
            output.push(samples.iter().zip(weights).map(|(a, b)| a * b).sum());
            self.position += self.into;
        }
        let done = (self.position / self.out).min(self.past.len());
        self.past.drain(..done);
        self.position -= done * self.out;
    }
}

fn greatest_common_divisor(a: u32, b: u32) -> u32 {
    if b == 0 {
        a
    } else {
        greatest_common_divisor(b, a % b)
    }
}

fn sinc(x: f64) -> f64 {
    if x.abs() < 1e-9 {
        1.0
    } else {
        (PI * x).sin() / (PI * x)
    }
}

/// The Kaiser window.
fn window(x: f64) -> f64 {
    if x.abs() >= 1.0 {
        0.0
    } else {
        bessel(SHAPE * (1.0 - x * x).sqrt()) / bessel(SHAPE)
    }
}

/// The modified Bessel function of the first kind and order zero.
fn bessel(x: f64) -> f64 {
    let mut sum = 1.0;
    let mut term = 1.0;
    for k in 1..40 {
        term *= (x / (2.0 * f64::from(k))).powi(2);
        sum += term;
    }
    sum
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sine(frequency: f64, rate: u32, seconds: f64) -> Vec<f32> {
        (0..(f64::from(rate) * seconds) as usize)
            .map(|i| (2.0 * PI * frequency * i as f64 / f64::from(rate)).sin() as f32 * 0.5)
            .collect()
    }

    /// Decibels between a sine and everything that is not that sine.
    fn purity(samples: &[f32], frequency: f64, rate: u32) -> f64 {
        let wave = |i: usize| (2.0 * PI * frequency * i as f64 / f64::from(rate)).sin_cos();
        // The sine that fits best, by the method of least squares.
        let (mut ss, mut cc, mut sc, mut xs, mut xc) = (0.0, 0.0, 0.0, 0.0, 0.0);
        for (i, x) in samples.iter().enumerate() {
            let ((s, c), x) = (wave(i), f64::from(*x));
            ss += s * s;
            cc += c * c;
            sc += s * c;
            xs += x * s;
            xc += x * c;
        }
        let det = ss * cc - sc * sc;
        let (a, b) = ((xs * cc - xc * sc) / det, (xc * ss - xs * sc) / det);
        let (mut kept, mut rest) = (0.0, 0.0);
        for (i, x) in samples.iter().enumerate() {
            let (s, c) = wave(i);
            kept += (a * s + b * c).powi(2);
            rest += (f64::from(*x) - a * s - b * c).powi(2);
        }
        10.0 * (kept / rest).log10()
    }

    #[test]
    fn sounds_keep_their_pitch_and_stay_clean() {
        for (from, to) in [
            (44_100, 48_000),
            (48_000, 44_100),
            (96_000, 48_000),
            (16_000, 48_000),
        ] {
            for frequency in [220.0, 1000.0, 6000.0] {
                let mut resampler = Resampler::new(from, to);
                let mut output = Vec::new();
                // Pieces of any size are fine.
                for piece in sine(frequency, from, 1.0).chunks(441) {
                    resampler.process(piece, &mut output);
                }
                let expected = to as usize;
                assert!(
                    output.len().abs_diff(expected) < 200,
                    "{} samples",
                    output.len()
                );
                let middle = &output[2000..output.len() - 2000];
                let purity = purity(middle, frequency, to);
                assert!(
                    purity > 80.0,
                    "{from} to {to}, {frequency} Hz: {purity:.0} dB"
                );
            }
        }
    }

    #[test]
    fn what_does_not_fit_is_left_out() {
        let mut output = Vec::new();
        Resampler::new(96_000, 48_000).process(&sine(30_000.0, 96_000, 0.5), &mut output);
        let loudest = output[1000..20_000]
            .iter()
            .fold(0.0_f32, |a, b| a.max(b.abs()));
        assert!(loudest < 0.001, "{loudest}");
    }

    #[test]
    fn equal_rates_change_nothing() {
        let input = sine(440.0, 48_000, 0.1);
        let mut output = Vec::new();
        Resampler::new(48_000, 48_000).process(&input, &mut output);
        assert_eq!(input, output);
    }
}
