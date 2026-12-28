//! Decides who hands which piece of a picture on.
//!
//! Whoever shows something sends it to everybody who watches, and the connection of a home is
//! enough for two to four of them. When there are more, every picture is cut into pieces.
//! Everybody gets another one and hands it to all the others. So a picture leaves the home of
//! whoever shows it about once, and nothing ever has more than one person in between. As long
//! as what people can send is the narrow place, no other way is [faster][theory].
//!
//! 1. Everybody [knows](super::Upload) how much they can send before anything depends on it.
//! 2. Everybody gets a piece that fits to that, so all of them are done at the same time.
//!    Whoever could only do a lot less than the others is left alone.
//! 3. One piece more than necessary goes around, if that does not cost too much. Any other one
//!    may get lost then, so nobody notices when somebody leaves.
//! 4. Whoever cannot keep up rests, and what got stuck there takes another way.
//! 5. Whoever hands something on needs a way to everybody else. Not all people are connected to
//!    each other, so those who are not get whole pictures.
//!
//! [theory]: https://www.microsoft.com/en-us/research/wp-content/uploads/2016/02/tr-2008-47.pdf

use std::collections::{BTreeMap, VecDeque};
use std::time::{Duration, Instant};

use self::hand::{Hand, middle};
use super::View;
use super::pilot::Pilot;

mod hand;

/// The share of what whoever shows something can send that is used for pictures. The rest is for
/// voices, and for pictures that are larger than others.
const OWN: f64 = 0.78;
/// What is waiting should have left after this many seconds.
const CATCH_UP: f64 = 0.25;
/// Everything goes straight to everybody if that takes less than this share of what whoever
/// shows it can send, and it stays that way up to the second one.
const ENOUGH: f64 = 0.6;
const ENOUGH_STILL: f64 = 0.75;
/// A picture that is sent to everybody in so many seconds is not cut.
const SMALL: f64 = 0.0022;
/// Bytes of the smallest piece that is worth a packet of its own, and of a good one.
const LEAST: f64 = 550.0;
const GOOD: f64 = 1100.0;
/// The most pieces of a picture, without the spare one.
const PIECES: usize = 24;
/// Bytes that are written on a piece, and that the packets around it need.
const AROUND: f64 = 170.0;
/// Whoever can do less than this share of the best one only helps if the others are not enough,
/// and with less than the second share they do not at all.
const WORTH: f64 = 0.8;
const WEAK: f64 = 0.25;
/// Those who can do more than this share of the best one take turns with the spare piece. It may
/// be as large as the second share of everything.
const ALIKE: f64 = 0.7;
const CHEAP: f64 = 0.55;
/// Somebody is behind if everything comes so much later to them than to others, for so long. If
/// their own line is full, that may be the reason, and it takes longer to be certain.
const BEHIND: Duration = Duration::from_millis(120);
const CERTAIN: Duration = Duration::from_millis(250);
const CERTAIN_LATE: Duration = Duration::from_millis(2000);
/// The same piece does not take another way again for so long.
const AGAIN: Duration = Duration::from_millis(250);

/// Somebody who watches and can put pieces together.
#[derive(Clone, Debug)]
pub struct Watcher<K> {
    /// Who they are.
    pub who: K,
    /// The way to them.
    pub way: View,
    /// What they can do for the others. Nothing if they do not hand anything on, or if nothing
    /// was heard from them for a while.
    pub reach: Option<Reach<K>>,
}

/// What somebody can do for the others who watch.
#[derive(Clone, Debug)]
pub struct Reach<K> {
    /// How many bytes per second of their line are [free](super::Upload::free) for it.
    pub free: f64,
    /// Their ways to all others whom they are connected to.
    pub ways: Vec<(K, View)>,
}

/// How a picture gets to everybody who can put pieces together.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Deal<K> {
    /// How many bytes at the beginning go straight to everybody.
    pub straight: usize,
    /// How many pieces the rest is cut into.
    pub pieces: usize,
    /// Whoever hands on every piece, and its size. If there is one more than needed, it is a
    /// spare one.
    pub hands: Vec<(K, usize)>,
}

/// A piece that takes another way.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Stuck<K> {
    /// The picture.
    pub picture: u32,
    /// Which piece of it.
    pub place: usize,
    /// Whoever hands it on now.
    pub hand: K,
}

/// Decides who hands which piece of a picture on. People are known by their `K`.
#[derive(Clone, Debug)]
pub struct Crew<K> {
    pilot: Pilot,
    /// Bytes per second that can leave whoever shows it, as far as that is known, and what is
    /// left of that for pictures.
    known: f64,
    own: f64,
    /// Whether a stream could use more than it has.
    is_wanted: bool,
    /// Whether everything goes straight to everybody, because that is not too much.
    is_enough: bool,
    /// Everybody who can put pieces together, and whom all others can reach.
    circle: Vec<K>,
    /// Those of them who hand pieces on.
    hands: BTreeMap<K, Hand>,
    /// Those for whom everything comes late, no matter from whom, and since when.
    behind: BTreeMap<K, Instant>,
    /// Those who do at the moment, the best one first, and whether there is a spare piece.
    chosen: Vec<K>,
    has_spare: bool,
    /// The share of a picture that goes straight to everybody.
    straight: f64,
    /// Whose turn it is with the spare piece.
    turn: usize,
    /// Pieces that got stuck, and those that took another way lately.
    stuck: Vec<(u32, usize)>,
    repaired: VecDeque<(Instant, u32, usize)>,
}

impl<K> Default for Crew<K> {
    fn default() -> Self {
        Self {
            pilot: Pilot::default(),
            known: 0.0,
            own: 0.0,
            is_wanted: false,
            is_enough: true,
            circle: Vec::new(),
            hands: BTreeMap::new(),
            behind: BTreeMap::new(),
            chosen: Vec::new(),
            has_spare: false,
            straight: 1.0,
            turn: 0,
            stuck: Vec::new(),
            repaired: VecDeque::new(),
        }
    }
}

impl<K: Copy + Ord> Crew<K> {
    /// Whether anybody hands anything on at the moment.
    #[must_use]
    pub const fn is_sharing(&self) -> bool {
        self.straight < 1.0 && !self.chosen.is_empty()
    }

    /// Everybody who gets their pictures in pieces while [that is so](Self::is_sharing). The
    /// others need whole ones.
    #[must_use]
    pub fn circle(&self) -> &[K] {
        &self.circle
    }

    /// Whether it would be of use to know how much everybody can send, because the line of
    /// whoever shows it is not enough for whole pictures, or may not be.
    #[must_use]
    pub const fn needs_help(&self) -> bool {
        !self.is_enough
    }

    /// Whether a stream could use more than it has.
    #[must_use]
    pub const fn is_wanted(&self) -> bool {
        self.is_wanted && !self.is_enough
    }

    /// Takes in how everybody is doing who can put pieces together. So many bytes per second can
    /// leave whoever shows it, if that is `known`. `others` watch over the same line as well,
    /// but need whole pictures, and so much of it is `taken` already. Returns how many bits per
    /// second a stream can have, out of the `most` that somebody wants. Do this about twenty
    /// times a second.
    pub fn hear(
        &mut self,
        now: Instant,
        known: Option<f64>,
        watchers: &[Watcher<K>],
        others: usize,
        taken: f64,
        most: f64,
    ) -> f64 {
        self.gather(watchers);
        let gone = self
            .hands
            .extract_if(.., |who, _| !self.circle.contains(who));
        for (_, hand) in gone {
            self.stuck.extend(hand.given());
        }
        let circle = watchers
            .iter()
            .filter(|watcher| self.circle.contains(&watcher.who));
        let circle: Vec<_> = circle.collect();
        self.look(now, &circle);

        let rate: f64 = watchers.iter().map(|watcher| watcher.way.rate).sum();
        let waiting: f64 = watchers.iter().map(|w| w.way.backlog.bytes as f64).sum();
        let known = known.map_or(rate, |known| known.min(rate));
        self.known = known;
        self.own = (OWN * known - waiting / CATCH_UP - taken).max(0.0);
        let everybody = (watchers.len() + others) as f64;
        let whole = everybody - circle.len() as f64;
        let limit = if self.is_enough { ENOUGH_STILL } else { ENOUGH };
        self.is_enough = watchers.len() < 2 || everybody * most / 8.0 + taken <= limit * known;
        let (passed, spare) = self.choose(whole, most / 8.0);
        // What is handed on only leaves once here, and the spare piece in addition.
        let saved = circle.len() as f64 - 1.0 - spare;
        let room = if passed > 0.0 && saved > 0.0 {
            let all = self.own / (whole + 1.0 + spare);
            all.min((self.own + saved * passed) / everybody)
        } else {
            self.own / everybody.max(1.0)
        };
        let bits = self.pilot.go(now, 8.0 * room, most);
        self.is_wanted = bits < 0.95 * most;
        // What nobody can hand on goes straight to everybody.
        self.straight = (1.0 - passed / (bits / 8.0).max(1.0)).clamp(0.0, 1.0);
        bits
    }

    /// Finds out who can put pieces together. Whoever has no way to somebody else, or cannot be
    /// reached by them, gets whole pictures: the one with the most gaps first, until there are
    /// none.
    fn gather(&mut self, watchers: &[Watcher<K>]) {
        let before = std::mem::take(&mut self.circle);
        let count = watchers.len();
        let places = watchers
            .iter()
            .enumerate()
            .map(|(place, watcher)| (watcher.who, place));
        let places: BTreeMap<K, usize> = places.collect();
        // Everybody has a row, with a mark for everybody they cannot reach.
        let mut gaps = vec![false; count * count];
        for (place, watcher) in watchers.iter().enumerate() {
            let Some(reach) = &watcher.reach else {
                continue;
            };
            let row = &mut gaps[place * count..][..count];
            row.fill(true);
            row[place] = false;
            for place in reach.ways.iter().filter_map(|(who, _)| places.get(who)) {
                row[*place] = false;
            }
        }
        let is_gap = |a: usize, b: usize| gaps[a * count + b] || gaps[b * count + a];
        // Whoever has just come waits until the others know them. Whoever can do less for the
        // others is missed less.
        let is_new = |place: usize| !before.contains(&watchers[place].who);
        let free = |place: usize| {
            let reach = watchers[place].reach.as_ref();
            reach.map_or(0.0, |reach| reach.free)
        };
        let mut here: Vec<usize> = (0..count).collect();
        loop {
            let lacks = here.iter().map(|one| {
                let others = here.iter().filter(|other| is_gap(*one, **other));
                (*one, others.count())
            });
            let worst = lacks.filter(|(_, lacks)| *lacks > 0).max_by(|a, b| {
                let order = (a.1, is_new(a.0)).cmp(&(b.1, is_new(b.0)));
                order.then_with(|| free(b.0).total_cmp(&free(a.0)))
            });
            let Some((worst, _)) = worst else {
                break;
            };
            here.retain(|place| *place != worst);
        }
        self.circle
            .extend(here.into_iter().map(|place| watchers[place].who));
    }

    /// Finds out who can keep up.
    fn look(&mut self, now: Instant, watchers: &[&Watcher<K>]) {
        let busy = if self.chosen.is_empty() {
            &self.circle
        } else {
            &self.chosen
        };
        let here = watchers
            .iter()
            .filter(|watcher| busy.contains(&watcher.who));
        // When everything waits here, it is not the fault of a single one.
        let here = middle(here.map(|watcher| watcher.way.backlog.age)).unwrap_or_default();
        for watcher in watchers {
            let Some(reach) = &watcher.reach else {
                if let Some(hand) = self.hands.get_mut(&watcher.who)
                    && hand.vanish()
                {
                    self.stuck.extend(hand.given());
                }
                continue;
            };
            let hand = self.hands.entry(watcher.who);
            let hand = hand.or_insert_with(|| Hand::new(now));
            let behind = watcher.way.backlog.age.saturating_sub(here);
            let ways = reach
                .ways
                .iter()
                .filter(|(who, _)| self.circle.contains(who));
            hand.look(
                now,
                reach.free,
                &watcher.way,
                behind,
                ways.map(|(_, view)| view),
            );
        }
        let busy = self.chosen.iter().filter_map(|who| self.hands.get(who));
        let usual = middle(busy.map(|hand| hand.late)).unwrap_or_default();
        self.compare(now, watchers, usual);
        for watcher in watchers.iter().filter(|watcher| watcher.reach.is_some()) {
            if let Some(hand) = self.hands.get_mut(&watcher.who)
                && hand.judge(usual)
            {
                self.stuck.extend(hand.given());
            }
        }
    }

    /// Finds out for whom everything comes late, because their own line is too slow.
    fn compare(&mut self, now: Instant, watchers: &[&Watcher<K>], usual: Duration) {
        let is_chosen = |watcher: &&&Watcher<K>| self.chosen.contains(&watcher.who);
        let reaches = watchers.iter().filter(is_chosen);
        let reaches: Vec<_> = reaches
            .filter_map(|watcher| watcher.reach.as_ref())
            .collect();
        for who in &self.circle {
            let ways = reaches.iter().flat_map(|reach| reach.ways.iter());
            let ages = ways
                .filter(|way| way.0 == *who)
                .map(|(_, view)| view.backlog.age);
            let late = middle(ages).unwrap_or_default();
            if late > 2 * usual + BEHIND {
                self.behind.entry(*who).or_insert(now);
            } else {
                self.behind.remove(who);
            }
        }
        self.behind.retain(|who, _| self.circle.contains(who));
    }

    /// Whether everything comes late to somebody, no matter who hands it to them. That is not
    /// their fault if it happens to most people.
    #[must_use]
    pub fn is_behind(&self, now: Instant, who: K) -> bool {
        let is_late = |hand: &Hand| hand.rests() || hand.late > BEHIND / 2;
        let limit = if self.hands.get(&who).is_some_and(is_late) {
            CERTAIN_LATE
        } else {
            CERTAIN
        };
        let is_certain = |since: &Instant| now.saturating_duration_since(*since) > limit;
        2 * self.behind.len() < self.circle.len() && self.behind.get(&who).is_some_and(is_certain)
    }

    /// Chooses those who hand something on. Returns how many bytes per second they can, and how
    /// large the spare piece is, as a share of that.
    fn choose(&mut self, others: f64, most: f64) -> (f64, f64) {
        self.chosen.clear();
        self.has_spare = false;
        if self.is_enough || self.circle.len() < 2 {
            return (0.0, 0.0);
        }
        let count = (self.circle.len() - 1) as f64;
        let hands = self.hands.iter();
        // Whoever is weak is left alone even while whoever is strong has to rest.
        let strengths = hands.clone().map(|(_, hand)| hand.strength(count));
        let strongest = strengths.fold(0.0, f64::max);
        let mut rooms: Vec<_> = hands.map(|(who, hand)| (*who, hand.room(count))).collect();
        rooms.retain(|(_, room)| *room > (WEAK * strongest).max(1.0));
        rooms.sort_by(|a, b| b.1.total_cmp(&a.1));
        let best = rooms.first().map_or(0.0, |room| room.1);
        let second = rooms.get(1).map_or(0.0, |room| room.1);
        let is_even = rooms.len() > 2 && second > ALIKE * best;
        // A little more than necessary, and enough for a spare piece.
        let wish = 1.1 * most.min(self.own / (1.0 + others));
        let wish = if is_even { wish + best } else { wish };
        let mut all = 0.0;
        for (who, room) in rooms {
            if all < wish || room > WORTH * best {
                all += room;
                self.chosen.push(who);
            }
        }
        let safe = all - best;
        let spare = best / safe.max(1.0);
        self.has_spare = is_even && self.chosen.len() > 2 && spare < CHEAP;
        // After a large picture, they have to catch up first.
        let hands = self.chosen.iter().filter_map(|who| self.hands.get(who));
        let now: f64 = hands.map(|hand| hand.room_within(count, CATCH_UP)).sum();
        let ready = now / all.max(1.0);
        if self.has_spare {
            (ready * safe, spare)
        } else {
            (ready * all, 0.0)
        }
    }

    /// Somebody misses a piece of a picture, so it takes another way.
    pub fn miss(&mut self, picture: u32, place: usize) {
        self.stuck.push((picture, place));
    }

    /// Pieces that have to take another way, and whoever hands them on now.
    pub fn repair(&mut self, now: Instant) -> Vec<Stuck<K>> {
        let is_old = |time| now.saturating_duration_since(time) > AGAIN;
        while self.repaired.front().is_some_and(|done| is_old(done.0)) {
            self.repaired.pop_front();
        }
        let hands = &self.hands;
        let is_awake = |who: &&K| hands.get(who).is_some_and(|hand| !hand.rests());
        let awake: Vec<K> = self.chosen.iter().filter(is_awake).copied().collect();
        let stuck = std::mem::take(&mut self.stuck);
        if awake.is_empty() {
            return Vec::new();
        }
        let stuck = stuck.into_iter().filter_map(|(picture, place)| {
            let mut done = self.repaired.iter();
            if done.any(|done| (done.1, done.2) == (picture, place)) {
                return None;
            }
            let hand = awake[self.repaired.len() % awake.len()];
            self.repaired.push_back((now, picture, place));
            Some(Stuck {
                picture,
                place,
                hand,
            })
        });
        stuck.collect()
    }

    /// Decides how a picture of this size gets to everybody in the [circle](Self::circle).
    pub fn deal(&mut self, now: Instant, picture: u32, size: usize) -> Deal<K> {
        let everything = Deal {
            straight: size,
            pieces: 0,
            hands: Vec::new(),
        };
        let (whole, count) = (size as f64, self.circle.len() as f64);
        if !self.is_sharing() || count * whole < SMALL * self.known {
            return everything;
        }
        let straight = whole * self.straight;
        let rest = if straight < LEAST {
            whole
        } else {
            whole - straight
        };
        let others = (count - 1.0).max(1.0);
        let rooms = self.chosen.iter().filter_map(|who| {
            let share = self.hands.get(who)?.share(others);
            (share > 0.0).then_some((*who, share))
        });
        let mut rooms: Vec<(K, f64)> = rooms.collect();
        let all: f64 = rooms.iter().map(|room| room.1).sum();
        for (who, room) in &rooms {
            if let Some(hand) = self.hands.get_mut(who) {
                hand.due += rest * room / all;
            }
        }
        // The spare piece goes around among the best.
        let best = rooms.iter().map(|room| room.1).fold(0.0, f64::max);
        let good = rooms.iter().filter(|room| room.1 > ALIKE * best);
        let good: Vec<K> = good.map(|room| room.0).collect();
        self.turn = self.turn.wrapping_add(1);
        let spare = (self.has_spare && rooms.len() > 2 && good.len() > 1)
            .then(|| good[self.turn % good.len()]);
        rooms.retain(|room| Some(room.0) != spare);
        // A small picture has few pieces. Whoever has got less than others so far takes them.
        let due = |who: K| self.hands.get(&who).map_or(0.0, |hand| hand.due);
        rooms.sort_by(|a, b| due(b.0).total_cmp(&due(a.0)));
        rooms.truncate(((rest / GOOD).ceil() as usize).clamp(1, PIECES));
        rooms.sort_by(|a, b| b.1.total_cmp(&a.1));
        let mut all: f64 = rooms.iter().map(|room| room.1).sum();
        while rooms.len() > 1
            && let Some((_, least)) = rooms.last()
            && rest * least / all < LEAST
        {
            all -= least;
            rooms.pop();
        }
        if rooms.is_empty() {
            return everything;
        }
        // Every byte belongs to exactly one piece.
        let (pieces, mut left) = (rooms.len(), rest as usize);
        let mut hands = Vec::with_capacity(pieces + 1);
        for (who, room) in rooms {
            let piece = ((left as f64 * room / all).round() as usize).min(left);
            left -= piece;
            all -= room;
            hands.push((who, piece));
            if let Some(hand) = self.hands.get_mut(&who) {
                hand.due = (hand.due - piece as f64).max(-whole);
            }
        }
        let largest = hands.iter().map(|hand| hand.1).max().unwrap_or_default();
        hands.extend(spare.map(|who| (who, largest)));
        for (place, (who, piece)) in hands.iter().enumerate() {
            if let Some(hand) = self.hands.get_mut(who) {
                hand.give(now, picture, place, others * (*piece as f64 + AROUND));
            }
        }
        let handed: usize = hands[..pieces].iter().map(|hand| hand.1).sum();
        Deal {
            straight: size - handed,
            pieces,
            hands,
        }
    }
}

#[cfg(test)]
mod tests {
    use proptest::prelude::*;

    use super::*;
    use crate::flow::Backlog;

    /// Somebody who can send so many megabits per second.
    fn watcher(who: usize, count: usize, megabits: f64, age: u64) -> Watcher<usize> {
        let view = |age| View {
            rate: 100e6 / 8.0,
            backlog: Backlog {
                bytes: 0,
                age: Duration::from_millis(age),
                ..Backlog::default()
            },
            wait: Duration::ZERO,
        };
        let others = (0..count).filter(|other| *other != who);
        Watcher {
            who,
            way: view(0),
            reach: Some(Reach {
                free: megabits * 1e6 / 8.0,
                ways: others.map(|other| (other, view(age))).collect(),
            }),
        }
    }

    /// A crew that has got used to those who can send so much, for whoever can send `own`.
    fn crew(own: f64, frees: &[f64]) -> (Crew<usize>, Instant) {
        let start = Instant::now();
        let mut crew = Crew::default();
        for tick in 0..100 {
            let watchers = frees.iter().enumerate();
            let watchers = watchers.map(|(who, free)| watcher(who, frees.len(), *free, 0));
            let now = start + tick * Duration::from_millis(50);
            let own = Some(own * 1e6 / 8.0);
            crew.hear(now, own, &watchers.collect::<Vec<_>>(), 0, 0.0, 12e6);
        }
        (crew, start + Duration::from_secs(5))
    }

    #[test]
    fn whole_pictures_go_to_everybody_if_that_is_not_too_much() {
        let (mut crew, now) = crew(100.0, &[20.0; 4]);
        assert!(!crew.is_sharing() && !crew.needs_help());
        let deal = crew.deal(now, 1, 50_000);
        assert_eq!(
            (deal.straight, deal.pieces, deal.hands.len()),
            (50_000, 0, 0)
        );
    }

    #[test]
    fn everybody_gets_what_they_can_do() {
        // The last one is a lot weaker than the others.
        let (mut crew, now) = crew(20.0, &[9.0, 18.0, 12.0, 1.0]);
        assert!(crew.is_sharing() && crew.needs_help());
        let mut sums = [0; 4];
        for picture in 0..60 {
            let deal = crew.deal(now, picture, 30_000);
            assert!(deal.straight == 0 && deal.hands.len() == deal.pieces);
            for (hand, piece) in deal.hands {
                sums[hand] += piece;
            }
        }
        let share = |hand: usize| sums[hand] as f64 / (60.0 * 30_000.0);
        let is_near = |hand: usize, all: f64| (share(hand) - all).abs() < 0.01;
        assert!(
            is_near(0, 9.0 / 39.0) && is_near(1, 18.0 / 39.0),
            "{sums:?}"
        );
        assert!(is_near(2, 12.0 / 39.0) && is_near(3, 0.0), "{sums:?}");
    }

    #[test]
    fn a_spare_piece_goes_around() {
        let (mut crew, now) = crew(20.0, &[20.0; 6]);
        let mut spares = [0; 6];
        for picture in 0..60 {
            let deal = crew.deal(now, picture, 30_000);
            assert_eq!((deal.pieces, deal.hands.len()), (5, 6));
            let largest = deal.hands[..5].iter().map(|hand| hand.1).max();
            assert_eq!(Some(deal.hands[5].1), largest);
            spares[deal.hands[5].0] += 1;
        }
        assert_eq!(spares, [10; 6]);
        // Something tiny goes to everybody at once.
        assert_eq!(crew.deal(now, 60, 300).pieces, 0);
    }

    #[test]
    fn whoever_cannot_reach_everybody_gets_whole_pictures() {
        let start = Instant::now();
        let mut crew = Crew::default();
        // Every pair here has no way to each other.
        let mut gather = |count: usize, gaps: &[(usize, usize)]| {
            let watchers = (0..count).map(|who| {
                // Whoever has a higher number can do more.
                let mut watcher = watcher(who, count, 20.0 + who as f64, 0);
                let is_gap = |other: usize| {
                    let pairs = [(who, other), (other, who)];
                    gaps.iter().any(|gap| pairs.contains(gap))
                };
                let reach = watcher.reach.as_mut().expect("everybody has one");
                reach.ways.retain(|(other, _)| !is_gap(*other));
                watcher
            });
            let watchers: Vec<_> = watchers.collect();
            crew.hear(start, Some(2.5e6), &watchers, 0, 0.0, 12e6);
            crew.circle().to_vec()
        };
        assert_eq!(gather(5, &[]), [0, 1, 2, 3, 4]);
        // Only one of the two has to go, the one who can do less.
        assert_eq!(gather(5, &[(3, 4)]), [0, 1, 2, 4]);
        // The others do not know somebody new.
        assert_eq!(
            gather(6, &[(5, 0), (5, 1), (5, 2), (5, 4)]),
            [0, 1, 2, 3, 4]
        );
        assert_eq!(gather(6, &[(5, 4)]), [0, 1, 2, 3, 4]);
        assert_eq!(gather(6, &[]), [0, 1, 2, 3, 4, 5]);
        assert_eq!(gather(4, &[(0, 1), (0, 2), (0, 3), (2, 3)]), [1, 3]);
    }

    #[test]
    fn what_gets_stuck_takes_another_way() {
        let (mut crew, now) = crew(20.0, &[20.0; 4]);
        let deal = crew.deal(now, 7, 30_000);
        let hands = deal.hands.iter().enumerate();
        let place = hands
            .clone()
            .find(|(_, hand)| hand.0 == 2)
            .map(|hand| hand.0);
        let watchers = [0, 1, 3].map(|who| watcher(who, 4, 20.0, 0));
        crew.hear(now, Some(2.5e6), &watchers, 0, 0.0, 12e6);
        let stuck = crew.repair(now);
        assert_eq!(stuck.len(), 1);
        assert_eq!((stuck[0].picture, Some(stuck[0].place)), (7, place));
        assert_ne!(stuck[0].hand, 2);
        // Once is enough for everybody who misses it.
        crew.miss(7, stuck[0].place);
        crew.miss(7, stuck[0].place);
        assert_eq!(crew.repair(now), []);
        crew.miss(7, stuck[0].place);
        assert_eq!(crew.repair(now + 2 * AGAIN).len(), 1);
    }

    proptest! {
        #[test]
        fn every_byte_is_dealt_once(
            own in 1.0..60.0_f64,
            frees in prop::collection::vec(0.1..200.0_f64, 2..30),
            sizes in prop::collection::vec(1_usize..400_000, 1..20),
        ) {
            let (mut crew, now) = crew(own, &frees);
            for (picture, size) in sizes.into_iter().enumerate() {
                let deal = crew.deal(now, picture as u32, size);
                let handed: usize = deal.hands[..deal.pieces].iter().map(|hand| hand.1).sum();
                prop_assert_eq!(deal.straight + handed, size);
                prop_assert!(deal.pieces <= PIECES && deal.hands.len() <= deal.pieces + 1);
                let mut hands: Vec<_> = deal.hands.iter().map(|hand| hand.0).collect();
                hands.sort_unstable();
                hands.dedup();
                prop_assert_eq!(hands.len(), deal.hands.len());
            }
        }
    }
}
