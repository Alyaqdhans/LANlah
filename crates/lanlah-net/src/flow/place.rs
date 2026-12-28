//! What somebody who watches a stream needs next.
//!
//! Every picture builds on others. Whoever has missed something needs one that builds on nothing,
//! or on an older picture that they still have. On a slow line, that takes a while. If it was
//! given up because it is late, and another one was made instead, that would be late as well, and
//! nothing would ever arrive. So whatever somebody needs may take as long as it has to, unless it
//! was made for a much better line. If too much piles up behind it, they do not get anything else
//! until it is there. They see fewer pictures, but they always see something.

use std::time::{Duration, Instant};

use super::View;

/// How long somebody stays with a layer at least. Every time they have to go back to the
/// lighter one doubles that.
pub(super) const STAY: Duration = Duration::from_secs(4);
const STAY_MOST: Duration = Duration::from_secs(120);
/// How many older pictures somebody can name who has missed something.
pub const REMAINS: usize = 8;

/// What the next picture has to build on.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Fresh {
    /// On the one before it, because nobody misses anything.
    #[default]
    No,
    /// On nothing.
    Start,
    /// On one with any of these numbers. The newest one comes first.
    Older([Option<u32>; REMAINS]),
}

impl Fresh {
    /// What helps both somebody who needs this and somebody who needs something else.
    pub(super) fn and(self, other: Self) -> Self {
        match (self, other) {
            (Self::No, need) | (need, Self::No) => need,
            (Self::Start, _) | (_, Self::Start) => Self::Start,
            (Self::Older(some), Self::Older(others)) => {
                let some = some.into_iter().flatten();
                Self::older(some.filter(|number| others.contains(&Some(*number))))
            }
        }
    }

    /// One of these pictures is enough. If there are none, only a start helps.
    pub fn older(numbers: impl IntoIterator<Item = u32>) -> Self {
        let mut have = [None; REMAINS];
        let numbers = numbers.into_iter();
        for (place, number) in have.iter_mut().zip(numbers) {
            *place = Some(number);
        }
        if have[0].is_some() {
            Self::Older(have)
        } else {
            Self::Start
        }
    }

    /// Whether a picture helps that builds on another one, or on nothing.
    fn is_met_by(self, base: Option<u32>) -> bool {
        match self {
            Self::No => true,
            Self::Start => base.is_none(),
            Self::Older(have) => base.is_none() || have.contains(&base),
        }
    }
}

/// What of everything that waits for somebody should be forgotten.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Waste {
    /// All of it will be of use.
    Nothing,
    /// Everything apart from what was sent at this time. They need that before anything else.
    Rest(Instant),
    /// All of it. The oldest was sent at this time.
    Everything(Instant),
}

impl Waste {
    /// Whether something arrives nevertheless that was sent at this time.
    #[must_use]
    pub fn leaves(self, sent: Instant) -> bool {
        match self {
            Self::Nothing => true,
            Self::Rest(needed) => sent <= needed,
            Self::Everything(oldest) => sent < oldest,
        }
    }
}

/// Bits per second change the size of a picture less than one would think. Half of them make it
/// about 40 % smaller.
const SHRINKS: f64 = 0.7;
/// Another picture is only worth it if it has less than this share of the bytes.
const SMALLER: f64 = 0.4;

/// Something that somebody needs before anything else.
#[derive(Clone, Copy, Debug)]
struct Cure {
    sent: Instant,
    /// Its size, and how many bits per second there were when it was made.
    bytes: usize,
    bits: f64,
}

impl Cure {
    /// Whether another one is there sooner than the rest of this one. That can only be so if it
    /// was made for far more bits than the line can carry.
    fn is_too_large(&self, view: &View) -> bool {
        let share = (view.capacity() / self.bits.max(1.0)).powf(SHRINKS);
        let other = self.bytes as f64 * share;
        view.is_late() && share < SMALLER && view.backlog.first as f64 > other
    }
}

/// Which pictures somebody gets.
#[derive(Clone, Copy, Debug)]
pub struct Place {
    pub(super) layer: usize,
    /// Since when they get pictures of this layer, and for how long at least.
    pub(super) since: Instant,
    pub(super) stay: Duration,
    /// What they need before they can make use of other pictures.
    pub(super) needs: Fresh,
    /// What was sent to them that they need before anything else, unless it has left completely.
    cure: Option<Cure>,
}

impl Place {
    /// For somebody who begins to watch.
    #[must_use]
    pub const fn new(now: Instant) -> Self {
        Self {
            layer: 0,
            since: now,
            stay: STAY,
            needs: Fresh::Start,
            cure: None,
        }
    }

    /// They begin anew, and nothing that was sent to them is of any use.
    pub const fn restart(&mut self) {
        self.needs = Fresh::Start;
        self.cure = None;
    }

    /// They say that they have missed pictures of a layer, and which older ones they still have,
    /// the newest one first. One that builds on any of those is enough. If something like that is
    /// on its way already, they only do not know it yet.
    pub fn miss(&mut self, layer: usize, have: impl IntoIterator<Item = u32>) {
        if layer == self.layer && self.needs != Fresh::Start && self.cure.is_none() {
            self.needs = Fresh::older(have);
        }
    }

    /// Something was forgotten that waited for them. Apart from that, they have these pictures,
    /// the newest one first. If they have asked for something already, they know better.
    pub fn lose(&mut self, have: impl IntoIterator<Item = u32>) {
        if !self.is_waiting() {
            self.needs = Fresh::older(have);
        }
    }

    /// Whether they cannot make use of just any picture.
    const fn is_waiting(&self) -> bool {
        !matches!(self.needs, Fresh::No)
    }

    /// Whether they already get something that takes a while. Until then, nobody makes anything
    /// else for them.
    #[must_use]
    pub const fn is_busy(&self) -> bool {
        self.cure.is_some() && self.is_waiting()
    }

    /// Looks at what waits for them, and says what of it should be forgotten. A picture with
    /// which they could go on has about so many bytes. Do this often, and say afterwards what they
    /// [have lost](Self::lose).
    pub fn look(&mut self, now: Instant, view: &View, needed: usize) -> Waste {
        let oldest = now.checked_sub(view.backlog.age).unwrap_or(now);
        let has_left = view.backlog.bytes == 0;
        self.cure.take_if(|cure| has_left || oldest > cure.sent);
        match self.cure {
            Some(cure) if cure.is_too_large(view) => {
                self.cure = None;
                Waste::Everything(cure.sent)
            }
            Some(cure) if view.is_hopeless_after(needed) && !self.is_waiting() => {
                Waste::Rest(cure.sent)
            }
            None if view.is_hopeless(needed) => Waste::Everything(oldest),
            _ => Waste::Nothing,
        }
    }

    /// Since when they get pictures of their layer.
    #[must_use]
    pub const fn since(&self) -> Instant {
        self.since
    }

    /// From now on they get the pictures of another layer.
    pub(super) fn change(&mut self, now: Instant, layer: usize) {
        let time = now.saturating_duration_since(self.since);
        if layer > self.layer {
            // They were good enough for the other one only for a moment.
            let is_again = time < 4 * self.stay && self.stay > STAY;
            let stay = if is_again { self.stay } else { STAY };
            self.stay = (2 * stay).min(STAY_MOST);
        }
        self.layer = layer;
        self.since = now;
        self.restart();
    }

    /// The layer whose pictures they get.
    #[must_use]
    pub const fn layer(&self) -> usize {
        self.layer
    }

    /// Whether a picture is for them that builds on the one with the number `base`, or on
    /// nothing. When it is for them, they are expected to get it. Then this says whether anything
    /// that still waits for them is of no use any more. In that case, tell it how large the
    /// picture [is](Self::weigh).
    pub fn takes(&mut self, now: Instant, layer: usize, base: Option<u32>) -> Option<bool> {
        if layer != self.layer || self.is_busy() || !self.needs.is_met_by(base) {
            return None;
        }
        // Nothing takes the place of something that they need.
        let clears = self.cure.is_none() && (self.is_waiting() || base.is_none());
        if clears {
            self.cure = Some(Cure {
                sent: now,
                bytes: 0,
                bits: 0.0,
            });
        }
        self.needs = Fresh::No;
        Some(clears)
    }

    /// What they need has so many bytes, and was made for so many bits per second.
    pub fn weigh(&mut self, size: usize, rate: f64) {
        if let Some(cure) = &mut self.cure {
            (cure.bytes, cure.bits) = (size, rate);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::flow::Backlog;

    const LATE: Duration = Duration::from_millis(600);
    const BITS: f64 = 1e6;

    /// The way to somebody for whom so many bytes are waiting for so long, of which up to 1000
    /// belong to the oldest picture.
    fn view(bytes: usize, age: Duration) -> View {
        let first = bytes.min(1000);
        View {
            rate: 20_000.0,
            backlog: Backlog { bytes, first, age },
            wait: Duration::ZERO,
        }
    }

    #[test]
    fn whatever_somebody_needs_may_take_its_time() {
        let begin = Instant::now();
        let mut place = Place::new(begin);
        assert_eq!(place.takes(begin, 0, Some(7)), None);
        assert_eq!(place.takes(begin, 1, None), None);
        // The start takes the place of everything.
        assert_eq!(place.takes(begin, 0, None), Some(true));
        let soon = begin + LATE / 6;
        assert_eq!(place.takes(soon, 0, Some(1)), Some(false));
        assert_eq!(
            place.look(soon, &view(20_000, LATE / 6), 10),
            Waste::Nothing
        );
        // They have not seen anything yet, but that is no news.
        place.miss(0, []);
        assert_eq!(place.takes(soon, 0, Some(2)), Some(false));
        // Another start does not take its place either.
        assert_eq!(place.takes(soon, 0, None), Some(false));
        // Now it is late. What waits behind it still needs less time than something new.
        let late = begin + LATE;
        assert_eq!(place.look(late, &view(2200, LATE), 1000), Waste::Nothing);
        let waste = place.look(late, &view(20_000, LATE), 1000);
        assert_eq!(waste, Waste::Rest(begin));
        assert!(waste.leaves(begin) && !waste.leaves(soon));
        place.lose([1]);
        assert!(place.is_busy());
        for base in [None, Some(1), Some(9)] {
            assert_eq!(place.takes(late, 0, base), None);
        }
        let later = begin + 9 * LATE;
        assert_eq!(place.look(later, &view(900, 9 * LATE), 10), Waste::Nothing);
        assert!(place.is_busy());
        // As soon as it has left, they get something that they can go on with.
        assert_eq!(
            place.look(later, &view(0, Duration::ZERO), 10),
            Waste::Nothing
        );
        assert!(!place.is_busy());
        assert_eq!(place.takes(later, 0, Some(9)), None);
        assert_eq!(place.takes(later, 0, Some(1)), Some(true));
        // It has left as well as soon as something newer is the oldest that waits.
        let then = later + LATE / 6;
        assert_eq!(place.takes(then, 0, Some(10)), Some(false));
        assert_eq!(
            place.look(then, &view(900, Duration::ZERO), 10),
            Waste::Nothing
        );
        place.miss(0, [1]);
        assert_eq!(place.takes(then, 0, Some(11)), None);
        assert_eq!(place.takes(then, 0, Some(1)), Some(true));
    }

    #[test]
    fn what_piles_up_is_forgotten_if_something_new_is_there_sooner() {
        let begin = Instant::now();
        let mut place = Place::new(begin);
        assert_eq!(place.takes(begin, 0, None), Some(true));
        assert_eq!(
            place.look(begin, &view(0, Duration::ZERO), 10),
            Waste::Nothing
        );
        let later = begin + 2 * LATE;
        // One picture is late, but another one would be as large.
        assert_eq!(place.look(later, &view(1000, LATE), 900), Waste::Nothing);
        let waste = place.look(later, &view(5000, LATE), 900);
        let oldest = begin + LATE;
        assert_eq!(waste, Waste::Everything(oldest));
        assert!(waste.leaves(begin) && !waste.leaves(oldest));
        place.lose([4, 2]);
        assert!(!place.is_busy());
        // They know better what they have.
        place.miss(0, [2]);
        place.lose([4]);
        // What belongs to another layer is of no use.
        place.miss(1, [4]);
        assert_eq!(place.takes(later, 0, Some(4)), None);
        assert_eq!(place.takes(later, 0, Some(2)), Some(true));
        // Whoever begins anew does not care about any of that.
        place.restart();
        place.miss(0, [2]);
        assert_eq!(place.takes(later, 0, Some(2)), None);
        assert_eq!(place.takes(later, 0, None), Some(true));
    }

    #[test]
    fn what_was_made_for_a_better_line_is_made_once_more() {
        let begin = Instant::now();
        let mut place = Place::new(begin);
        assert_eq!(place.takes(begin, 0, None), Some(true));
        place.weigh(60_000, BITS);
        let late = begin + LATE;
        // A line that can carry this share of the bits.
        let way = |first, share: f64| View {
            rate: share * BITS / 8.0,
            backlog: Backlog {
                bytes: first + 100,
                first,
                age: LATE,
            },
            wait: Duration::ZERO,
        };
        // With nearly as many bits, another one would not be smaller.
        assert_eq!(place.look(late, &way(50_000, 0.7), 10_000), Waste::Nothing);
        // This one would, but there is not much left of the first one.
        assert_eq!(place.look(late, &way(15_000, 0.2), 10_000), Waste::Nothing);
        let waste = place.look(late, &way(50_000, 0.2), 10_000);
        assert_eq!(waste, Waste::Everything(begin));
        place.lose([]);
        assert!(!place.is_busy());
        // That does not go on for ever.
        assert_eq!(place.takes(late, 0, None), Some(true));
        place.weigh(20_000, 0.2 * BITS);
        let later = late + LATE;
        assert_eq!(place.look(later, &way(19_000, 0.2), 10_000), Waste::Nothing);
    }
}
