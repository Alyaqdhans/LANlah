//! How loud something is.

use crate::BLOCK;

/// What counts as silence, in decibels below the loudest possible sound.
const SILENCE: f32 = -60.0;
/// Blocks for which somebody still counts as talking after the last word.
const LINGER: u32 = 25;

/// How loud a voice is right now.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Level {
    /// From 0 (silence) to 1 (as loud as possible). Equal steps sound equal.
    pub loudness: f32,
    /// Whether somebody is talking.
    pub is_talking: bool,
}

/// Decibels below the loudest possible sound.
pub(crate) fn decibels(block: &[f32; BLOCK]) -> f32 {
    let power = block.iter().map(|sample| sample * sample).sum::<f32>() / BLOCK as f32;
    10.0 * power.max(1e-10).log10()
}

/// Follows the loudness of a voice, up at once and down slowly.
#[derive(Debug, Default)]
pub(crate) struct Meter {
    loudness: f32,
    /// Blocks until the voice no longer counts as talking.
    talking: u32,
}

impl Meter {
    pub(crate) fn add(&mut self, block: &[f32; BLOCK], is_speech: bool) {
        let loudness = (1.0 - decibels(block) / SILENCE).clamp(0.0, 1.0);
        self.loudness = loudness.max(self.loudness * 0.88);
        // Quieter than a whisper across the room is not talking.
        if is_speech && loudness > 0.15 {
            self.talking = LINGER;
        } else {
            self.talking = self.talking.saturating_sub(1);
        }
    }

    pub(crate) fn level(&self) -> Level {
        Level {
            loudness: self.loudness,
            is_talking: self.talking > 0,
        }
    }
}
