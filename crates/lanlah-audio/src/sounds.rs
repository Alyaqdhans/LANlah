//! The sounds LANlah makes: a plucked string, because what connects people here
//! is a line.
//!
//! They are computed instead of recorded, with the method of Karplus and Strong:
//! a short burst of noise runs around in a loop that swallows a little of its
//! high frequencies every time. Every tone has two strings that are not quite in
//! tune, like the pairs of an oud.

use std::f32::consts::TAU;

use crate::{BLOCK, RATE};

/// A sound that says that something has happened.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Sound {
    /// Somebody joined.
    Join,
    /// Somebody left.
    Leave,
    /// The microphone was switched off.
    Mute,
    /// The microphone was switched on.
    Unmute,
    /// Nobody can be heard any more.
    Deafen,
    /// Everybody can be heard again.
    Undeafen,
    /// From now on, noise is removed.
    Quiet,
    /// From now on, noise is kept.
    Noisy,
    /// The user shows something to the others.
    Share,
    /// They do not any more.
    Unshare,
    /// The group lets the user speak.
    Word,
    /// Somebody calls. Goes on until it is stopped.
    Ring,
    /// Somebody is being called. Goes on until it is stopped.
    Wait,
    /// A call has ended, or could not be made.
    End,
}

/// A tone: when it starts in seconds, its frequency, how loud it is, and after
/// how many seconds it has faded away.
type Tone = (f32, f32, f32, f32);

// Tones of the maqam Hijaz on D.
const D3: f32 = 146.83;
const A3: f32 = 220.0;
const D4: f32 = 293.66;
const E4_FLAT: f32 = 311.13;
const F4_SHARP: f32 = 369.99;
const G4: f32 = 392.0;
const A4: f32 = 440.0;
const D5: f32 = 587.33;

impl Sound {
    /// All of them, and what they are called in the files of others.
    pub const ALL: [(Self, &'static str); 14] = [
        (Self::Join, "join"),
        (Self::Leave, "leave"),
        (Self::Mute, "mute"),
        (Self::Unmute, "unmute"),
        (Self::Deafen, "deafen"),
        (Self::Undeafen, "undeafen"),
        (Self::Quiet, "quiet"),
        (Self::Noisy, "noisy"),
        (Self::Share, "share"),
        (Self::Unshare, "unshare"),
        (Self::Word, "word"),
        (Self::Ring, "ring"),
        (Self::Wait, "wait"),
        (Self::End, "end"),
    ];

    /// The tones, and the seconds until everything starts again.
    const fn score(self) -> (&'static [Tone], Option<f32>) {
        match self {
            Self::Join => (&[(0.0, D4, 0.7, 0.5), (0.09, A4, 0.8, 0.9)], None),
            Self::Leave => (&[(0.0, A4, 0.7, 0.4), (0.09, D4, 0.8, 0.8)], None),
            // What goes up is on now, and what goes down is off. The speakers of a laptop do not
            // play anything that is much lower than these.
            Self::Mute => (&[(0.0, D5, 0.6, 0.1), (0.07, A4, 0.8, 0.16)], None),
            Self::Unmute => (&[(0.0, A4, 0.6, 0.12), (0.07, D5, 0.8, 0.3)], None),
            Self::Deafen => (
                &[
                    (0.0, D5, 0.6, 0.1),
                    (0.06, A4, 0.7, 0.1),
                    (0.12, D4, 0.9, 0.2),
                ],
                None,
            ),
            Self::Undeafen => (
                &[
                    (0.0, D4, 0.7, 0.12),
                    (0.06, A4, 0.7, 0.14),
                    (0.12, D5, 0.8, 0.3),
                ],
                None,
            ),
            Self::Quiet => (&[(0.0, F4_SHARP, 0.6, 0.12), (0.07, A4, 0.8, 0.26)], None),
            Self::Noisy => (&[(0.0, A4, 0.6, 0.1), (0.07, F4_SHARP, 0.8, 0.18)], None),
            Self::Share => (
                &[
                    (0.0, D4, 0.6, 0.2),
                    (0.07, F4_SHARP, 0.7, 0.2),
                    (0.14, A4, 0.8, 0.5),
                ],
                None,
            ),
            Self::Unshare => (
                &[
                    (0.0, A4, 0.6, 0.16),
                    (0.07, F4_SHARP, 0.7, 0.16),
                    (0.14, D4, 0.8, 0.35),
                ],
                None,
            ),
            // Two steps up and a rest on the last one, like a question.
            Self::Word => (
                &[
                    (0.0, A4, 0.7, 0.3),
                    (0.13, D5, 0.9, 0.35),
                    (0.34, A4, 0.6, 0.3),
                    (0.47, D5, 1.0, 1.0),
                ],
                None,
            ),
            Self::End => (&[(0.0, A3, 0.7, 0.4), (0.12, D3, 0.9, 0.8)], None),
            Self::Wait => (&[(0.0, D3, 0.5, 1.2), (0.02, A3, 0.3, 1.0)], Some(2.6)),
            Self::Ring => (
                &[
                    (0.0, D4, 0.9, 0.7),
                    (0.16, E4_FLAT, 0.8, 0.4),
                    (0.32, F4_SHARP, 0.9, 0.6),
                    (0.48, G4, 0.9, 0.5),
                    (0.64, A4, 1.0, 1.2),
                    (0.96, F4_SHARP, 0.8, 0.5),
                    (1.12, D4, 1.0, 1.4),
                ],
                Some(3.2),
            ),
        }
    }

    /// Computes the samples.
    pub(crate) fn render(self) -> Vec<f32> {
        let (tones, again) = self.score();
        let end = tones
            .iter()
            .map(|(start, _, _, fade)| start + fade * 1.3)
            .fold(0.0, f32::max);
        let mut samples = vec![0.0; (again.unwrap_or(end) * RATE as f32) as usize];
        for (number, (start, frequency, loudness, fade)) in tones.iter().enumerate() {
            let start = (start * RATE as f32) as usize;
            for (strand, detune) in [1.0, 1.003].into_iter().enumerate() {
                let seed = (number * 2 + strand + 1) as u32;
                let mut strand = Strand::new(frequency * detune, *fade, seed);
                for sample in &mut samples[start..] {
                    *sample += strand.next() * loudness * 0.5;
                }
            }
        }
        settle(&mut samples);
        samples
    }

    /// Whether the sound goes on until it is stopped.
    pub(crate) const fn goes_on(self) -> bool {
        self.score().1.is_some()
    }
}

/// Makes a sound as loud as a quiet voice, and lets it end without a click.
pub(crate) fn settle(samples: &mut [f32]) {
    let peak = samples.iter().fold(0.001_f32, |peak, s| peak.max(s.abs()));
    let last = samples.len().saturating_sub(BLOCK);
    for (position, sample) in samples.iter_mut().enumerate() {
        let fade = 1.0 - position.saturating_sub(last) as f32 / BLOCK as f32;
        *sample *= 0.22 / peak * fade;
    }
}

/// A plucked string.
struct Strand {
    /// The wave that runs along the string.
    wave: Vec<f32>,
    position: usize,
    /// Part of a sample that the length of the wave does not cover.
    rest: f32,
    /// What is left after every round.
    keep: f32,
    last: f32,
    /// The wooden body: one resonance.
    body: (f32, f32),
}

impl Strand {
    fn new(frequency: f32, fade: f32, seed: u32) -> Self {
        // Averaging two samples takes half a sample.
        let length = RATE as f32 / frequency - 0.5;
        let mut noise = seed.wrapping_mul(2_654_435_769);
        let mut dull = 0.0;
        let burst: Vec<f32> = (0..=length as usize)
            .map(|_| {
                noise ^= noise << 13;
                noise ^= noise >> 17;
                noise ^= noise << 5;
                // A soft finger instead of a hard one.
                dull += 0.45 * (noise as f32 / u32::MAX as f32 * 2.0 - 1.0 - dull);
                dull
            })
            .collect();
        // Plucked at a fifth of its length, a string lacks every fifth overtone.
        let point = burst.len() / 5;
        let wave = (0..burst.len())
            .map(|i| burst[i] - burst[(i + burst.len() - point) % burst.len()])
            .collect();
        Self {
            wave,
            position: 0,
            rest: length.fract(),
            // A thousandth is left after the time to fade away.
            keep: 0.001_f32.powf(1.0 / (frequency * fade)),
            last: 0.0,
            body: (0.0, 0.0),
        }
    }

    fn next(&mut self) -> f32 {
        let length = self.wave.len();
        let here = self.wave[self.position];
        let next = self.wave[(self.position + 1) % length];
        let sample = here + (next - here) * (1.0 - self.rest);
        self.wave[self.position] = self.keep * 0.5 * (sample + self.last);
        self.last = sample;
        self.position = (self.position + 1) % length;

        let (low, band) = &mut self.body;
        let speed = TAU * 180.0 / RATE as f32;
        *low += speed * *band;
        *band += speed * (sample - *low - 0.4 * *band);
        sample + 0.6 * *band
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sounds_are_neither_loud_nor_empty() {
        for (sound, _) in Sound::ALL {
            let samples = sound.render();
            let peak = samples.iter().fold(0.0_f32, |peak, s| peak.max(s.abs()));
            assert!((0.15..=0.23).contains(&peak), "{sound:?}: {peak}");
            let last = samples.last().copied().unwrap_or_default().abs();
            assert!(last < 0.002, "{sound:?} ends with a click");
        }
    }

    #[test]
    fn strings_are_in_tune() {
        for frequency in [D3, A3, D4, A4, D5] {
            let mut strand = Strand::new(frequency, 2.0, 1);
            let samples: Vec<f32> = (0..RATE as usize).map(|_| strand.next()).collect();
            // The wave looks the same after one round.
            let likeness = |shift: usize| -> f32 {
                samples[4800..24_000]
                    .iter()
                    .zip(&samples[4800 + shift..])
                    .map(|(a, b)| a * b)
                    .sum()
            };
            let round = RATE as f32 / frequency;
            let best = (round as usize - 8..round as usize + 8)
                .max_by(|a, b| likeness(*a).total_cmp(&likeness(*b)))
                .expect("there are some");
            assert!((best as f32 - round).abs() < 0.8, "{frequency}: {best}");
        }
    }
}
