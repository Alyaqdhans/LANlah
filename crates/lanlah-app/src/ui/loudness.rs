//! How loud somebody is right now.
//!
//! Voices change many times a second. They go straight to whatever swings with
//! them, because building the whole window anew each time would be a waste.

use std::sync::Arc;
use std::sync::atomic::{AtomicU32, Ordering};

/// Everything below this is silence.
const SILENCE: f32 = 0.02;

/// How loud somebody is, from 0 to 1. Whoever hears them and everything that
/// swings with them share it.
#[derive(Clone, Debug, Default)]
pub(crate) struct Loudness(Arc<AtomicU32>);

impl Loudness {
    pub(crate) fn get(&self) -> f32 {
        f32::from_bits(self.0.load(Ordering::Relaxed))
    }

    /// Changes it. Returns whether silence ends, so that whatever has come to
    /// rest must be told.
    pub(crate) fn set(&self, loudness: f32) -> bool {
        let loudness = if loudness < SILENCE { 0.0 } else { loudness };
        let before = self.0.swap(loudness.to_bits(), Ordering::Relaxed);
        f32::from_bits(before) <= 0.0 && loudness > 0.0
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_the_end_of_silence_wakes_anything() {
        let loudness = Loudness::default();
        let shared = loudness.clone();
        assert!(!loudness.set(0.01));
        assert!(shared.get() <= 0.0);
        assert!(loudness.set(0.5));
        assert!(!loudness.set(0.7));
        assert!((shared.get() - 0.7).abs() < 1e-6);
        assert!(!loudness.set(0.0));
        assert!(loudness.set(0.3));
    }
}
