//! Removes everything from a recording that is not a voice: keyboards, fans, dogs, traffic.
//!
//! This is done by `DPDFNet-2`, a neural network by Ceva that was made for this. Engines for
//! networks in general need a lot of time for it, because most of its parts are tiny and
//! there are thousands of them in a second. This one knows nothing else, so it keeps every
//! frequency together in memory and always works on 64 numbers at once, see `kernel`.
//!
//! What comes out is [later](DELAY) than what goes in, because the network wants to know what
//! comes next before it decides what belongs to a voice.

#![expect(
    clippy::inline_always,
    reason = "only what is inlined is compiled for the processor that does the work"
)]

mod kernel;
mod layers;
mod network;
mod weights;

use std::f32::consts::FRAC_PI_2;
use std::fmt;
use std::sync::Arc;

use realfft::num_complex::Complex32;
use realfft::{ComplexToReal, RealFftPlanner, RealToComplex};

use crate::network::Network;

/// Samples per second.
pub const RATE: u32 = 48_000;
/// Samples that are worked on at once: ten milliseconds.
pub const BLOCK: usize = 480;
/// How many samples later the result comes.
pub const DELAY: usize = 5 * BLOCK;

/// Samples that a spectrum is made of. Every one of them is part of two spectra.
const WINDOW: usize = 2 * BLOCK;
/// Frequencies in a spectrum.
const BINS: usize = BLOCK + 1;

/// The spectrum of a short moment.
type Spectrum = [Complex32; BINS];

/// Removes everything from a recording that is not a voice.
pub struct Hush {
    network: Box<Network>,
    forward: Arc<dyn RealToComplex<f32>>,
    backward: Arc<dyn ComplexToReal<f32>>,
    /// How much every sample counts in a spectrum.
    window: [f32; WINDOW],
    /// The last block and the current one.
    heard: [f32; WINDOW],
    /// What is finished of the current block and of the next one.
    said: [f32; WINDOW],
    spectrum: Spectrum,
    /// Room for the transformations.
    time: [f32; WINDOW],
    scratch: Vec<Complex32>,
}

impl fmt::Debug for Hush {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Hush").finish_non_exhaustive()
    }
}

impl Default for Hush {
    fn default() -> Self {
        Self::new()
    }
}

impl Hush {
    /// Prepares everything. This takes a few milliseconds and about 4 MB.
    #[must_use]
    pub fn new() -> Self {
        let mut planner = RealFftPlanner::new();
        let forward = planner.plan_fft_forward(WINDOW);
        let backward = planner.plan_fft_inverse(WINDOW);
        let scratch = forward.get_scratch_len().max(backward.get_scratch_len());
        Self {
            network: Network::new(),
            forward,
            backward,
            // The squares of two halves on top of each other are always 1.
            window: std::array::from_fn(|place| {
                let sine = (FRAC_PI_2 * (place as f32 + 0.5) / BLOCK as f32).sin();
                (FRAC_PI_2 * sine * sine).sin()
            }),
            heard: [0.0; WINDOW],
            said: [0.0; WINDOW],
            spectrum: [Complex32::ZERO; BINS],
            time: [0.0; WINDOW],
            scratch: vec![Complex32::ZERO; scratch],
        }
    }

    /// Forgets everything that was heard. Nothing of it comes out any more.
    pub fn restart(&mut self) {
        self.network.restart();
        self.heard.fill(0.0);
        self.said.fill(0.0);
    }

    /// Takes the next block and replaces it by what is left of an earlier one.
    pub fn run(&mut self, block: &mut [f32; BLOCK]) {
        self.heard.copy_within(BLOCK.., 0);
        self.heard[BLOCK..].copy_from_slice(block);
        for sample in &mut self.heard[BLOCK..] {
            // The network would remember anything strange for a long time.
            *sample = if sample.is_finite() {
                sample.clamp(-1.0, 1.0)
            } else {
                0.0
            };
        }
        let heard = self.heard.iter().zip(&self.window);
        for (time, (sample, weight)) in self.time.iter_mut().zip(heard) {
            *time = sample * weight;
        }
        // Both only fail for wrong lengths.
        let result = self.forward.process_with_scratch(
            &mut self.time,
            &mut self.spectrum,
            &mut self.scratch,
        );
        debug_assert!(result.is_ok());

        self.network.run(&mut self.spectrum);

        // The lowest and the highest frequency have no phase.
        self.spectrum[0].im = 0.0;
        self.spectrum[BINS - 1].im = 0.0;
        let result = self.backward.process_with_scratch(
            &mut self.spectrum,
            &mut self.time,
            &mut self.scratch,
        );
        debug_assert!(result.is_ok());
        self.said.copy_within(BLOCK.., 0);
        self.said[BLOCK..].fill(0.0);
        let time = self.time.iter().zip(&self.window);
        for (said, (sample, weight)) in self.said.iter_mut().zip(time) {
            *said += sample * weight / WINDOW as f32;
        }
        block.copy_from_slice(&self.said[..BLOCK]);
    }
}

#[cfg(test)]
mod tests {
    use std::f32::consts::TAU;

    use super::*;

    /// Something like a voice that comes and goes, with noise around it. It is the same
    /// every time.
    fn signal(blocks: usize) -> Vec<[f32; BLOCK]> {
        let mut state = 1_u32;
        let mut noise = move || {
            state ^= state << 13;
            state ^= state >> 17;
            state ^= state << 5;
            f64::from(state) / f64::from(u32::MAX) * 2.0 - 1.0
        };
        let sample = |place: usize| {
            let time = place as f64 / f64::from(RATE);
            let tone = |k: u32| (f64::from(TAU) * 130.0 * f64::from(k) * time).sin() / f64::from(k);
            let voice = if time % 0.5 > 0.2 {
                (1..20).map(tone).sum()
            } else {
                0.0
            };
            (0.05 * voice + 0.03 * noise()) as f32
        };
        let samples: Vec<f32> = (0..blocks * BLOCK).map(sample).collect();
        samples.as_chunks().0.to_vec()
    }

    fn loudness(block: &[f32; BLOCK]) -> f32 {
        let sum: f32 = block.iter().map(|sample| sample * sample).sum();
        (sum / BLOCK as f32).sqrt()
    }

    #[test]
    fn it_does_the_same_as_the_original() {
        let mut hush = Hush::new();
        let mut out = signal(100);
        for block in &mut out {
            hush.run(block);
        }
        // This is what the network of Ceva makes of the same signal.
        for (block, expected) in [
            (5, 0.0),
            (15, 0.0),
            (30, 0.038_7),
            (40, 0.031_6),
            (60, 0.000_2),
            (80, 0.029_2),
            (90, 0.015_6),
        ] {
            let own = loudness(&out[block]);
            assert!((own - expected).abs() < 0.002, "{block}: {own} {expected}");
        }
    }

    #[test]
    fn nothing_is_heard_after_a_restart() {
        let mut hush = Hush::new();
        let mut before = signal(60);
        for block in &mut before {
            hush.run(block);
        }
        hush.restart();
        for _ in 0..10 {
            let mut block = [0.0; BLOCK];
            hush.run(&mut block);
            assert!(loudness(&block) < 1e-6);
        }
        // And everything is as it was in the beginning.
        let (mut again, mut fresh) = (signal(40), signal(40));
        let mut other = Hush::new();
        hush.restart();
        for block in &mut again {
            hush.run(block);
        }
        for block in &mut fresh {
            other.run(block);
        }
        assert_eq!(again, fresh);
    }

    #[test]
    fn strange_sounds_do_no_harm() {
        let mut hush = Hush::new();
        for level in [0.0, 1e-30, 1.0, 1e6, f32::INFINITY, f32::NAN, 0.0] {
            for mut block in signal(20) {
                for sample in &mut block {
                    *sample *= level;
                }
                hush.run(&mut block);
                assert!(block.iter().all(|sample| sample.is_finite()), "{level}");
            }
        }
        // It still knows what a voice is.
        let mut out = signal(200);
        for block in &mut out {
            hush.run(block);
        }
        let loudest = out.iter().map(loudness).fold(0.0, f32::max);
        assert!(loudest > 0.002, "{loudest}");
    }

    /// Old processors take another way, which must lead to the same place.
    #[test]
    #[cfg(target_arch = "x86_64")]
    fn every_processor_comes_to_the_same_result() {
        let (mut fast, mut slow) = (Hush::new(), Hush::new());
        slow.network = Network::narrow();
        let (mut one, mut other) = (signal(100), signal(100));
        for block in &mut one {
            fast.run(block);
        }
        let begin = std::time::Instant::now();
        for block in &mut other {
            slow.run(block);
        }
        println!(
            "an old processor needs {:.1?} for a second",
            begin.elapsed()
        );
        let pairs = one.as_flattened().iter().zip(other.as_flattened());
        let furthest = pairs.map(|(a, b)| (a - b).abs()).fold(0.0, f32::max);
        assert!(furthest < 0.01, "{furthest}");
    }
}
