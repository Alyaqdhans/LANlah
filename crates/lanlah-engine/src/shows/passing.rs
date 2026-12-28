//! How the pictures of a show get around, for whoever wants to know.

use std::collections::{BTreeMap, VecDeque};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

use lanlah_wire::id::PeerId;

/// How far everything looks back, and in how large steps.
const WINDOW: Duration = Duration::from_secs(2);
const STEP: Duration = Duration::from_millis(250);

/// How the pictures of a show get around at the moment. Clones look at the same show, and
/// nobody has to ask the engine for it.
#[derive(Clone, Debug, Default)]
pub struct Passing(Arc<Mutex<Tally>>);

/// What passes between the user and somebody else because of a show.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Share {
    /// Who that is. For a show that the user watches, the user is one of them.
    pub peer: PeerId,
    /// Bits per second between them and the user. They come from whoever sends them to the user,
    /// and go to whoever watches what the user shows.
    pub bits: u64,
    /// Bits per second that they hand on to others, all copies together.
    pub handed: u64,
    /// Bits per second that they could hand on, if they have said so.
    pub free: Option<u64>,
    /// Which part of the pictures the user leaves out for them, because there is no room for all.
    pub left_out: f32,
    /// For how long they hold the pictures of the user back.
    pub hold: Duration,
}

impl Share {
    /// Nothing passes between the user and somebody else.
    #[must_use]
    pub const fn nothing(peer: PeerId) -> Self {
        Self {
            peer,
            bits: 0,
            handed: 0,
            free: None,
            left_out: 0.0,
            hold: Duration::ZERO,
        }
    }
}

/// How the pictures of a show get around.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Flow {
    /// Whether they come in pieces that people hand to each other.
    pub is_shared: bool,
    /// Everybody who has something to do with it.
    pub shares: Vec<Share>,
    /// Bits per second that can leave the computer of the user, if that was measured.
    pub line: Option<u64>,
    /// For how long the sound waits until its pictures are there as well.
    pub wait: Duration,
}

/// What somebody got or sent for a while.
#[derive(Clone, Copy, Debug, Default)]
struct Sum {
    bytes: usize,
    /// Bytes that they have handed on.
    handed: usize,
    /// Pictures that came straight from whoever shows them, and those that were left out.
    pictures: u32,
    left_out: u32,
}

type Sums = BTreeMap<PeerId, Sum>;

#[derive(Debug, Default)]
struct Tally {
    steps: VecDeque<(Instant, Sums)>,
    /// What people could hand on, and for how long they hold everything back.
    free: BTreeMap<PeerId, u64>,
    holds: BTreeMap<PeerId, Duration>,
    /// When the last piece came by.
    shared: Option<Instant>,
    line: Option<u64>,
    wait: Duration,
}

/// So many bytes per second in bits.
const fn bits(bytes: f64) -> u64 {
    (8.0 * bytes) as u64
}

impl Passing {
    fn tally(&self) -> MutexGuard<'_, Tally> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Notes that so many bytes passed between somebody and the user, and how many of them they
    /// hand on. Only pieces are handed on.
    pub(super) fn note(&self, peer: PeerId, bytes: usize, handed: Option<usize>) {
        if handed.is_some() {
            self.tally().shared = Some(Instant::now());
        }
        self.add(peer, |sum| {
            sum.bytes += bytes;
            sum.handed += handed.unwrap_or_default();
            sum.pictures += u32::from(handed.is_none());
        });
    }

    /// Notes that a picture was left out for somebody.
    pub(super) fn note_left_out(&self, peer: PeerId) {
        self.add(peer, |sum| sum.left_out += 1);
    }

    fn add(&self, peer: PeerId, change: impl FnOnce(&mut Sum)) {
        let now = Instant::now();
        let mut tally = self.tally();
        let is_over = |step: &(Instant, Sums)| now.duration_since(step.0) >= STEP;
        if tally.steps.back().is_none_or(is_over) {
            tally.steps.push_back((now, Sums::new()));
        }
        while let Some((since, _)) = tally.steps.front()
            && now.duration_since(*since) > WINDOW + STEP
        {
            tally.steps.pop_front();
        }
        if let Some((_, sums)) = tally.steps.back_mut() {
            change(sums.entry(peer).or_default());
        }
    }

    /// Notes how many bytes per second somebody could hand on.
    pub(super) fn note_free(&self, peer: PeerId, free: f64) {
        self.tally().free.insert(peer, bits(free));
    }

    /// Notes for how long somebody holds everything back.
    pub(super) fn note_hold(&self, peer: PeerId, hold: Duration) {
        self.tally().holds.insert(peer, hold);
    }

    /// Notes how many bytes per second can leave the computer of the user.
    pub(super) fn note_line(&self, line: Option<f64>) {
        self.tally().line = line.map(bits);
    }

    /// Notes for how long the sound waits for the pictures.
    pub(super) fn note_wait(&self, wait: Duration) {
        self.tally().wait = wait;
    }

    /// Somebody has nothing to do with it any more.
    pub(super) fn forget(&self, peer: PeerId) {
        let mut tally = self.tally();
        tally.free.remove(&peer);
        tally.holds.remove(&peer);
        tally.steps.iter_mut().for_each(|(_, sums)| {
            sums.remove(&peer);
        });
    }

    /// How it is at the moment.
    #[must_use]
    pub fn read(&self) -> Flow {
        let now = Instant::now();
        let tally = self.tally();
        let is_recent = |since: Instant| now.duration_since(since) <= WINDOW;
        let steps = tally.steps.iter().filter(|step| is_recent(step.0));
        let first = steps.clone().next().map_or(now, |step| step.0);
        let mut sums = Sums::new();
        for (peer, part) in steps.flat_map(|step| &step.1) {
            let sum = sums.entry(*peer).or_default();
            sum.bytes += part.bytes;
            sum.handed += part.handed;
            sum.pictures += part.pictures;
            sum.left_out += part.left_out;
        }
        let time = now.duration_since(first).max(STEP).as_secs_f64();
        let shares = sums.into_iter().map(|(peer, sum)| Share {
            peer,
            bits: bits(sum.bytes as f64 / time),
            handed: bits(sum.handed as f64 / time),
            free: tally.free.get(&peer).copied(),
            left_out: sum.left_out as f32 / (sum.left_out + sum.pictures).max(1) as f32,
            hold: tally.holds.get(&peer).copied().unwrap_or_default(),
        });
        Flow {
            is_shared: tally.shared.is_some_and(is_recent),
            shares: shares.collect(),
            line: tally.line,
            wait: tally.wait,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn everybody_has_their_share() {
        let passing = Passing::default();
        let [anna, bob] = [1, 2].map(|number| PeerId::from_bytes([number; 32]));
        passing.note(anna, 100_000, None);
        passing.note(bob, 20_000, None);
        assert!(!passing.read().is_shared);
        passing.note(bob, 5_000, Some(15_000));
        passing.note_free(bob, 1e6);
        passing.note_hold(bob, STEP);
        let flow = passing.read();
        assert!(flow.is_shared && flow.line.is_none());
        let [first, second] = flow.shares[..] else {
            panic!("{flow:?}");
        };
        assert_eq!((first.peer, first.handed, first.free), (anna, 0, None));
        assert_eq!((second.peer, second.free), (bob, Some(8_000_000)));
        assert_eq!((first.hold, second.hold), (Duration::ZERO, STEP));
        // All of that was in the same moment, so only what they have compared to each other is
        // certain.
        assert!(first.bits.abs_diff(4 * second.bits) < 100, "{flow:?}");
        assert!((5 * second.handed).abs_diff(3 * second.bits) < 100);
        for _ in 0..3 {
            passing.note(anna, 1000, None);
            passing.note_left_out(anna);
        }
        // There was one before.
        assert!((passing.read().shares[0].left_out - 3.0 / 7.0).abs() < 1e-6);
        passing.forget(bob);
        assert_eq!(passing.read().shares.len(), 1);
    }
}
