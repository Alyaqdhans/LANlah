//! One pace for everything that leaves a computer.
//!
//! Every connection finds out on its own how much it may send. When several of them have
//! something large in the same moment, they make a queue together, voices have to wait in it,
//! and then all of them slow down more than necessary. Once it was [measured](super::Probe) how
//! much can leave, they share it before there is a queue. Pictures go before files, and among
//! those that are alike, whatever has waited longest goes first.

use std::cmp::Reverse;
use std::collections::BTreeMap;
use std::time::{Duration, Instant};

use super::Urgency;

/// The share of what can leave that is a good pace. A little less than everything keeps the
/// queue empty.
pub(crate) const LEAN: f64 = 0.87;
/// How many seconds are made up for when a timer was late.
const PATIENCE: f64 = 0.004;
/// Whoever does not ask again for so long does not wait any more.
const FORGET: Duration = Duration::from_millis(20);

/// When it is the turn of a connection: what it has, and since when that has been waiting for
/// its turn. The same thing has to keep that time until it leaves, or it always goes last.
type Turn = (Urgency, Instant);

/// One pace for everything that leaves a computer. Connections are known by numbers.
#[derive(Clone, Debug)]
pub(crate) struct Pacer {
    /// Bytes per second.
    rate: f64,
    /// Bytes that may leave right away.
    credit: f64,
    updated: Instant,
    /// Everybody who waits for their turn, and when they asked last.
    waiting: BTreeMap<usize, (Turn, Instant)>,
}

impl Pacer {
    /// So many bytes may leave per second.
    pub(crate) const fn new(now: Instant, rate: f64) -> Self {
        Self {
            rate,
            credit: 0.0,
            updated: now,
            waiting: BTreeMap::new(),
        }
    }

    /// Another number of bytes may leave per second from now on.
    pub(crate) const fn set(&mut self, rate: f64) {
        self.rate = rate;
    }

    /// A connection does not wait for its turn any more, because it has nothing left or cannot
    /// take anything for other reasons.
    pub(crate) fn leave(&mut self, who: usize) {
        self.waiting.remove(&who);
    }

    /// How many packets of this size a connection may send now. If there are none, it waits for
    /// its turn until it asks again.
    pub(crate) fn packets(&mut self, now: Instant, who: usize, turn: Turn, size: usize) -> usize {
        self.waiting.insert(who, (turn, now));
        let passed = now.saturating_duration_since(self.updated).as_secs_f64();
        self.updated = now;
        let most = (self.rate * PATIENCE).max(2.0 * size as f64);
        self.credit = (self.credit + self.rate * passed).min(most);
        let is_there = |asked| now.saturating_duration_since(asked) < FORGET;
        self.waiting.retain(|_, (_, asked)| is_there(*asked));
        let first = self
            .waiting
            .iter()
            .min_by_key(|(who, ((urgency, since), _))| (Reverse(*urgency), *since, **who));
        if first.is_some_and(|(first, _)| *first == who) {
            (self.credit / size as f64).max(0.0) as usize
        } else {
            0
        }
    }

    /// Notes that something leaves. Voices do not wait for their turn, but they count as well.
    pub(crate) fn spend(&mut self, bytes: usize) {
        self.credit -= bytes as f64;
    }

    /// When to ask again for a packet of this size.
    pub(crate) fn pause(&self, size: usize) -> Duration {
        let seconds = (size as f64 - self.credit) / self.rate.max(1.0);
        Duration::from_secs_f64(seconds.clamp(0.0005, 0.01))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn whoever_waits_longest_goes_first() {
        let start = Instant::now();
        let mut pacer = Pacer::new(start, 1e6);
        let after = |millis| start + Duration::from_millis(millis);
        let (first, second) = ((Urgency::Urgent, start), (Urgency::Urgent, after(1)));
        assert_eq!(pacer.packets(start, 2, first, 1000), 0);
        assert_eq!(pacer.packets(after(2), 1, second, 1000), 0);
        assert_eq!(pacer.packets(after(2), 2, first, 1000), 2);
        pacer.spend(2000);
        assert_eq!(pacer.packets(after(2), 2, first, 1000), 0);
        assert_eq!(pacer.pause(1000), Duration::from_millis(1));
        pacer.leave(2);
        assert_eq!(pacer.packets(after(3), 1, second, 1000), 1);
        // Nobody waits for somebody who does not ask any more.
        assert_eq!(pacer.packets(after(3), 2, first, 1000), 1);
        assert_eq!(pacer.packets(after(3), 1, second, 1000), 0);
        assert!(pacer.packets(after(3) + FORGET, 1, second, 1000) > 0);
    }

    #[test]
    fn pictures_go_before_files() {
        let start = Instant::now();
        let mut pacer = Pacer::new(start, 1e6);
        let after = |millis| start + Duration::from_millis(millis);
        let (file, picture) = ((Urgency::Patient, start), (Urgency::Urgent, after(3)));
        assert_eq!(pacer.packets(after(4), 1, picture, 1000), 4);
        assert_eq!(pacer.packets(after(4), 2, file, 1000), 0);
        pacer.leave(1);
        assert_eq!(pacer.packets(after(4), 2, file, 1000), 4);
    }

    #[test]
    fn voices_count_as_well() {
        let start = Instant::now();
        let mut pacer = Pacer::new(start, 1e6);
        pacer.spend(3000);
        let packets = |pacer: &mut Pacer, time| {
            let turn = (Urgency::Urgent, start);
            pacer.packets(start + Duration::from_millis(time), 1, turn, 1000)
        };
        assert_eq!(packets(&mut pacer, 3), 0);
        assert_eq!(packets(&mut pacer, 5), 2);
    }
}
