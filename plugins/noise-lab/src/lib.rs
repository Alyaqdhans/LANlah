//! More ways to remove noise.
//!
//! It shows how a plugin brings an engine of its own for something that LANlah does. The models
//! live in an instance of their own, which only reads what the page in the settings has kept.

use lanlah_plugin::*;
use nnnoiseless::DenoiseState;

/// How much of the noise is removed, in percent.
const STRENGTHS: [u8; 4] = [30, 50, 70, 90];
const USUAL: u8 = 70;
/// The network works with samples of 16 bits.
const LOUD: f32 = 32768.0;

struct NoiseLab;

fn strength() -> u8 {
    let kept = keep::get("strength").ok().flatten();
    let kept = kept.and_then(|kept| kept.first().copied());
    kept.filter(|kept| STRENGTHS.contains(kept))
        .unwrap_or(USUAL)
}

impl Plugin for NoiseLab {
    fn start() -> Result<Self, String> {
        Ok(Self)
    }

    fn draw(&mut self, _: &str) -> Drawing {
        let strengths = STRENGTHS.map(|percent| (percent.to_string(), format!("{percent} %")));
        let label = say(&[("en", "Removes"), ("ar", "تزيل")]);
        Drawing::new().choice("strength", label, strengths, Some(&strength().to_string()))
    }

    fn act(&mut self, deed: Deed) {
        let chosen = deed.value().parse().ok();
        if let Some(percent) = chosen.filter(|percent| STRENGTHS.contains(percent)) {
            complain(keep::set("strength", &[percent]));
            // The one that works at the moment does not know about it yet.
            complain(voice::renew());
        }
    }

    fn noise(model: &str) -> Option<Box<dyn Sound>> {
        let share = match model {
            "rnnoise" => 1.0,
            "gentle" => f32::from(strength()) / 100.0,
            _ => return None,
        };
        Some(Box::new(Cleaner {
            network: DenoiseState::new(),
            before: [0.0; DenoiseState::FRAME_SIZE],
            share,
        }))
    }
}

struct Cleaner {
    network: Box<DenoiseState<'static>>,
    /// The block before this one. What the network returns is that much later.
    before: [f32; DenoiseState::FRAME_SIZE],
    /// How much of the noise goes.
    share: f32,
}

impl Sound for Cleaner {
    fn run(&mut self, block: &mut [f32]) {
        let Ok(heard) = <&mut [f32; DenoiseState::FRAME_SIZE]>::try_from(block) else {
            return;
        };
        let loud = heard.map(|sample| sample * LOUD);
        let mut clean = [0.0; DenoiseState::FRAME_SIZE];
        self.network.process_frame(&mut clean, &loud);
        let before = std::mem::replace(&mut self.before, *heard);
        for ((sample, clean), before) in heard.iter_mut().zip(clean).zip(before) {
            *sample = clean / LOUD * self.share + before * (1.0 - self.share);
        }
    }
}

export!(NoiseLab);

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hiss_goes_and_the_gentle_one_leaves_some_of_it() {
        let run = |share| {
            let mut cleaner = Cleaner {
                network: DenoiseState::new(),
                before: [0.0; 480],
                share,
            };
            let mut state = 1_u32;
            let mut left = 0.0;
            for block in 0..600 {
                let mut heard = [0.0; 480].map(|_: f32| {
                    state ^= state << 13;
                    state ^= state >> 17;
                    state ^= state << 5;
                    (state as f32 / u32::MAX as f32 - 0.5) * 0.1
                });
                cleaner.run(&mut heard);
                // It takes a moment to find out what is noise.
                if block >= 500 {
                    left += heard.iter().map(|sample| sample * sample).sum::<f32>();
                }
            }
            left
        };
        let (all, some, none) = (run(1.0), run(0.5), run(0.0));
        assert!(all < some * 0.5 && some < none * 0.5, "{all} {some} {none}");
    }
}
