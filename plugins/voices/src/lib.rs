//! Changes how somebody sounds.

use std::f32::consts::TAU;

use lanlah_plugin::*;

/// Samples per second.
const RATE: f32 = 48_000.0;

struct Voices;

impl Plugin for Voices {
    fn start() -> Result<Self, String> {
        Ok(Self)
    }

    fn effect(name: &str) -> Option<Box<dyn Sound>> {
        Some(match name {
            "deep" => Box::new(Pitch::new(0.78)),
            "high" => Box::new(Pitch::new(1.45)),
            "robot" => Box::new(Robot::default()),
            "radio" => Box::new(Radio::new()),
            "hall" => Box::new(Hall::new()),
            _ => return None,
        })
    }
}

/// The last samples, for whoever wants to hear them again.
struct Memory {
    samples: Vec<f32>,
    next: usize,
}

impl Memory {
    fn new(length: usize) -> Self {
        Self {
            samples: vec![0.0; length],
            next: 0,
        }
    }

    fn push(&mut self, sample: f32) {
        self.samples[self.next] = sample;
        self.next = (self.next + 1) % self.samples.len();
    }

    /// What was heard that many samples ago, also between two of them.
    fn ago(&self, delay: f32) -> f32 {
        let length = self.samples.len();
        let whole = (delay as usize).min(length - 2);
        let share = delay - whole as f32;
        let at = |delay: usize| self.samples[(self.next + 2 * length - 1 - delay) % length];
        at(whole) * (1.0 - share) + at(whole + 1) * share
    }
}

/// Plays short pieces of the last moment faster or slower. Two of them take turns, so nobody
/// hears where one ends.
struct Pitch {
    memory: Memory,
    ratio: f32,
    /// Where the first piece is, from 0 to 1.
    phase: f32,
}

impl Pitch {
    /// Length of a piece, in samples.
    const PIECE: f32 = 1920.0;

    fn new(ratio: f32) -> Self {
        Self {
            memory: Memory::new(Self::PIECE as usize + 4),
            ratio,
            phase: 0.0,
        }
    }
}

impl Sound for Pitch {
    fn run(&mut self, block: &mut [f32]) {
        let step = (1.0 - self.ratio) / Self::PIECE;
        for sample in block {
            self.memory.push(*sample);
            let piece = |phase: f32| {
                let phase = phase.rem_euclid(1.0);
                // Quiet where it begins and ends.
                let loud = (phase * TAU / 2.0).sin();
                self.memory.ago(phase * Self::PIECE) * loud * loud
            };
            *sample = piece(self.phase) + piece(self.phase + 0.5);
            self.phase = (self.phase + step).rem_euclid(1.0);
        }
    }
}

/// Speaks on a single note, with a short echo as if out of a can.
struct Robot {
    memory: Memory,
    angle: f32,
}

impl Default for Robot {
    fn default() -> Self {
        Self {
            memory: Memory::new(512),
            angle: 0.0,
        }
    }
}

impl Sound for Robot {
    fn run(&mut self, block: &mut [f32]) {
        for sample in block {
            self.angle = (self.angle + 55.0 / RATE) % 1.0;
            // A wave with edges has more of a machine than a smooth one.
            let wave = ((self.angle * TAU).sin() * 3.0).clamp(-1.0, 1.0);
            let ringing = *sample * (0.35 + 0.65 * wave);
            let echo = self.memory.ago(310.0);
            self.memory.push(ringing + echo * 0.55);
            *sample = (ringing + echo * 0.6).clamp(-1.0, 1.0);
        }
    }
}

/// Lets only a part of all tones through.
#[derive(Default)]
struct Filter {
    /// What goes in, now and before, and what has come out before.
    take: [f32; 3],
    give: [f32; 2],
    heard: [f32; 2],
    said: [f32; 2],
}

impl Filter {
    /// As in the Audio EQ Cookbook of Robert Bristow-Johnson.
    fn new(frequency: f32, is_high: bool) -> Self {
        let (sin, cos) = (TAU * frequency / RATE).sin_cos();
        let alpha = sin / (2.0 * std::f32::consts::FRAC_1_SQRT_2);
        let scale = 1.0 / (1.0 + alpha);
        let edge = if is_high {
            (1.0 + cos) / 2.0
        } else {
            (1.0 - cos) / 2.0
        };
        let middle = if is_high { -2.0 * edge } else { 2.0 * edge };
        Self {
            take: [edge * scale, middle * scale, edge * scale],
            give: [-2.0 * cos * scale, (1.0 - alpha) * scale],
            ..Self::default()
        }
    }

    fn run(&mut self, sample: f32) -> f32 {
        let said =
            self.take[0] * sample + self.take[1] * self.heard[0] + self.take[2] * self.heard[1]
                - self.give[0] * self.said[0]
                - self.give[1] * self.said[1];
        self.heard = [sample, self.heard[0]];
        self.said = [said, self.said[0]];
        said
    }
}

struct Radio {
    filters: [Filter; 4],
}

impl Radio {
    fn new() -> Self {
        let filters = [
            (450.0, true),
            (450.0, true),
            (2600.0, false),
            (2600.0, false),
        ];
        Self {
            filters: filters.map(|(frequency, is_high)| Filter::new(frequency, is_high)),
        }
    }
}

impl Sound for Radio {
    fn run(&mut self, block: &mut [f32]) {
        for sample in block {
            let mut heard = *sample;
            for filter in &mut self.filters {
                heard = filter.run(heard);
            }
            // The tubes are not the best ones any more.
            *sample = (heard * 4.0).tanh() * 0.6;
        }
    }
}

/// Walls at different distances throw the voice back and forth.
struct Hall {
    walls: [Memory; 4],
    /// What every wall swallows of the high tones.
    soft: [f32; 4],
}

impl Hall {
    /// In samples. They have no common measure, so no tone stands out.
    const DISTANCES: [usize; 4] = [2131, 2999, 3727, 4591];

    fn new() -> Self {
        Self {
            walls: Self::DISTANCES.map(Memory::new),
            soft: [0.0; 4],
        }
    }
}

impl Sound for Hall {
    fn run(&mut self, block: &mut [f32]) {
        for sample in block {
            let mut heard = [0.0; 4];
            for ((heard, wall), soft) in heard.iter_mut().zip(&self.walls).zip(&mut self.soft) {
                let sound = wall.samples[wall.next];
                *soft += 0.45 * (sound - *soft);
                *heard = *soft;
            }
            let sum: f32 = heard.iter().sum();
            for (wall, heard) in self.walls.iter_mut().zip(heard) {
                // Every wall hears what all of them say.
                wall.push(*sample * 0.5 + (heard - sum * 0.5) * 0.82);
            }
            *sample = (*sample * 0.75 + sum * 0.32).clamp(-1.0, 1.0);
        }
    }
}

export!(Voices);

#[cfg(test)]
mod tests {
    use super::*;

    /// How often a tone goes up through zero in a second.
    fn pitch(sound: &mut dyn Sound, frequency: f32) -> usize {
        let mut angle = 0.0_f32;
        let mut all = Vec::new();
        for _ in 0..200 {
            let mut block = [0.0; 480].map(|_: f32| {
                angle = (angle + frequency / RATE) % 1.0;
                (angle * TAU).sin() * 0.5
            });
            sound.run(&mut block);
            all.extend(block);
        }
        let last = &all[all.len() - 48_000..];
        last.windows(2)
            .filter(|pair| pair[0] < 0.0 && pair[1] >= 0.0)
            .count()
    }

    #[test]
    fn a_voice_becomes_higher_or_deeper() {
        for ratio in [0.78, 1.45] {
            let heard = pitch(&mut Pitch::new(ratio), 440.0) as f32;
            assert!((heard / 440.0 - ratio).abs() < 0.08, "{ratio}: {heard}");
        }
    }

    #[test]
    fn nothing_becomes_too_loud_or_rings_for_ever() {
        for name in ["deep", "high", "robot", "radio", "hall"] {
            let mut sound = Voices::effect(name).unwrap();
            let mut loudest = 0.0_f32;
            for block in 0..600 {
                let mut heard = [0.0_f32; 480];
                if block < 300 {
                    for (at, sample) in heard.iter_mut().enumerate() {
                        *sample = ((block * 480 + at) as f32 * 0.02).sin() * 0.9;
                    }
                }
                sound.run(&mut heard);
                let loud = heard
                    .iter()
                    .fold(0.0_f32, |loud, sample| loud.max(sample.abs()));
                assert!(loud.is_finite() && loud <= 1.3, "{name}: {loud}");
                loudest = if block > 550 { loudest.max(loud) } else { 0.0 };
            }
            assert!(loudest < 0.01, "{name}: {loudest}");
        }
        assert!(Voices::effect("other").is_none());
    }
}
