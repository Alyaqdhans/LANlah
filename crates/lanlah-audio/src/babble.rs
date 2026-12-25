//! A made-up voice for tests.

use std::f32::consts::TAU;
use std::sync::{Arc, Mutex, PoisonError};

use crate::RATE;
use crate::devices::Voice;

/// Seconds after which somebody has said everything they have to say.
const PERIOD: f32 = 7.0;

/// Something that babbles without words: a few syllables, a pause, and so on.
/// Everybody has a pitch and a time of their own.
#[must_use]
pub fn babble(person: u32) -> Arc<Voice> {
    let position = Mutex::new(person * 2 * RATE);
    let pitch = [118.0, 205.0, 187.0, 104.0, 143.0][person as usize % 5];
    Arc::new(move |block: &mut [f32]| {
        let mut position = position.lock().unwrap_or_else(PoisonError::into_inner);
        for sample in block {
            *position = position.wrapping_add(1);
            *sample = babbled(*position as f32 / RATE as f32, pitch);
        }
    })
}

/// The sound after some seconds.
fn babbled(seconds: f32, pitch: f32) -> f32 {
    let phrase = seconds % PERIOD;
    if phrase > PERIOD * 0.55 {
        return 0.0;
    }
    // Four syllables per second, and not all of them equally loud.
    let syllable = (phrase * 4.0 * TAU / 2.0).sin().abs().powf(0.7);
    let stress = 0.65 + 0.35 * (phrase * 1.7 + pitch).sin();
    let melody = pitch * (1.0 + 0.08 * (phrase * 2.3).sin());
    let voice: f32 = (1..14)
        .map(|harmonic| {
            let frequency = melody * harmonic as f32;
            // Two formants that make it sound like a mouth.
            let formant = |middle: f32, width: f32| (-((frequency - middle) / width).powi(2)).exp();
            let loudness = formant(620.0, 260.0) + 0.6 * formant(1500.0, 420.0) + 0.05;
            (frequency * seconds * TAU).sin() * loudness
        })
        .sum();
    voice * syllable * stress * 0.09
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::BLOCK;
    use crate::meter::decibels;

    #[test]
    fn it_talks_and_pauses() {
        let voice = babble(1);
        let mut levels = Vec::new();
        for _ in 0..700 {
            let mut block = [0.0; BLOCK];
            voice(&mut block);
            assert!(block.iter().all(|sample| sample.abs() < 0.9));
            levels.push(decibels(&block));
        }
        let loud = levels.iter().filter(|level| **level > -30.0).count();
        let silent = levels.iter().filter(|level| **level < -90.0).count();
        assert!((250..420).contains(&loud), "{loud}");
        assert!((280..350).contains(&silent), "{silent}");
    }
}
