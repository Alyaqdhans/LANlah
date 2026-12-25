//! Keeps many voices at once from becoming too loud.

use crate::Mix;

/// The loudest a sample may get.
const MOST: f32 = 0.95;
/// Samples that share a volume.
const STEP: usize = 48;
/// How fast the volume returns to normal: its share of the way for every step.
const RETURN: f32 = 0.012;

/// Turns the volume down just before something would be too loud, and up again
/// slowly afterwards. Everything arrives one millisecond later for that.
#[derive(Debug)]
pub(crate) struct Limiter {
    volume: f32,
    /// The samples of the last step, which did not come out yet.
    held: [[f32; 2]; STEP],
}

impl Default for Limiter {
    fn default() -> Self {
        Self {
            volume: 1.0,
            held: [[0.0; 2]; STEP],
        }
    }
}

impl Limiter {
    /// Both sides always get the same volume, so that nothing moves from one side
    /// to the other.
    pub(crate) fn run(&mut self, mix: &mut Mix) {
        for step in mix.as_chunks_mut::<STEP>().0 {
            let loudest = step
                .iter()
                .chain(&self.held)
                .flatten()
                .fold(0.0_f32, |loudest, sample| loudest.max(sample.abs()));
            let fitting = (MOST / loudest.max(MOST)).min(1.0);
            let before = self.volume;
            self.volume = fitting.min(before + (1.0 - before) * RETURN);
            let next = *step;
            for (position, (moment, held)) in step.iter_mut().zip(self.held).enumerate() {
                let share = (position + 1) as f32 / STEP as f32;
                let volume = before + (self.volume - before) * share;
                *moment = held.map(|sample| (sample * volume).clamp(-MOST, MOST));
            }
            self.held = next;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::BLOCK;

    #[test]
    fn quiet_things_stay_as_they_are() {
        let mut limiter = Limiter::default();
        let mut mix = [[0.3, -0.2]; BLOCK];
        limiter.run(&mut mix);
        let is_same =
            |moment: &[f32; 2]| (moment[0] - 0.3).abs() < 1e-6 && (moment[1] + 0.2).abs() < 1e-6;
        assert!(mix[STEP..].iter().all(is_same));
    }

    #[test]
    fn loud_things_fit() {
        // The right side is a tenth as loud as the left one.
        let loud = || {
            std::array::from_fn(|i| {
                let sample = (i as f32 * 0.05).sin() * 3.0;
                [sample, sample * 0.1]
            })
        };
        let mut limiter = Limiter::default();
        for _ in 0..10 {
            let mut mix = loud();
            limiter.run(&mut mix);
            assert!(mix.as_flattened().iter().all(|s| s.abs() <= MOST));
        }
        // The volume is turned down evenly instead of cutting off the top.
        let mut mix = loud();
        limiter.run(&mut mix);
        let flat = mix.iter().filter(|m| m[0].abs() >= MOST - 1e-4).count();
        assert!(flat < 30, "{flat}");
        // What is quiet stays in its place.
        let is_kept = |moment: &[f32; 2]| (moment[1] - moment[0] * 0.1).abs() < 1e-4;
        assert!(mix.iter().all(is_kept));
    }
}
