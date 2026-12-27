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
/// How long there are spare pictures at least once somebody does without them, and which share of
/// a layer is usually left for them.
const SPARING: Duration = Duration::from_secs(10);
const USUAL_SHARE: f64 = 0.65;
/// Whoever can take nearly everything does not have to do without anything.
const NEARLY: f64 = 0.97;
/// Fresh starts are large, so there is some time between them. Pictures that build on an older
/// one are small.
const FRESH: Duration = Duration::from_millis(300);
const REPAIRED: Duration = Duration::from_millis(100);
/// How many older pictures somebody can name who has missed something.
pub const REMAINS: usize = 8;
/// How long they wait until it is known how much fits through the line, if whole pictures may be
/// too much. Otherwise the first one would fill it at once.
const CURIOUS: Duration = Duration::from_millis(400);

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
    fn and(self, other: Self) -> Self {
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

/// Which pictures somebody gets.
#[derive(Clone, Copy, Debug)]
pub struct Place {
    layer: usize,
    /// Since when they get pictures of this layer, and for how long at least.
    since: Instant,
    stay: Duration,
    /// What they need before they can make use of other pictures.
    needs: Fresh,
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
        }
    }

    /// They have missed pictures, and only one that builds on no other helps.
    pub const fn restart(&mut self) {
        self.needs = Fresh::Start;
    }

    /// They have missed pictures of a layer, but still have some older ones, the newest one
    /// first. One that builds on any of those is enough.
    pub fn repair(&mut self, layer: usize, have: impl IntoIterator<Item = u32>) {
        if layer == self.layer && self.needs != Fresh::Start {
            self.needs = Fresh::older(have);
        }
    }

    /// Whether they have missed something, so whatever still waits for them is of no use.
    #[must_use]
    pub fn is_waiting(&self) -> bool {
        self.needs != Fresh::No
    }

    /// Since when they get pictures of their layer.
    #[must_use]
    pub const fn since(&self) -> Instant {
        self.since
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

    /// Whether a picture is for them that builds on the one with the number `base`, or on
    /// nothing. When it is for them, they are expected to get it.
    pub fn takes(&mut self, layer: usize, base: Option<u32>) -> bool {
        let takes = self.layer == layer && self.needs.is_met_by(base);
        if takes {
            self.needs = Fresh::No;
        }
        takes
    }
}

/// What a layer has to look like.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Cut {
    /// Bits per second.
    pub bits: f64,
    /// What the next picture has to build on.
    pub fresh: Fresh,
    /// Whether every second picture should be a spare one, on which no other builds.
    pub has_spares: bool,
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
    /// Whether they can do without spare pictures.
    pub is_modest: bool,
    /// Whether anything gets to them. As long as nothing does, nobody makes a picture only
    /// because they need it, which all others would get as well.
    pub is_there: bool,
}

/// Decides which pictures everybody who watches a stream gets. People are known by their `K`.
#[derive(Clone, Debug)]
pub struct Director<K> {
    pilots: [Pilot; LAYERS],
    /// When a layer got something fresh at last.
    fresh: [Option<Instant>; LAYERS],
    /// Until when there are spare pictures.
    sparing: [Option<Instant>; LAYERS],
    crew: Crew<K>,
    /// Since when it would be of use to know how much fits through the line.
    curious: Option<Instant>,
}

impl<K> Default for Director<K> {
    fn default() -> Self {
        Self {
            pilots: Default::default(),
            fresh: [None; LAYERS],
            sparing: [None; LAYERS],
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
    /// Of the bits of every layer, only a share is needed by those who do without spare pictures,
    /// if that is known already.
    ///
    /// Before that, drop what waits for those whose view [is hopeless](View::is_hopeless), and
    /// tell their place that they need something else.
    pub fn direct(
        &mut self,
        now: Instant,
        known: Option<f64>,
        everybody: &mut [Seat<'_, K>],
        most: f64,
        portions: [Option<f64>; LAYERS],
    ) -> [Option<Cut>; LAYERS] {
        let is_sharing = self.crew.is_sharing();
        let best = everybody
            .iter()
            .map(|seat| seat.view.rate)
            .fold(0.0, f64::max)
            .min(most / 8.0);
        for seat in everybody.iter_mut() {
            let place = &mut *seat.place;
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
            let there = watching.clone().filter(|seat| seat.is_there && !is_early);
            let needs = there.map(|seat| seat.place.needs);
            let fresh = self.refresh(now, layer, needs.fold(Fresh::No, Fresh::and));
            let has_pieces = |seat: &&Seat<'_, K>| {
                layer == 0 && is_sharing && self.crew.circle().contains(&seat.who)
            };
            let views = watching.filter(|seat| !has_pieces(seat));
            // Nobody waits for those who got stuck, as long as there is anybody else.
            let is_moving = |seat: &&Seat<'_, K>| !seat.view.is_late();
            let moves = views.clone().any(|seat| is_moving(&seat));
            let views = views.filter(|seat| !moves || is_moving(seat));
            let is_far = views.clone().any(|seat| is_far(&seat));
            let share = portions[layer].unwrap_or(USUAL_SHARE);
            let views = views.map(|seat| (seat.view, if seat.is_modest { share } else { 1.0 }));
            let limit = match layer {
                0 => shared.unwrap_or(f64::INFINITY),
                _ if is_sharing => lighter,
                _ => f64::INFINITY,
            };
            let bits = self.pilots[layer].steer(now, views.clone(), is_far, most.min(limit));
            let mut modest = views.filter(|(_, share)| *share < 1.0);
            if modest.any(|(view, _)| view.room() < NEARLY * bits) {
                self.sparing[layer] = Some(now + SPARING);
            }
            Some(Cut {
                bits,
                fresh,
                has_spares: self.sparing[layer].is_some_and(|until| now < until),
            })
        })
    }

    /// Somebody who gets a layer `needs` something. Returns that if it is time for it.
    fn refresh(&mut self, now: Instant, layer: usize, needs: Fresh) -> Fresh {
        let pause = match needs {
            Fresh::No => return needs,
            Fresh::Start => FRESH,
            Fresh::Older(_) => REPAIRED,
        };
        let is_recent = |time| now.saturating_duration_since(time) <= pause;
        if self.fresh[layer].is_some_and(is_recent) {
            return Fresh::No;
        }
        self.fresh[layer] = Some(now);
        needs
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
        assert!(!place.takes(0, Some(7)));
        assert!(!place.takes(1, None));
        let mut direct = |now, place: &mut Place, is_there| {
            let seat = Seat {
                who: 1,
                is_modest: false,
                is_there,
                place,
                view: view(50.0),
                part: Part::Whole,
            };
            director.direct(now, None, &mut [seat], 10e6, [None; LAYERS])
        };
        let cuts = direct(now, &mut place, true);
        assert!(cuts[0].is_some_and(|cut| cut.fresh == Fresh::Start));
        assert_eq!(cuts[1], None);
        assert!(place.takes(0, None));
        assert!(place.takes(0, Some(8)));
        // There is some time between two fresh starts.
        place.restart();
        let soon = now + FRESH / 3;
        let cuts = direct(soon, &mut place, true);
        assert!(cuts[0].is_some_and(|cut| cut.fresh == Fresh::No));
        // It is of no use for somebody whom nothing reaches.
        let later = now + 2 * FRESH;
        let cuts = direct(later, &mut place, false);
        assert!(cuts[0].is_some_and(|cut| cut.fresh == Fresh::No));
        let cuts = direct(later, &mut place, true);
        assert!(cuts[0].is_some_and(|cut| cut.fresh == Fresh::Start));
    }

    #[test]
    fn whoever_does_without_spare_pictures_does_not_hold_up_the_others() {
        let now = Instant::now();
        let mut director = Director::default();
        let mut direct = |now, rooms: [(f64, bool); 2], share| {
            let mut places = [Place::new(now); 2];
            let seats = places.iter_mut().zip(rooms).enumerate();
            let seats = seats.map(|(who, (place, (megabits, is_modest)))| Seat {
                who,
                is_modest,
                is_there: true,
                place,
                view: view(megabits),
                part: Part::Near,
            });
            let mut seats: Vec<_> = seats.collect();
            let cuts = director.direct(now, None, &mut seats, 30e6, [share; LAYERS]);
            let cut = cuts[0].expect("somebody watches");
            ((cut.bits / 1e5).round() / 10.0, cut.has_spares)
        };
        // An older version needs everything.
        assert_eq!(
            direct(now, [(20.0, true), (10.0, false)], None),
            (8.0, false)
        );
        let mut time = now;
        let mut last = Default::default();
        for _ in 0..30 {
            time += Duration::from_millis(100);
            last = direct(time, [(20.0, true), (10.0, true)], Some(0.6));
        }
        assert_eq!(last, (13.3, true));
        // It does not change all the time.
        time += SPARING / 2;
        assert!(direct(time, [(20.0, true), (20.0, true)], Some(0.6)).1);
        time += SPARING;
        assert!(!direct(time, [(20.0, true), (20.0, true)], Some(0.6)).1);
    }

    #[test]
    fn one_picture_helps_everybody_who_has_missed_something() {
        let now = Instant::now();
        let mut places = [Place::new(now); 3];
        for place in &mut places {
            assert!(place.takes(0, None));
        }
        let mut director = Director::default();
        let mut direct = |now, places: &mut [Place; 3]| {
            let seats = places.iter_mut().enumerate();
            let seats = seats.map(|(who, place)| Seat {
                who,
                is_modest: false,
                is_there: true,
                place,
                view: view(50.0),
                part: Part::Whole,
            });
            let mut seats: Vec<_> = seats.collect();
            let cuts = director.direct(now, None, &mut seats, 10e6, [None; LAYERS]);
            cuts[0].expect("somebody watches").fresh
        };
        assert_eq!(direct(now, &mut places), Fresh::No);
        // They have missed different things.
        places[0].repair(0, [40, 28, 16]);
        places[2].repair(0, [28, 16, 4]);
        // What belongs to another layer is of no use.
        places[1].repair(1, [3]);
        let Fresh::Older(numbers) = direct(now, &mut places) else {
            panic!("nobody needs a start");
        };
        assert_eq!(numbers[..3], [Some(28), Some(16), None]);
        // Until it comes, others are of no use for them.
        assert!(!places[0].takes(0, Some(50)) && places[1].takes(0, Some(50)));
        for place in &mut places {
            assert!(place.takes(0, Some(28)) && place.takes(0, Some(51)));
        }
        // Not everybody has the same.
        let later = now + 2 * REPAIRED;
        places[0].repair(0, [40]);
        places[2].repair(0, [28]);
        assert_eq!(direct(later, &mut places), Fresh::No);
        assert_eq!(direct(now + 2 * FRESH, &mut places), Fresh::Start);
        // Whoever needs a start does not change their mind.
        places[1].restart();
        places[1].repair(0, [28]);
        assert!(!places[1].takes(0, Some(28)) && places[1].takes(0, None));
    }
}
