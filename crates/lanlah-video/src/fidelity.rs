//! How good a show should be, and what to do without when there is not enough
//! room for that.

use std::time::{Duration, Instant};

use crate::codec::{Content, Recipe};
use crate::picture::Size;

/// What matters most in a show.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Focus {
    /// Whatever suits what is shown at the moment.
    #[default]
    Automatic,
    /// Everything can be read, even if it moves less often.
    Sharpness,
    /// Everything moves smoothly, even if it is less sharp.
    Motion,
}

/// Who encodes a show.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum EncodedBy {
    /// The processor as long as everything can be read, and the graphics adapter as soon as
    /// everything moves.
    #[default]
    Automatic,
    /// The processor, whose pictures need the fewest bits.
    Processor,
    /// The graphics adapter if it can, which leaves the processor to others.
    Adapter,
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
    /// Who encodes it, if everybody who watches can decode that.
    pub encoded_by: EncodedBy,
    /// Whether the mouse pointer can be seen.
    pub has_pointer: bool,
}

impl Default for Fidelity {
    fn default() -> Self {
        Self {
            height: Some(1080),
            rate: 60,
            bits: None,
            focus: Focus::default(),
            encoded_by: EncodedBy::default(),
            has_pointer: true,
        }
    }
}

/// More bits for every pixel can hardly be seen. Most scenes do not even need half of that, and then
/// an encoder stops by itself. But a meadow in a game still looks better with so many.
const PLENTY: f64 = 0.32;
/// Bits per second that are never exceeded without a wish.
const MOST: f64 = 100e6;
/// Below this many bits for every pixel, movement falls apart, if nobody knows better. That is so
/// in a wild scene, where a smaller size looks as good as the full one. In a film it takes half of
/// that, and less in a calm scene, and then a smaller size only makes everything worse. Some
/// encoders know how much it is.
const POOR: f64 = 0.035;
const POOREST: f64 = 0.002;
const RICHEST: f64 = 0.05;
/// Letters do not move, so they need far fewer bits.
const POOR_STILL: f64 = 0.006;
/// How much better things must be before more is tried.
const MARGIN: f64 = 1.5;
/// How long they have to be better. When more was tried in vain, it takes twice as long the next
/// time, up to the second value.
const TRIAL: Duration = Duration::from_secs(3);
const LONGEST_TRIAL: Duration = Duration::from_secs(48);
/// In the beginning, nobody knows yet how much there is. So for the first while, it only takes
/// a moment.
const BEGINNING: Duration = Duration::from_secs(5);
const FIRST_TRIAL: Duration = Duration::from_secs(1);
/// More was tried in vain if it did not last for this long.
const PROOF: Duration = Duration::from_secs(10);
/// Whoever was wild is not believed at once that they are calm now: after so many seconds, a third
/// of it is left.
const CALMING: f64 = 6.0;
/// Seconds that the bits are averaged over. Every change begins with a large picture, and for a
/// moment there is nearly no room for others. That does not mean anything.
const LOOK_BACK: f64 = 1.5;
/// With less than this share of what is needed, everything piles up. Then nobody waits longer
/// than this.
const FAR_LESS: f64 = 0.33;
const EMERGENCY: Duration = Duration::from_millis(400);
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
#[derive(Clone, Debug)]
pub(crate) struct Tailor {
    /// How much is left out, as a place in the lists above.
    step: usize,
    /// Bits per second that there usually are, and when they were looked at last.
    usual: Option<(Instant, f64)>,
    /// Bits that every pixel needs, if that is known.
    demand: Option<Demand>,
    /// Since when there is far less than needed.
    short: Option<Instant>,
    /// Since when more would be possible, and for how long it has to be.
    better: Option<Instant>,
    trial: Duration,
    /// When more was tried last.
    tried: Option<Instant>,
    /// When the show has begun.
    begun: Option<Instant>,
}

/// Bits that every pixel of what is shown needs.
#[derive(Clone, Copy, Debug)]
struct Demand {
    /// When it was looked at last.
    seen: Instant,
    /// On average, and at worst lately.
    usual: f64,
    most: f64,
}

impl Demand {
    /// It is that much now.
    fn note(&mut self, now: Instant, demand: f64) {
        let passed = now.saturating_duration_since(self.seen).as_secs_f64();
        self.seen = now;
        self.usual += (demand - self.usual) * (1.0 - (-passed / LOOK_BACK).exp());
        self.most = self.usual.max(self.most * (-passed / CALMING).exp());
    }
}

impl Default for Tailor {
    fn default() -> Self {
        Self {
            step: 0,
            usual: None,
            demand: None,
            short: None,
            better: None,
            trial: TRIAL,
            tried: None,
            begun: None,
        }
    }
}

impl Tailor {
    /// Decides again. `room` is the largest place it is shown in.
    pub(crate) fn fit(
        &mut self,
        now: Instant,
        source: Size,
        room: Size,
        fidelity: &Fidelity,
        content: Content,
        bits: u32,
    ) -> Recipe {
        let full = fidelity.size(source, room);
        let needs_with = |step: usize, demand: Option<f64>| {
            let (size, rate, poor) = Self::leave_out(step, full, fidelity, content);
            let known = demand.filter(|_| content == Content::Lively);
            size.pixels() as f64 * f64::from(rate) * known.unwrap_or(poor)
        };
        let demand = self.demand;
        let needs = |step: usize| needs_with(step, demand.map(|demand| demand.usual));
        let bits_now = f64::from(bits);
        let usual = self.average(now, bits_now);
        let passed = |since: Instant| now.saturating_duration_since(since);
        let is_short = FAR_LESS * needs(self.step) > bits_now;
        self.short = is_short.then(|| self.short.unwrap_or(now));
        let is_urgent = self.short.is_some_and(|since| passed(since) >= EMERGENCY);
        if needs(self.step) > usual.max(bits_now) || is_urgent {
            let before = self.step;
            while self.step + 1 < SIZES.len() && needs(self.step) > bits_now {
                self.step += 1;
            }
            if let Some(tried) = self.tried.filter(|_| self.step > before) {
                self.trial = if passed(tried) < PROOF {
                    (2 * self.trial).min(LONGEST_TRIAL)
                } else {
                    TRIAL
                };
            }
            self.better = None;
            return self.recipe(full, fidelity, content, bits);
        }
        // Every change needs a large picture, so it should be the only one.
        let has_room = |step: &usize| {
            let most = needs_with(*step, demand.map(|demand| demand.most));
            most * MARGIN < usual.min(bits_now)
        };
        let best = (0..self.step).find(has_room);
        let since = best.map(|_| self.better.unwrap_or(now));
        self.better = since;
        let trial = if passed(*self.begun.get_or_insert(now)) < BEGINNING {
            FIRST_TRIAL
        } else {
            self.trial
        };
        if let (Some(best), Some(since)) = (best, since)
            && passed(since) >= trial
        {
            self.step = best;
            self.better = None;
            self.tried = Some(now);
        }
        self.recipe(full, fidelity, content, bits)
    }

    /// What is shown needs so many bits for every pixel, if the encoder knows that.
    pub(crate) fn note_demand(&mut self, now: Instant, demand: Option<f64>) {
        let Some(demand) = demand else {
            return;
        };
        let demand = demand.clamp(POOREST, RICHEST);
        let known = self.demand.get_or_insert(Demand {
            seen: now,
            usual: demand,
            // Nobody knows yet whether it stays like that.
            most: f64::midpoint(demand, POOR),
        });
        known.note(now, demand);
    }

    /// What is left of the full size and rate at the moment.
    fn recipe(&self, full: Size, fidelity: &Fidelity, content: Content, bits: u32) -> Recipe {
        let (size, rate, _) = Self::leave_out(self.step, full, fidelity, content);
        Recipe {
            size,
            full,
            rate,
            bits,
            most: bits,
            content,
            by: fidelity.encoded_by,
            has_spares: false,
            patience: Duration::ZERO,
        }
    }

    /// How many bits there usually are, now that there are so many.
    fn average(&mut self, now: Instant, bits: f64) -> f64 {
        let (before, average) = self.usual.unwrap_or((now, bits));
        let passed = now.saturating_duration_since(before).as_secs_f64();
        let average = average + (bits - average) * (1.0 - (-passed / LOOK_BACK).exp());
        self.usual = Some((now, average));
        average
    }

    fn leave_out(
        step: usize,
        full: Size,
        fidelity: &Fidelity,
        content: Content,
    ) -> (Size, u32, f64) {
        match content {
            Content::Lively => {
                let shrink = |side: u32| (f64::from(side) * SIZES[step]).round() as u32;
                let size = full.within(Size::new(shrink(full.width), shrink(full.height)));
                (size, fidelity.rate, POOR)
            }
            Content::Still => {
                let rate = (f64::from(fidelity.rate) * RATES[step]).round() as u32;
                (full, rate.clamp(1, 240), POOR_STILL)
            }
        }
    }
}

/// Every size that a show of this source can have, beginning with the largest.
#[cfg(test)]
pub(crate) fn sizes(source: Size) -> impl Iterator<Item = Size> {
    let heights = [None, Some(1440), Some(1080), Some(720), Some(480)];
    heights.into_iter().flat_map(move |height| {
        let fidelity = Fidelity {
            height,
            ..Fidelity::default()
        };
        let full = fidelity.size(source, Size::new(u32::MAX, u32::MAX));
        (0..SIZES.len())
            .map(move |step| Tailor::leave_out(step, full, &fidelity, Content::Lively).0)
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    const SCREEN: Size = Size::new(2560, 1440);
    const ANYWHERE: Size = Size::new(9999, 9999);

    fn fit(content: Content, bits: u32, room: Size) -> Recipe {
        let fidelity = Fidelity::default();
        Tailor::default().fit(Instant::now(), SCREEN, room, &fidelity, content, bits)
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
        assert_eq!(most(Some(1080), 60), 39);
        assert_eq!(most(Some(720), 30), 8);
        assert_eq!(most(None, 144), 100);
    }

    #[test]
    fn nobody_gets_more_than_they_can_show() {
        let recipe = fit(Content::Lively, 20_000_000, Size::new(1000, 600));
        assert_eq!(recipe.size, Size::new(1000, 562));
        let recipe = fit(Content::Lively, 20_000_000, ANYWHERE);
        assert_eq!((recipe.size, recipe.rate), (Size::new(1920, 1080), 60));
    }

    #[test]
    fn text_stays_sharp_and_games_stay_fluid() {
        let motion = fit(Content::Lively, 2_000_000, ANYWHERE);
        assert_eq!((motion.size, motion.rate), (Size::new(960, 540), 60));
        let text = fit(Content::Still, 400_000, ANYWHERE);
        assert_eq!((text.size, text.rate), (Size::new(1920, 1080), 30));
        // Even next to nothing leads to something.
        let least = fit(Content::Lively, 1, ANYWHERE);
        assert_eq!(least.size, Size::new(480, 270));
    }

    /// Lets a line change, picture by picture: for so many seconds, there are so many megabits
    /// per second. Returns the heights of the pictures and how long they were like that.
    fn follow(line: &[(f32, f32)]) -> Vec<(u32, f32)> {
        const STEP: f32 = 0.02;
        let mut tailor = Tailor::default();
        let (mut now, fidelity) = (Instant::now(), Fidelity::default());
        let mut heights: Vec<(u32, f32)> = Vec::new();
        for (seconds, megabits) in line {
            for _ in 0..(seconds / STEP).round() as u32 {
                now += Duration::from_secs_f32(STEP);
                let bits = (megabits * 1e6) as u32;
                let recipe = tailor.fit(now, SCREEN, ANYWHERE, &fidelity, Content::Lively, bits);
                match heights.last_mut() {
                    Some((height, time)) if *height == recipe.size.height => *time += STEP,
                    _ => heights.push((recipe.size.height, STEP)),
                }
            }
        }
        heights
    }

    #[test]
    fn it_does_not_go_back_and_forth() {
        // A little more is not enough, and a lot more has to last.
        let line = [
            (5.0, 10.0),
            (6.0, 4.0),
            (20.0, 5.0),
            (2.0, 12.0),
            (5.0, 5.0),
        ];
        let heights = follow(&line);
        assert_eq!(heights.len(), 2, "{heights:?}");
        assert_eq!((heights[0].0, heights[1].0), (1080, 810), "{heights:?}");
        // The sooner, the less there is.
        assert!((8.0..10.0).contains(&heights[0].1), "{heights:?}");
        let much_less = follow(&[(5.0, 10.0), (5.0, 0.5)]);
        assert_eq!(much_less.len(), 2, "{much_less:?}");
        assert!((5.3..5.5).contains(&much_less[0].1), "{much_less:?}");
        // When there is enough for a while, everything comes back.
        let line = [(5.0, 10.0), (6.0, 4.0), (12.0, 12.0)];
        let heights: Vec<_> = follow(&line).iter().map(|(height, _)| *height).collect();
        assert_eq!(heights, [1080, 810, 1080]);
    }

    #[test]
    fn a_show_soon_finds_its_size() {
        // The network only finds out little by little how much there is room for.
        let climb = [(0.2, 2.0), (0.2, 3.2), (0.2, 5.0), (0.2, 8.0), (5.0, 12.0)];
        let heights = follow(&climb);
        assert_eq!(heights.len(), 2, "{heights:?}");
        assert_eq!((heights[0].0, heights[1].0), (540, 1080), "{heights:?}");
        assert!(heights[0].1 < 2.5, "{heights:?}");
    }

    #[test]
    fn a_short_shortage_changes_nothing() {
        // That is what happens after every large picture, as it was measured.
        let round = [(3.0, 6.0), (0.25, 3.0), (0.25, 1.6), (0.25, 3.3)];
        let line: Vec<_> = round.into_iter().cycle().take(40).collect();
        assert_eq!(follow(&line).len(), 1);
    }

    #[test]
    fn calm_scenes_stay_large() {
        let fidelity = Fidelity::default();
        let mut tailor = Tailor::default();
        let mut now = Instant::now();
        // So many seconds with so many bits for every pixel that are needed, and one megabit per
        // second. Returns the heights of all pictures.
        let mut run = |seconds: u32, demand: Option<f64>| {
            let mut heights = Vec::new();
            for _ in 0..seconds * 50 {
                now += Duration::from_millis(20);
                tailor.note_demand(now, demand);
                let lively = Content::Lively;
                let recipe = tailor.fit(now, SCREEN, ANYWHERE, &fidelity, lively, 1_000_000);
                if heights.last() != Some(&recipe.size.height) {
                    heights.push(recipe.size.height);
                }
            }
            heights
        };
        // As long as nobody knows what it is, it could be a wild one.
        assert_eq!(run(3, None), [406]);
        // This one does not need more.
        assert_eq!(run(30, Some(0.003)).last(), Some(&1080));
        // A moment of something else changes nothing, and it does not come back for a while if
        // that lasts.
        assert_eq!(run(30, Some(0.003)), [1080]);
        assert_eq!(run(10, Some(0.035)).last(), Some(&406));
        assert_eq!(run(2, Some(0.003)), [406]);
        assert_eq!(run(60, Some(0.003)).last(), Some(&1080));
    }

    #[test]
    fn what_did_not_work_is_tried_less_and_less() {
        // There seems to be enough, but only as long as it is not used.
        let round = [(6.0, 7.0), (2.0, 3.0)];
        let line: Vec<_> = round.into_iter().cycle().take(100).collect();
        let heights = follow(&line);
        let tries = heights.iter().filter(|(height, _)| *height == 1080);
        assert!(tries.count() < 12, "{heights:?}");
    }
}
