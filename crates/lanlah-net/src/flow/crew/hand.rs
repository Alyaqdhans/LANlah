//! Somebody who hands pieces on.

use std::collections::VecDeque;
use std::time::{Duration, Instant};

use super::super::View;

/// The share of what a single connection seems to take that is used.
const WAY: f64 = 0.8;
/// When things wait somewhere for so much longer than they should, less of them go there. After
/// the second time nothing does, until it is less than the first one again.
const EASY: Duration = Duration::from_millis(20);
const LATE: Duration = Duration::from_millis(120);
/// The smallest share that somebody gets of what they usually do, unless they have to rest.
const EASIEST: f64 = 0.25;
/// What was given to somebody may show there for so long.
const LASTING: Duration = Duration::from_millis(500);
/// What got stuck longer ago than this is of no use any more.
const STUCK: Duration = Duration::from_millis(400);
/// How much less is given to somebody who could not keep up, and what they get back of the rest
/// in a second.
const YIELD: f64 = 0.7;
const TRUST: f64 = 0.03;

/// The one in the middle.
pub(super) fn middle<T: Copy + PartialOrd>(values: impl Iterator<Item = T>) -> Option<T> {
    let mut values: Vec<T> = values.collect();
    values.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
    values.get(values.len().saturating_sub(1) / 2).copied()
}

/// Somebody who hands pieces on.
#[derive(Clone, Debug)]
pub(super) struct Hand {
    /// Bytes per second that are free for it on their line, all copies together, and the share
    /// of that which they are trusted with.
    free: f64,
    trust: f64,
    seen: Instant,
    /// Bytes per second that a single connection can take: the one to them, and those from them
    /// to the others.
    way: f64,
    /// Bytes that wait there for every one of the others, and how much longer than possible.
    waiting: f64,
    pub(super) late: Duration,
    /// The share that they get of what they usually do, because they are a little behind.
    ease: f64,
    /// Whether they have to catch up first.
    rests: bool,
    /// Bytes that they should have got by now, and have not.
    pub(super) due: f64,
    /// Bytes that should still wait there, since when, and for how many seconds that was lately.
    load: f64,
    loaded: Instant,
    peaks: VecDeque<(Instant, f64)>,
    /// What they were given lately: when, which picture, and which piece.
    log: VecDeque<(Instant, u32, usize)>,
}

impl Hand {
    pub(super) const fn new(now: Instant) -> Self {
        Self {
            free: 0.0,
            trust: 1.0,
            seen: now,
            way: 0.0,
            waiting: 0.0,
            late: Duration::ZERO,
            ease: 1.0,
            rests: false,
            due: 0.0,
            load: 0.0,
            loaded: now,
            peaks: VecDeque::new(),
            log: VecDeque::new(),
        }
    }

    /// Bytes per second that each of so many others could get from them, if they did not have
    /// to rest.
    pub(super) fn strength(&self, others: f64) -> f64 {
        self.trust * self.free / others
    }

    /// Bytes per second that each of so many others can get from them usually.
    pub(super) fn room(&self, others: f64) -> f64 {
        if self.rests {
            0.0
        } else {
            self.strength(others).min(self.way)
        }
    }

    /// The same if they also catch up with what waits, in so many seconds.
    pub(super) fn room_within(&self, others: f64, seconds: f64) -> f64 {
        (self.room(others) - self.waiting / seconds).max(0.0)
    }

    /// How much they get compared to others right now, when they may be a little behind.
    pub(super) fn share(&self, others: f64) -> f64 {
        self.ease * self.room(others)
    }

    pub(super) const fn rests(&self) -> bool {
        self.rests
    }

    /// Notes that they were given a piece, of which so many bytes have to leave.
    pub(super) fn give(&mut self, now: Instant, picture: u32, place: usize, bytes: f64) {
        let rate = self.free.max(1.0);
        let passed = now.saturating_duration_since(self.loaded).as_secs_f64();
        self.load = (self.load - rate * passed).max(0.0) + bytes;
        self.loaded = now;
        self.peaks.push_back((now, self.load / rate));
        self.log.push_back((now, picture, place));
    }

    /// Takes in how much of their line is free, and how the way to them and their ways to the
    /// others are. What is meant for them waits so much longer than what is meant for others.
    pub(super) fn look<'a>(
        &mut self,
        now: Instant,
        free: f64,
        way: &View,
        behind: Duration,
        reach: impl Iterator<Item = &'a View> + Clone,
    ) {
        self.free = free;
        let passed = now.saturating_duration_since(self.seen).as_secs_f64();
        self.seen = now;
        self.trust += (1.0 - self.trust) * (TRUST * passed).min(1.0);
        let rate = middle(reach.clone().map(|view| view.rate));
        self.way = WAY * rate.unwrap_or_default().min(way.rate);
        let waiting = middle(reach.clone().map(|view| view.backlog.bytes as f64));
        self.waiting = waiting.unwrap_or_default();
        // Whoever does not get their pieces in time cannot hand them on either.
        let late = middle(reach.map(|view| view.backlog.age));
        self.late = late.unwrap_or_default().max(behind);
        let is_old = |time: Instant, limit| now.saturating_duration_since(time) > limit;
        while self
            .peaks
            .front()
            .is_some_and(|peak| is_old(peak.0, LASTING))
        {
            self.peaks.pop_front();
        }
        while self.log.front().is_some_and(|given| is_old(given.0, STUCK)) {
            self.log.pop_front();
        }
    }

    /// Decides whether they can keep up, compared to what is `usual` at the moment. Returns
    /// whether something has got stuck there.
    pub(super) fn judge(&mut self, usual: Duration) -> bool {
        let peak = self.peaks.iter().map(|peak| peak.1).fold(0.0, f64::max);
        let expected = Duration::from_secs_f64(peak.min(1.0));
        let strain = self.late.saturating_sub(expected + usual);
        let room = LATE.saturating_sub(EASY).as_secs_f64();
        let behind = strain.saturating_sub(EASY).as_secs_f64() / room;
        self.ease = (1.0 - behind).max(EASIEST);
        if self.rests {
            self.rests = strain > EASY;
            return false;
        }
        if strain < LATE || self.log.is_empty() {
            return false;
        }
        // They get less from now on, and slowly come back.
        self.trust *= YIELD;
        self.rests = true;
        true
    }

    /// Nothing was heard from them. Returns whether that is new.
    pub(super) const fn vanish(&mut self) -> bool {
        !std::mem::replace(&mut self.rests, true)
    }

    /// The pictures and pieces that they were given lately.
    pub(super) fn given(&self) -> impl Iterator<Item = (u32, usize)> {
        self.log
            .iter()
            .map(|(_, picture, place)| (*picture, *place))
    }
}

#[cfg(test)]
mod tests {
    use super::super::super::Backlog;
    use super::*;

    fn view(megabits: f64, age: u64) -> View {
        View {
            rate: megabits * 1e6 / 8.0,
            backlog: Backlog {
                bytes: 0,
                age: Duration::from_millis(age),
                ..Backlog::default()
            },
            wait: Duration::ZERO,
        }
    }

    #[test]
    fn nobody_is_trusted_with_more_than_they_can_do() {
        let now = Instant::now();
        let mut hand = Hand::new(now);
        assert!(hand.room(3.0) < 1.0);
        let fast = [view(100.0, 0); 3];
        hand.look(now, 3e6, &fast[0], Duration::ZERO, fast.iter());
        assert!((hand.room(3.0) - 1e6).abs() < 1.0);
        // A single slow connection does not matter, but it does when most of them are.
        let slow = [view(100.0, 0), view(1.0, 0), view(1.0, 0)];
        hand.look(now, 3e6, &fast[0], Duration::ZERO, slow.iter());
        assert!((hand.room(3.0) - WAY * 125e3).abs() < 1.0);
    }

    #[test]
    fn whoever_cannot_keep_up_rests() {
        let start = Instant::now();
        let mut hand = Hand::new(start);
        let look = |hand: &mut Hand, now, age| {
            let ways = [view(100.0, age); 3];
            hand.look(now, 1e6, &ways[0], Duration::ZERO, ways.iter());
            hand.judge(Duration::ZERO)
        };
        assert!(!look(&mut hand, start, 20));
        hand.give(start, 6, 0, 1.0);
        let usual = hand.share(3.0);
        // Whoever is a little behind gets a little less.
        assert!(!look(&mut hand, start, 70));
        assert!((hand.share(3.0) / usual - 0.5).abs() < 0.01);
        // A large picture takes its time.
        hand.give(start, 7, 1, 1e5);
        assert!(!look(&mut hand, start, 120));
        assert!((hand.share(3.0) / usual - 1.0).abs() < 0.01);
        assert_eq!(hand.given().collect::<Vec<_>>(), [(6, 0), (7, 1)]);
        assert!(look(&mut hand, start, 230));
        assert!(hand.rests() && hand.room(3.0) < 1.0);
        // It is not said again and again, and they come back.
        assert!(!look(&mut hand, start, 230));
        let soon = start + Duration::from_secs(1);
        assert!(!look(&mut hand, soon, 5) && !hand.rests());
        assert!(hand.share(3.0) < 0.8 * usual);
        assert!(!look(&mut hand, soon + Duration::from_secs(60), 5));
        assert!(hand.share(3.0) > 0.95 * usual);
    }
}
