//! How good a show should be, and what to do without when there is not enough
//! room for that.

use std::time::{Duration, Instant};

use crate::codec::Recipe;
use crate::picture::Size;

/// What matters most in a show.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Focus {
    /// Everything can be read, even if it moves less often.
    #[default]
    Sharpness,
    /// Everything moves smoothly, even if it is less sharp.
    Motion,
}

/// How good a show should be at most.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Fidelity {
    /// Height in pixels at most. Nothing leaves it as it is.
    pub height: Option<u32>,
    /// Pictures per second at most.
    pub rate: u32,
    /// Bits per second at most. Nothing finds a good value for the size.
    pub bits: Option<u32>,
    /// What to keep when there is not enough room.
    pub focus: Focus,
}

impl Default for Fidelity {
    fn default() -> Self {
        Self {
            height: Some(1080),
            rate: 60,
            bits: None,
            focus: Focus::default(),
        }
    }
}

/// More bits for every pixel can hardly be seen.
const PLENTY: f64 = 0.16;
/// Bits per second that are never exceeded without a wish.
const MOST: f64 = 60e6;
/// Below this many bits for every pixel, movement falls apart.
const POOR: f64 = 0.035;
/// Letters do not move, so they need fewer bits.
const POOR_STILL: f64 = 0.02;
/// How much better things must be before more is tried.
const MARGIN: f64 = 1.5;
/// How long they have to be better.
const TRIAL: Duration = Duration::from_secs(3);
/// Sides of the smaller sizes, compared to the full one.
const SIZES: [f64; 5] = [1.0, 0.75, 0.5, 0.375, 0.25];
/// Pictures per second compared to the wish.
const RATES: [f64; 5] = [1.0, 0.75, 0.5, 0.25, 0.125];

impl Fidelity {
    /// Bits per second at most for something of this size.
    #[must_use]
    pub fn most(&self, source: Size) -> u32 {
        self.bits.unwrap_or_else(|| {
            let size = self.size(source, Size::new(u32::MAX, u32::MAX));
            (size.pixels() as f64 * f64::from(self.rate) * PLENTY).min(MOST) as u32
        })
    }

    /// The largest size for a source that is shown in a place of this size.
    fn size(&self, source: Size, room: Size) -> Size {
        let height = self.height.unwrap_or(u32::MAX).min(room.height);
        source.within(Size::new(room.width, height))
    }
}

/// Finds out how to use the bits of a show.
#[derive(Clone, Debug, Default)]
pub(crate) struct Tailor {
    /// How much is left out, as a place in the lists above.
    step: usize,
    /// Since when more would be possible.
    better: Option<Instant>,
}

impl Tailor {
    /// Decides again. `room` is the largest place it is shown in.
    pub(crate) fn fit(
        &mut self,
        now: Instant,
        source: Size,
        room: Size,
        fidelity: &Fidelity,
        bits: u32,
    ) -> Recipe {
        let full = fidelity.size(source, room);
        let needs = |step: usize| {
            let (size, rate, poor) = Self::leave_out(step, full, fidelity);
            size.pixels() as f64 * f64::from(rate) * poor
        };
        let bits_now = f64::from(bits);
        while self.step + 1 < SIZES.len() && needs(self.step) > bits_now {
            self.step += 1;
            self.better = None;
        }
        if self.step > 0 && needs(self.step - 1) * MARGIN < bits_now {
            let since = *self.better.get_or_insert(now);
            if now.saturating_duration_since(since) >= TRIAL {
                self.step -= 1;
                self.better = None;
            }
        } else {
            self.better = None;
        }
        let (size, rate, _) = Self::leave_out(self.step, full, fidelity);
        Recipe { size, rate, bits }
    }

    fn leave_out(step: usize, full: Size, fidelity: &Fidelity) -> (Size, u32, f64) {
        match fidelity.focus {
            Focus::Motion => {
                let shrink = |side: u32| (f64::from(side) * SIZES[step]).round() as u32;
                let size = full.within(Size::new(shrink(full.width), shrink(full.height)));
                (size, fidelity.rate, POOR)
            }
            Focus::Sharpness => {
                let rate = (f64::from(fidelity.rate) * RATES[step]).round() as u32;
                (full, rate.clamp(1, 240), POOR_STILL)
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SCREEN: Size = Size::new(2560, 1440);
    const ANYWHERE: Size = Size::new(9999, 9999);

    fn fit(focus: Focus, bits: u32, room: Size) -> Recipe {
        let fidelity = Fidelity {
            focus,
            ..Fidelity::default()
        };
        Tailor::default().fit(Instant::now(), SCREEN, room, &fidelity, bits)
    }

    #[test]
    fn there_is_a_good_number_of_bits_for_every_size() {
        let most = |height, rate| {
            let fidelity = Fidelity {
                height,
                rate,
                ..Fidelity::default()
            };
            fidelity.most(SCREEN) / 1_000_000
        };
        assert_eq!(most(Some(1080), 60), 19);
        assert_eq!(most(Some(720), 30), 4);
        assert_eq!(most(None, 144), 60);
    }

    #[test]
    fn nobody_gets_more_than_they_can_show() {
        let recipe = fit(Focus::Motion, 20_000_000, Size::new(1000, 600));
        assert_eq!(recipe.size, Size::new(1000, 562));
        let recipe = fit(Focus::Motion, 20_000_000, ANYWHERE);
        assert_eq!((recipe.size, recipe.rate), (Size::new(1920, 1080), 60));
    }

    #[test]
    fn text_stays_sharp_and_games_stay_fluid() {
        let motion = fit(Focus::Motion, 2_000_000, ANYWHERE);
        assert_eq!((motion.size, motion.rate), (Size::new(960, 540), 60));
        let text = fit(Focus::Sharpness, 1_000_000, ANYWHERE);
        assert_eq!((text.size, text.rate), (Size::new(1920, 1080), 15));
        // Even next to nothing leads to something.
        let least = fit(Focus::Motion, 1, ANYWHERE);
        assert_eq!(least.size, Size::new(480, 270));
    }

    #[test]
    fn it_does_not_go_back_and_forth() {
        let start = Instant::now();
        let mut tailor = Tailor::default();
        let fidelity = Fidelity {
            focus: Focus::Motion,
            ..Fidelity::default()
        };
        let mut fit = |seconds: f32, bits| {
            let now = start + Duration::from_secs_f32(seconds);
            tailor
                .fit(now, SCREEN, ANYWHERE, &fidelity, bits)
                .size
                .height
        };
        assert_eq!(fit(0.0, 10_000_000), 1080);
        assert_eq!(fit(1.0, 4_000_000), 810);
        // A little more is not enough, and a lot more has to last.
        assert_eq!(fit(9.0, 5_000_000), 810);
        assert_eq!(fit(10.0, 12_000_000), 810);
        assert_eq!(fit(11.0, 5_000_000), 810);
        assert_eq!(fit(12.0, 12_000_000), 810);
        assert_eq!(fit(14.9, 12_000_000), 810);
        assert_eq!(fit(15.1, 12_000_000), 1080);
    }
}
