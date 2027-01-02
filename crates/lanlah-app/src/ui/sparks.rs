//! What flies off when a line is cut.
//!
//! Whoever can be reached stands on the line. When somebody goes, it is cut where they stood: its
//! ends snap back and swing like those of a string, crumbs fly up, fall and are gone within a
//! second. When many people go at once, for example because the own network is gone, one of them
//! says enough.

use std::cell::Cell;
use std::time::Duration;

use iced::time::Instant;
use iced::{Color, Point, Vector};

use super::motion::{self, gently};
use super::wire::{Path, Pen};

/// How many crumbs there are at least and at most. The further they fly, the more there are.
const FEWEST: f32 = 6.0;
const MOST: f32 = 18.0;
/// How long the last ones can be seen, in seconds.
const LIFE: f32 = 1.1;
/// When they are as high as they get.
const TOP: f32 = 0.34;
/// How long it flashes where the line is cut.
const FLASH: f32 = 0.2;
/// How soon a line that goes on is open, and when it has closed again.
const OPENS: f32 = 0.05;
const HEALS: f32 = 0.64;
/// How wide it is open at most, and how long the ends are that swing there.
const GAP: f32 = 52.0;
pub(super) const LOOSE: f32 = 44.0;
/// How quickly and how far they swing. One of them goes up first, and the other one is slower and
/// does not get as far.
const ENDS: [(f32, f32); 2] = [(17.0, -17.0), (13.0, 12.0)];
/// How far what flies off a whole line gets to each side, and up.
pub(super) const REACH: Vector = Vector::new(96.0, 60.0);
/// How long it takes until nothing is left of a line that ends there.
const PARTS: f32 = 0.5;
/// How far its loose ends hang down.
const DROOP: f32 = 3.0;

thread_local! {
    /// How many cuts there have been, so that none of them looks like the one before, and when the
    /// last one was.
    static LAST: Cell<(u64, Option<Instant>)> = const { Cell::new((0, None)) };
}

/// A cut that has just been made.
#[derive(Clone, Copy, Debug)]
pub(super) struct Sparks {
    /// How long ago, in seconds.
    age: f32,
    number: u64,
}

impl Sparks {
    /// Cuts a line. Nothing flies if nothing may move.
    pub(super) fn new() -> Option<Self> {
        if !motion::is_allowed() {
            return None;
        }
        let (number, _) = LAST.get();
        LAST.set((number + 1, Some(Instant::now())));
        Some(Self { age: 0.0, number })
    }

    /// The same, unless something was cut somewhere else a moment ago.
    pub(super) fn alone() -> Option<Self> {
        let (_, last) = LAST.get();
        let is_busy = last.is_some_and(|last| last.elapsed() < Duration::from_secs_f32(LIFE));
        if is_busy { None } else { Self::new() }
    }

    /// Where the ends of a line meet again, it only flashes.
    pub(super) fn glint() -> Option<Self> {
        motion::is_allowed().then_some(Self {
            age: 0.0,
            number: 0,
        })
    }

    /// Moves everything on. Returns whether there is still something to see.
    pub(super) fn step(&mut self, seconds: f32) -> bool {
        self.age += seconds;
        self.age < LIFE
    }

    /// The same for something that only flashes.
    pub(super) fn fade(&mut self, seconds: f32) -> bool {
        self.age += seconds;
        self.age < FLASH
    }

    /// How far a line is open there that closes again, from 0 to 1.
    fn gap(&self) -> f32 {
        let closed = gently((self.age - OPENS) / (HEALS - OPENS));
        (self.age / OPENS).min(1.0) * (1.0 - closed)
    }

    /// How far a line that goes on is open to each side of the cut, and how far down its two ends
    /// swing there.
    pub(super) fn ends(&self) -> (f32, [f32; 2]) {
        (GAP / 2.0 * self.gap(), self.swings())
    }

    /// How far to the side the two ends of a line swing that has just been cut, over a stretch of
    /// [`LOOSE`].
    pub(super) fn swings(&self) -> [f32; 2] {
        let left = self.gap() * (-3.0 * self.age).exp();
        ENDS.map(|(pace, size)| size * left * (pace * self.age).sin())
    }

    /// It flashes where a line is cut, and where its ends meet again.
    pub(super) fn flash(&self, pen: &mut Pen, at: Point, reach: f32, color: Color) {
        if self.age < FLASH {
            let share = self.age / FLASH;
            let radius = reach * (0.06 + 0.3 * share);
            let color = color.scale_alpha(0.8 * (1.0 - share));
            // Anything thinner would fall apart into dots.
            pen.ring(at, radius - 1.6 + 0.5 * share, radius, color);
        }
    }

    /// Draws what flies off around a cut. It gets as far as `reach` to both sides, and up.
    pub(super) fn draw(&self, pen: &mut Pen, cut: Point, reach: Vector, color: Color) {
        let count = (reach.x / 5.5).clamp(FEWEST, MOST) as u64;
        self.flash(pen, cut, reach.y, color);
        for index in 0..count {
            let chances = chances(self.number * MOST as u64 + index);
            let Some((at, share)) = self.crumb(chances, reach) else {
                continue;
            };
            let radius = (0.9 + 1.5 * chances[3]) * (1.0 - 0.45 * share);
            let color = color.scale_alpha(1.0 - share * share);
            // Whatever is quick leaves a trace.
            let earlier = Self {
                age: (self.age - 0.022).max(0.0),
                ..*self
            };
            if let Some((before, _)) = earlier.crumb(chances, reach)
                && at.distance(before) > 2.0 * radius
            {
                let trace = Path::through(
                    &[cut + (before - Point::ORIGIN), cut + (at - Point::ORIGIN)],
                    0.0,
                );
                pen.line(&trace, 1.4 * radius, color.scale_alpha(0.5));
            }
            pen.dot(cut + (at - Point::ORIGIN), radius, color);
        }
    }

    /// Where a crumb is, and how much of its life is over, if it is still there. It was thrown up,
    /// is slowed down and falls.
    fn crumb(&self, [life, side, lift, _]: [f32; 4], reach: Vector) -> Option<(Point, f32)> {
        let share = self.age / (LIFE * (0.55 + 0.45 * life));
        let rise = self.age / TOP;
        let height = reach.y * (0.3 + 0.7 * lift) * (2.0 * rise - rise * rise);
        let way = reach.x * (2.0 * side - 1.0) * (1.0 - (1.0 - share) * (1.0 - share));
        (share < 1.0).then_some((Point::new(way, -height), share))
    }

    /// Draws a line that is not there any more: both halves go back to where they began.
    pub(super) fn draw_halves(
        &self,
        pen: &mut Pen,
        [from, to]: [Point; 2],
        width: f32,
        color: Color,
    ) {
        let gone = gently(self.age / PARTS);
        if gone >= 1.0 {
            return;
        }
        let half = (to - from) * 0.5;
        let color = color.scale_alpha(1.0 - gone * gone);
        for (end, half) in [(from, half), (to, half * -1.0)] {
            let loose = end + half * (1.0 - gone) + Vector::new(0.0, DROOP * gone);
            pen.line(&Path::through(&[end, loose], 0.0), width, color);
        }
    }
}

/// Four numbers from 0 to 1 that look as if they were thrown.
fn chances(seed: u64) -> [f32; 4] {
    // SplitMix64: one step for every number.
    let mut state = seed.wrapping_mul(0x9e37_79b9_7f4a_7c15);
    [(); 4].map(|()| {
        state = state.wrapping_add(0x9e37_79b9_7f4a_7c15);
        let mut mixed = state;
        mixed = (mixed ^ (mixed >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
        mixed = (mixed ^ (mixed >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
        mixed ^= mixed >> 31;
        (mixed >> 40) as f32 / (1_u64 << 24) as f32
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_line_that_goes_on_closes_again() {
        let mut sparks = Sparks {
            age: 0.0,
            number: 1,
        };
        assert!(sparks.gap() < 0.01);
        let mut widest = 0.0_f32;
        let mut pictures = 0;
        while sparks.step(1.0 / 60.0) {
            widest = widest.max(sparks.gap());
            pictures += 1;
        }
        assert!(widest > 0.95 && sparks.gap() < 0.01, "{widest}");
        assert!((50..=70).contains(&pictures), "{pictures}");
    }

    #[test]
    fn no_two_crumbs_fly_the_same_way() {
        let all: Vec<_> = (0..MOST as u64 * 3).map(chances).collect();
        for (index, one) in all.iter().enumerate() {
            assert!(
                one.iter().all(|share| (0.0..1.0).contains(share)),
                "{one:?}"
            );
            assert!(!all[..index].contains(one));
        }
    }

    #[test]
    fn many_cuts_at_once_are_one() {
        assert!(Sparks::alone().is_some());
        assert!(Sparks::alone().is_none());
        // Whoever looks at a line that is cut sees that in any case.
        assert!(Sparks::new().is_some());
    }
}
