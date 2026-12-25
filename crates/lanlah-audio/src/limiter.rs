//! Keeps many voices at once from becoming too loud.

use crate::BLOCK;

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
    held: [f32; STEP],
}

impl Default for Limiter {
    fn default() -> Self {
        Self {
            volume: 1.0,
            held: [0.0; STEP],
        }
    }
}

impl Limiter {
    pub(crate) fn run(&mut self, block: &mut [f32; BLOCK]) {
        for step in block.as_chunks_mut::<STEP>().0 {
            let loudest = step
                .iter()
                .chain(&self.held)
                .fold(0.0_f32, |loudest, sample| loudest.max(sample.abs()));
            let fitting = (MOST / loudest.max(MOST)).min(1.0);
            let before = self.volume;
            self.volume = fitting.min(before + (1.0 - before) * RETURN);
            let next = *step;
            for (position, (sample, held)) in step.iter_mut().zip(self.held).enumerate() {
                let share = (position + 1) as f32 / STEP as f32;
                let volume = before + (self.volume - before) * share;
                *sample = (held * volume).clamp(-MOST, MOST);
            }
            self.held = next;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn quiet_things_stay_as_they_are() {
        let mut limiter = Limiter::default();
        let mut block = [0.3; BLOCK];
        limiter.run(&mut block);
        assert!(
            block[STEP..]
                .iter()
                .all(|sample| (sample - 0.3).abs() < 1e-6)
        );
    }

    #[test]
    fn loud_things_fit() {
        let mut limiter = Limiter::default();
        for _ in 0..10 {
            let mut block = std::array::from_fn(|i| (i as f32 * 0.05).sin() * 3.0);
            limiter.run(&mut block);
            assert!(block.iter().all(|sample| sample.abs() <= MOST));
        }
        // The volume is turned down evenly instead of cutting off the top.
        let mut block = std::array::from_fn(|i| (i as f32 * 0.05).sin() * 3.0);
        limiter.run(&mut block);
        let flat = block.iter().filter(|s| s.abs() >= MOST - 1e-4).count();
        assert!(flat < 30, "{flat}");
    }
}
