//! Whose clock is right.
//!
//! LANlah asks no server what time it is. Instead, all clients tell each other what their
//! clocks say. If most of them agree and one does not, that one is wrong, and its client goes
//! by the others from then on. The same happens as soon as somebody sets a clock that was
//! right before, because a second one that nobody can set shows how far it has leapt.
//!
//! If two people who know nothing about each other's clocks are alone, nobody can tell which
//! of them is right. Then nothing is corrected, and both of them get to know about it.

use std::collections::HashMap;
use std::time::Duration;

use lanlah_store::ClockNote;
use lanlah_wire::clock::{Clock, DRIFT};
use lanlah_wire::control::Control;
use lanlah_wire::id::PeerId;
use lanlah_wire::op::Timestamp;

use crate::steady::steady;

/// If a clock goes on by this much more or less than it should, in milliseconds, somebody has
/// set it.
const LEAP: i64 = 5_000;
/// How long it is worth something what was known when LANlah was closed.
const FRESH: Duration = Duration::from_hours(7 * 24);

/// How much a clock counts about which nothing is known.
const UNKNOWN: u32 = 2;
/// How much it counts what was known when LANlah was closed. Whoever agrees with the clock of
/// this computer counts more, because it may have been set since.
const REMEMBERED: u32 = 3;
/// How much a clock counts that has agreed with others before and has gone on evenly since.
const PROVEN: u32 = 4;
/// How much has to come together. One clock alone that nobody knows is not enough.
const ENOUGH: u32 = 3;

/// What a clock says.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Reading {
    /// How far it is ahead of the clock of this computer, in milliseconds.
    ahead: i64,
    /// How much it counts.
    weight: u32,
}

/// The clocks of everybody.
#[derive(Debug)]
pub(crate) struct Clocks {
    /// The one that everything goes by.
    clock: Clock,
    /// What the clock of this computer said when it was last looked at, and for how long the
    /// computer had been running then.
    looked: (Timestamp, Duration),
    /// Whether the clock of this computer has agreed with others and has gone on evenly since.
    is_proven: bool,
    /// What has been found out about the time, if the clock of this computer is wrong.
    known: Option<Reading>,
    /// What was known when LANlah was closed.
    note: Option<ClockNote>,
    others: HashMap<PeerId, Reading>,
}

/// Whether two times are the same as far as anybody minds.
const fn is_near(one: i64, other: i64) -> bool {
    one.abs_diff(other) <= DRIFT.as_millis() as u64
}

/// The time that most agree on, as how far that is ahead of the clock of this computer.
/// Nothing if nobody can say.
fn agreed(all: &[Reading]) -> Option<i64> {
    let support = |time: i64| -> u32 {
        let near = all.iter().filter(|other| is_near(other.ahead, time));
        near.map(|other| other.weight).sum()
    };
    let best = all.iter().map(|one| one.ahead);
    let best = best.max_by_key(|time| support(*time))?;
    let most = support(best);
    let is_rival = |other: &Reading| !is_near(other.ahead, best) && support(other.ahead) >= most;
    if most < ENOUGH || all.iter().any(is_rival) {
        return None;
    }
    let near = all.iter().map(|one| one.ahead);
    let mut near: Vec<i64> = near.filter(|time| is_near(*time, best)).collect();
    near.sort_unstable();
    Some(near[near.len() / 2])
}

impl Clocks {
    pub(crate) fn new(clock: Clock, note: Option<ClockNote>) -> Self {
        let mut clocks = Self {
            looked: (clock.own(), steady()),
            clock,
            is_proven: false,
            known: None,
            note,
            others: HashMap::new(),
        };
        clocks.recall();
        clocks.judge(|_| false);
        clocks
    }

    /// Goes on with what was known when LANlah was closed, if that can still be right.
    fn recall(&mut self) {
        let Some(note) = self.note else {
            return;
        };
        let then = note.time.shifted(-(DRIFT.as_millis() as i64));
        let can_be = |time: Timestamp| time >= then && time.since(note.time) <= FRESH;
        if !can_be(self.looked.0.shifted(note.shift)) {
            return;
        }
        if note.is_proven {
            self.is_proven = true;
        } else {
            self.known = Some(Reading {
                ahead: note.shift,
                weight: REMEMBERED,
            });
        }
    }

    /// What there is to know when LANlah is closed.
    pub(crate) fn note(&self) -> Option<ClockNote> {
        self.clock.is_sure().then(|| ClockNote {
            time: self.clock.now(),
            shift: self.clock.shift(),
            is_proven: self.is_proven,
        })
    }

    /// What the others should know about the clock of this computer.
    pub(crate) fn own(&self) -> Control {
        Control::Time {
            now: self.clock.own(),
            is_proven: self.is_proven,
        }
    }

    /// Whether the clock of this computer has agreed with others and has gone on evenly since.
    pub(crate) const fn is_proven(&self) -> bool {
        self.is_proven
    }

    /// Looks at the clock of this computer. Returns whether somebody has set it.
    pub(crate) fn look(&mut self) -> bool {
        let (time, running) = (self.clock.own(), steady());
        let (time_before, running_before) = self.looked;
        self.looked = (time, running);
        let passed = running.saturating_sub(running_before).as_millis() as i64;
        let leap = time.as_millis() as i64 - time_before.as_millis() as i64 - passed;
        if leap.abs() < LEAP {
            return false;
        }
        tracing::info!(milliseconds = leap, "somebody has set the clock");
        for other in self.others.values_mut() {
            other.ahead -= leap;
        }
        if let Some(known) = &mut self.known {
            known.ahead -= leap;
        } else if self.is_proven {
            // It was right until just now.
            self.known = Some(Reading {
                ahead: -leap,
                weight: PROVEN,
            });
        }
        self.is_proven = false;
        if self.known.is_none() {
            // Many computers only find out what time it is some seconds after they start.
            self.recall();
        }
        true
    }

    /// Somebody says what time it is.
    pub(crate) fn hear(&mut self, peer: PeerId, time: Timestamp, is_proven: bool) {
        let ahead = time.as_millis() as i64 - self.clock.own().as_millis() as i64;
        let weight = if is_proven { PROVEN } else { UNKNOWN };
        self.others.insert(peer, Reading { ahead, weight });
    }

    pub(crate) fn lose(&mut self, peer: PeerId) {
        self.others.remove(&peer);
    }

    /// Finds out what time it is from those who count.
    pub(crate) fn judge(&mut self, counts: impl Fn(PeerId) -> bool) {
        let others = self.others.iter().filter(|(peer, _)| counts(**peer));
        let others: Vec<Reading> = others.map(|(_, reading)| *reading).collect();
        let own = Reading {
            ahead: 0,
            weight: if self.is_proven { PROVEN } else { UNKNOWN },
        };
        let mut all = others.clone();
        all.push(own);
        all.extend(self.known);
        match agreed(&all) {
            Some(ahead) if is_near(ahead, 0) => {
                self.is_proven = true;
                self.known = None;
                self.clock.set(0, true);
            }
            Some(ahead) => {
                self.is_proven = false;
                let is_backed = others.iter().any(|other| is_near(other.ahead, ahead));
                let known = match self.known {
                    // Nothing has to move whenever somebody comes whose clock is a little
                    // different.
                    Some(known) if known.ahead.abs_diff(ahead) < LEAP.unsigned_abs() => known,
                    _ => Reading {
                        ahead,
                        weight: PROVEN,
                    },
                };
                self.known = Some(Reading {
                    weight: if is_backed { PROVEN } else { known.weight },
                    ..known
                });
                self.clock.set(known.ahead, true);
            }
            // What was known before may still turn out to be right.
            None => {
                let shift = self.known.map_or(0, |known| known.ahead);
                self.clock.set(shift, false);
            }
        }
    }

    /// Everybody whose clock says something else than the one that everything goes by, and
    /// how far it is ahead of that, in milliseconds.
    pub(crate) fn others(&self) -> impl Iterator<Item = (PeerId, i64)> {
        let shift = self.clock.shift();
        let others = self.others.iter();
        others.map(move |(peer, reading)| (*peer, reading.ahead - shift))
    }
}

#[cfg(test)]
mod tests {
    use proptest::prelude::*;

    use super::*;

    const HOUR: i64 = 60 * 60 * 1000;
    const YEAR: i64 = 365 * 24 * HOUR;

    /// The clocks as somebody sees them whose own one is so far ahead.
    fn clocks(ahead: i64, note: Option<ClockNote>) -> Clocks {
        let clock = Clock::default();
        clock.imagine(ahead);
        Clocks::new(clock, note)
    }

    fn peer(number: u8) -> PeerId {
        PeerId::from_bytes([number; 32])
    }

    /// Somebody's clock says something, compared with the right time.
    fn hear(clocks: &mut Clocks, number: u8, ahead: i64, is_proven: bool) {
        clocks.hear(peer(number), Timestamp::now().shifted(ahead), is_proven);
        clocks.judge(|_| true);
    }

    /// The clock of the computer is set. Returns what everything goes by then, compared with
    /// the right time.
    fn set(clocks: &mut Clocks, ahead: i64) -> i64 {
        clocks.clock.imagine(ahead);
        assert!(clocks.look());
        clocks.judge(|_| true);
        off(clocks)
    }

    /// How many hours everything is off that goes by this clock.
    fn off(clocks: &Clocks) -> i64 {
        let ahead = clocks.clock.now().as_millis() as i64 - Timestamp::now().as_millis() as i64;
        (ahead + HOUR / 2).div_euclid(HOUR)
    }

    fn state(clocks: &Clocks) -> (i64, bool, bool) {
        (off(clocks), clocks.clock.is_sure(), clocks.is_proven)
    }

    #[test]
    fn most_clocks_are_right() {
        let mut own = clocks(3 * HOUR, None);
        assert_eq!(state(&own), (3, false, false));
        hear(&mut own, 1, 0, false);
        assert_eq!(state(&own), (3, false, false), "it could be either of them");
        hear(&mut own, 2, 20_000, false);
        assert_eq!(state(&own), (0, true, false));
        // It stays like that when they are gone.
        for number in 1..=2 {
            own.lose(peer(number));
            own.judge(|_| true);
            assert_eq!(state(&own), (0, true, false));
        }
        // Somebody else has the same wrong clock, but that is only one.
        hear(&mut own, 3, 3 * HOUR, false);
        assert_eq!(state(&own).0, 0);
        hear(&mut own, 4, 3 * HOUR, false);
        assert_eq!(
            state(&own),
            (3, true, true),
            "three know better than one memory"
        );
    }

    #[test]
    fn a_clock_that_was_right_before_counts_more() {
        let mut own = clocks(-3 * HOUR, None);
        hear(&mut own, 1, 0, true);
        assert_eq!(state(&own), (0, true, false));
        let mut other = clocks(0, None);
        hear(&mut other, 1, 0, false);
        assert_eq!(state(&other), (0, true, true));
        hear(&mut other, 2, HOUR, false);
        assert_eq!(state(&other), (0, true, true));
        // Two that were right before, but not both of them now.
        other.lose(peer(1));
        hear(&mut other, 2, HOUR, true);
        assert_eq!(state(&other), (0, false, true));
        let others: Vec<_> = other
            .others()
            .map(|(peer, ahead)| (peer, ahead / 60_000))
            .collect();
        assert_eq!(others, [(peer(2), 60)]);
        other.lose(peer(2));
        other.judge(|_| true);
        assert_eq!(state(&other), (0, true, true));
    }

    #[test]
    fn nobody_else_is_needed_to_notice_that_a_clock_was_set() {
        let mut own = clocks(0, None);
        hear(&mut own, 1, 0, false);
        own.lose(peer(1));
        assert!(!own.look());
        // A year ahead for a game, and back again.
        assert_eq!(set(&mut own, YEAR), 0);
        assert_eq!(state(&own), (0, true, false));
        assert_eq!(own.clock.shift() / HOUR, -YEAR / HOUR);
        assert_eq!(set(&mut own, 2 * YEAR), 0);
        assert_eq!(set(&mut own, 0), 0);
        assert_eq!(state(&own), (0, true, true));
        assert_eq!(own.clock.shift(), 0);

        // If it was never known to be right, whoever has set it knows best.
        let mut own = clocks(-9 * YEAR, None);
        assert_eq!(set(&mut own, 0), 0);
        assert_eq!(state(&own), (0, false, false));
    }

    #[test]
    fn it_remembers_what_was_wrong() {
        let mut own = clocks(YEAR, None);
        assert_eq!(own.note(), None);
        hear(&mut own, 1, 0, true);
        let note = own.note();
        assert_eq!(state(&clocks(YEAR, note)), (0, true, false));
        // It was set right in the meantime, and that is as good as nothing.
        assert_eq!(state(&clocks(0, note)), (0, false, false));
        // It was set to something else.
        assert!(!state(&clocks(2 * YEAR, note)).1);

        // Three hours are not enough to notice that. A single other clock is.
        let mut own = clocks(3 * HOUR, None);
        hear(&mut own, 1, 0, true);
        let mut later = clocks(3 * HOUR, own.note());
        later.note = None;
        assert_eq!(state(&later), (0, true, false));
        assert_eq!(set(&mut later, 0), 0);
        let mut later = clocks(
            0,
            own.note().map(|note| ClockNote {
                time: note.time.shifted(-9 * HOUR),
                ..note
            }),
        );
        assert_eq!(state(&later), (-3, true, false));
        hear(&mut later, 1, 0, false);
        assert_eq!(state(&later), (0, true, true));
    }

    #[test]
    fn many_computers_find_out_a_little_later() {
        let mut own = clocks(0, None);
        hear(&mut own, 1, 0, false);
        let note = own.note();
        // The battery is empty, and it takes some seconds until the clock is set.
        let mut own = clocks(-9 * YEAR, note);
        assert!(!state(&own).1);
        assert_eq!(set(&mut own, 0), 0);
        assert_eq!(state(&own), (0, true, true));
    }

    #[test]
    fn strangers_have_nothing_to_say() {
        let mut own = clocks(0, None);
        for number in 1..9 {
            own.hear(peer(number), Timestamp::now().shifted(YEAR), true);
        }
        own.judge(|_| false);
        assert_eq!(state(&own), (0, false, false));
        own.judge(|other| other == peer(1));
        assert!(state(&own).1);
    }

    proptest! {
        #[test]
        fn those_who_agree_win(
            right in 3..9_usize,
            wrong in prop::collection::vec(-3 * YEAR..3 * YEAR, 0..3),
            drift in prop::collection::vec(-20_000_i64..20_000, 9),
            seed: u64,
        ) {
            let time = 5 * YEAR;
            let mut all: Vec<Reading> = drift[..right].iter().map(|drift| time + drift)
                .chain(wrong)
                .map(|ahead| Reading { ahead, weight: UNKNOWN })
                .collect();
            let shift = seed as usize % all.len();
            all.rotate_left(shift);
            let found = agreed(&all).unwrap();
            prop_assert!((found - time).abs() <= 20_000, "{found}");
        }

        #[test]
        fn nobody_wins_a_draw(one in -YEAR..YEAR, other in 2 * YEAR..3 * YEAR, count in 1..5_usize) {
            let reading = |ahead| Reading { ahead, weight: PROVEN };
            let mut all = vec![reading(one); count];
            all.extend(vec![reading(other); count]);
            prop_assert_eq!(agreed(&all), None);
            all.push(reading(one));
            prop_assert_eq!(agreed(&all), Some(one));
        }
    }
}
