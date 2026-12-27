//! Decides which pictures everybody who watches a stream gets.
//!
//! Encoding is expensive, so everybody gets the same pictures if possible. When
//! somebody has much less room than others, there is a second layer with lighter
//! pictures, so that they do not spoil it for everybody else. The [`Crew`] of the
//! first layer hands its pictures around when there are too many viewers for a
//! single line.

use std::time::{Duration, Instant};

use super::crew::{Crew, Deal, Reach, Stuck, Watcher};
use super::{Pilot, View};

/// How many layers there are at most.
pub const LAYERS: usize = 2;
/// Somebody with less than this share of the room of the best connection gets
/// lighter pictures.
const FAR_BEHIND: f64 = 0.33;
/// And with more than this share, they get the good ones again.
const CLOSE: f64 = 0.5;
/// How long somebody stays with a layer at least. Every time they have to go back to the
/// lighter one doubles that.
const STAY: Duration = Duration::from_secs(4);
const STAY_MOST: Duration = Duration::from_secs(120);
/// While pictures are handed around, lighter ones go straight to those who need them. They have
/// this share of the bits at most, and all of them together take this share of the line.
const LIGHTER: f64 = 0.6;
const ASIDE: f64 = 0.25;
/// Fresh starts are large, so there is some time between them.
const FRESH: Duration = Duration::from_millis(300);
/// How long they wait until it is known how much fits through the line, if whole pictures may be
/// too much. Otherwise the first one would fill it at once.
const CURIOUS: Duration = Duration::from_millis(400);

/// Which pictures somebody gets.
#[derive(Clone, Copy, Debug)]
pub struct Place {
    layer: usize,
    /// Since when they get pictures of this layer, and for how long at least.
    since: Instant,
    stay: Duration,
    /// Whether they cannot do anything with a picture that builds on others.
    needs_start: bool,
}

impl Place {
    /// For somebody who begins to watch.
    #[must_use]
    pub const fn new(now: Instant) -> Self {
        Self {
            layer: 0,
            since: now,
            stay: STAY,
            needs_start: true,
        }
    }

    /// They have missed pictures, and only one that builds on no other helps.
    pub const fn restart(&mut self) {
        self.needs_start = true;
    }

    /// From now on they get the pictures of another layer.
    fn change(&mut self, now: Instant, layer: usize) {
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

    /// Whether a picture is for them. `is_start` says that it does not build on
    /// any other. When it is for them, they are expected to get it.
    pub fn takes(&mut self, layer: usize, is_start: bool) -> bool {
        let takes = self.layer == layer && (is_start || !self.needs_start);
        self.needs_start &= !takes;
        takes
    }
}

/// What a layer has to look like.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Cut {
    /// Bits per second.
    pub bits: f64,
    /// Whether the next picture may not build on any other.
    pub is_start: bool,
}

/// In which way somebody gets their pictures.
#[derive(Clone, Debug)]
pub enum Part<K> {
    /// Whole ones, over a line that nobody else has to share, like in a local network.
    Near,
    /// Whole ones, over the same line as others, because they do not know pieces.
    Whole,
    /// Pieces, if that helps. They can hand some of them on if it is known what they can do.
    Pieces(Option<Reach<K>>),
}

/// Somebody who watches a stream.
#[derive(Debug)]
pub struct Seat<'a, K> {
    /// Who they are.
    pub who: K,
    /// Which pictures they get.
    pub place: &'a mut Place,
    /// How the connection to them is doing.
    pub view: View,
    /// In which way they get their pictures.
    pub part: Part<K>,
}

/// Decides which pictures everybody who watches a stream gets. People are known by their `K`.
#[derive(Clone, Debug)]
pub struct Director<K> {
    pilots: [Pilot; LAYERS],
    /// When a layer got a fresh start.
    fresh: [Option<Instant>; LAYERS],
    crew: Crew<K>,
    /// Since when it would be of use to know how much fits through the line.
    curious: Option<Instant>,
}

impl<K> Default for Director<K> {
    fn default() -> Self {
        Self {
            pilots: Default::default(),
            fresh: [None; LAYERS],
            crew: Crew::default(),
            curious: None,
        }
    }
}

impl<K: Copy + Ord> Director<K> {
    /// Looks at everybody who watches, and says what every layer has to look like
    /// from now on that somebody gets. None of them has more than `most` bits per
    /// second. So many bytes per second can leave here, if that is `known`. Do this ten
    /// times a second, and twice as often while the crew [is needed](Self::needs_help).
    ///
    /// Drop what waits for those whose view [is hopeless](View::is_hopeless).
    pub fn direct(
        &mut self,
        now: Instant,
        known: Option<f64>,
        everybody: &mut [Seat<'_, K>],
        most: f64,
    ) -> [Option<Cut>; LAYERS] {
        let is_sharing = self.crew.is_sharing();
        let best = everybody
            .iter()
            .map(|seat| seat.view.rate)
            .fold(0.0, f64::max)
            .min(most / 8.0);
        for seat in everybody.iter_mut() {
            let place = &mut *seat.place;
            if seat.view.is_hopeless() {
                place.restart();
            }
            let has_pieces =
                is_sharing && place.layer == 0 && self.crew.circle().contains(&seat.who);
            let is_behind = has_pieces && self.crew.is_behind(now, seat.who);
            let layer = if has_pieces {
                // Next to nothing comes straight to them, which says nothing about their line.
                usize::from(is_behind)
            } else {
                arrange(place.layer, seat.view.rate / best.max(1.0))
            };
            let stay = match layer {
                0 => place.stay,
                // They see nothing until then.
                _ if is_behind => Duration::ZERO,
                _ => STAY,
            };
            if layer != place.layer && now.saturating_duration_since(place.since) >= stay {
                place.change(now, layer);
            }
        }
        let watchers = everybody.iter().filter(|seat| seat.place.layer == 0);
        let watchers = watchers.filter_map(|seat| match &seat.part {
            Part::Pieces(reach) => Some(Watcher {
                who: seat.who,
                way: seat.view,
                reach: reach.clone(),
            }),
            _ => None,
        });
        let watchers: Vec<_> = watchers.collect();
        let is_far = |seat: &&Seat<'_, K>| !matches!(seat.part, Part::Near);
        let far = |layer| {
            everybody
                .iter()
                .filter(is_far)
                .filter(move |s| s.place.layer == layer)
        };
        // Whoever gets something lighter takes some of the same line.
        let taken = far(1).count() as f64 * self.pilots[1].rate() / 8.0;
        let whole = far(0).count() - watchers.len();
        let shared = if watchers.is_empty() {
            // Nobody is left who could hand anything on.
            self.crew = Crew::default();
            None
        } else {
            let crew = &mut self.crew;
            Some(crew.hear(now, known, &watchers, whole, taken, most))
        };
        let is_sharing = self.crew.is_sharing();
        let is_unknown = known.is_none() && self.crew.needs_help();
        self.curious = is_unknown.then(|| self.curious.unwrap_or(now));
        let is_curious = |since| now.saturating_duration_since(since) < CURIOUS;
        let is_early = self.curious.is_some_and(is_curious);
        let aside = ASIDE * known.unwrap_or(f64::INFINITY) / far(1).count().max(1) as f64;
        let lighter = (LIGHTER * self.pilots[0].rate()).min(8.0 * aside);
        std::array::from_fn(|layer| {
            let watching = everybody.iter().filter(|seat| seat.place.layer == layer);
            if watching.clone().next().is_none() {
                self.pilots[layer] = Pilot::default();
                return None;
            }
            let is_recent = |time| now.saturating_duration_since(time) <= FRESH;
            let is_start = !is_early
                && watching.clone().any(|seat| seat.place.needs_start)
                && !self.fresh[layer].is_some_and(is_recent);
            if is_start {
                self.fresh[layer] = Some(now);
            }
            let has_pieces = |seat: &&Seat<'_, K>| {
                layer == 0 && is_sharing && self.crew.circle().contains(&seat.who)
            };
            let views = watching
                .filter(|seat| !has_pieces(seat))
                .map(|seat| seat.view);
            let limit = match layer {
                0 => shared.unwrap_or(f64::INFINITY),
                _ if is_sharing => lighter,
                _ => f64::INFINITY,
            };
            Some(Cut {
                bits: self.pilots[layer].steer(now, views, most.min(limit)),
                is_start,
            })
        })
    }

    /// Everybody who gets the pictures of the first layer in pieces, as soon as whole ones are
    /// too much. The others always need whole ones.
    #[must_use]
    pub fn circle(&self) -> &[K] {
        self.crew.circle()
    }

    /// Whether anybody hands anything on at the moment.
    #[must_use]
    pub const fn is_sharing(&self) -> bool {
        self.crew.is_sharing()
    }

    /// Decides how a picture of the first layer gets to everybody in the
    /// [circle](Self::circle).
    pub fn deal(&mut self, now: Instant, picture: u32, size: usize) -> Deal<K> {
        self.crew.deal(now, picture, size)
    }

    /// Somebody misses a piece of a picture of the first layer.
    pub fn miss(&mut self, picture: u32, place: usize) {
        self.crew.miss(picture, place);
    }

    /// Pieces that have to take another way.
    pub fn repair(&mut self, now: Instant) -> Vec<Stuck<K>> {
        self.crew.repair(now)
    }

    /// Whether whole pictures are too much for the line of whoever shows them, so everybody
    /// should know what they can do for the others.
    #[must_use]
    pub const fn needs_help(&self) -> bool {
        self.crew.needs_help()
    }

    /// Whether pictures could be better if more was known to fit through the line.
    #[must_use]
    pub const fn is_wanted(&self) -> bool {
        self.crew.is_wanted()
    }
}

/// The layer for somebody whose connection has this share of the room that the
/// best one has.
fn arrange(layer: usize, share: f64) -> usize {
    match layer {
        0 if share < FAR_BEHIND => 1,
        1 if share > CLOSE => 0,
        _ => layer,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::flow::Backlog;

    fn view(megabits: f64) -> View {
        View {
            rate: megabits * 1e6 / 8.0,
            backlog: Backlog::default(),
        }
    }

    #[test]
    fn whoever_is_far_behind_gets_lighter_pictures() {
        assert_eq!(arrange(0, 0.9), 0);
        assert_eq!(arrange(0, 0.4), 0);
        assert_eq!(arrange(0, 0.2), 1);
        // Nobody goes back and forth.
        assert_eq!(arrange(1, 0.4), 1);
        assert_eq!(arrange(1, 0.6), 0);
    }

    #[test]
    fn nobody_gets_a_picture_that_they_cannot_use() {
        let now = Instant::now();
        let mut director = Director::default();
        let mut place = Place::new(now);
        assert!(!place.takes(0, false));
        assert!(!place.takes(1, true));
        let mut direct = |now, place: &mut Place| {
            let seat = Seat {
                who: 1,
                place,
                view: view(50.0),
                part: Part::Whole,
            };
            director.direct(now, None, &mut [seat], 10e6)
        };
        let cuts = direct(now, &mut place);
        assert!(cuts[0].is_some_and(|cut| cut.is_start));
        assert_eq!(cuts[1], None);
        assert!(place.takes(0, true));
        assert!(place.takes(0, false));
        // There is some time between two fresh starts.
        place.restart();
        let soon = now + FRESH / 3;
        let cuts = direct(soon, &mut place);
        assert!(cuts[0].is_some_and(|cut| !cut.is_start));
        let later = now + 2 * FRESH;
        let cuts = direct(later, &mut place);
        assert!(cuts[0].is_some_and(|cut| cut.is_start));
    }
}
