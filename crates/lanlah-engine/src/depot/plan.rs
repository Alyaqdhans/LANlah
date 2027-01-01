//! Decides who is asked for which parts of a file.
//!
//! Several people may have it, and some of them are only just getting it as well. Whoever
//! has all of it is asked for what nobody else has yet, so that the others can hand it to
//! each other afterwards. Its sender often has to send no more than one copy that way, no
//! matter how many want to have it.
//!
//! Whoever watches a film cannot wait for its turn. What they [wish for](Plan::wish) comes first,
//! and if they look at another place, nobody has to send any more what they wanted before.

use std::collections::HashMap;
use std::ops::Range;
use std::time::Duration;

use lanlah_files::PartSet;
use lanlah_wire::id::PeerId;
use tokio::time::Instant;

/// Bytes that somebody is asked for before any of them have come. Nobody knows yet how fast
/// they are.
const FIRST: u64 = 1024 * 1024;
/// The same for whoever is very fast.
const MOST: u64 = 16 * 1024 * 1024;
/// How many questions that is, so that nobody ever has to wait for the next one.
const QUESTIONS: u64 = 4;
/// Whoever answers in less than this can be asked for more.
const QUICK: Duration = Duration::from_millis(300);
/// Whoever needs longer than this is asked for less. Otherwise there would be nothing left
/// that others could be asked for.
const SLOW: Duration = Duration::from_millis(1200);
/// How long somebody is left alone after something has gone wrong. If it happens again, it is
/// four times as long.
const PAUSE: Duration = Duration::from_millis(300);
/// After this time, whoever has nothing else to do helps out with what somebody else was
/// asked for.
const PATIENCE: Duration = Duration::from_secs(2);
/// The same when somebody is waiting for it.
const HURRY: Duration = Duration::from_millis(400);
/// Nobody is asked for more parts at once that somebody is waiting for. Otherwise, it would take too
/// long until the first of them has come.
const SHORT: u64 = 2;

/// Somebody who has some of it.
#[derive(Debug)]
struct Source {
    has: PartSet,
    /// How many parts they are asked for before any of them have come.
    window: u64,
    /// Since when that is so.
    since: Instant,
    /// When something has gone wrong the last time.
    failed: Option<Instant>,
    /// How often that has happened in a row.
    failures: u32,
}

impl Source {
    /// Whether they are left alone, because something has just gone wrong.
    fn rests(&self, now: Instant) -> bool {
        let pause = PAUSE * 4_u32.pow(self.failures.clamp(1, 5) - 1);
        self.failed.is_some_and(|failed| now < failed + pause)
    }
}

/// Parts that somebody was asked for.
#[derive(Debug)]
struct Row {
    peer: PeerId,
    parts: Range<u64>,
    since: Instant,
    /// Whether somebody else was asked for the same.
    is_shared: bool,
}

/// What is still missing of a file, and who was asked for it.
#[derive(Debug)]
pub(super) struct Plan {
    /// What is here, and what nobody wants.
    have: PartSet,
    /// Parts that somebody was asked for and that are not here yet.
    asked: PartSet,
    sources: HashMap<PeerId, Source>,
    rows: HashMap<u64, Row>,
    /// The number of the next row.
    number: u64,
    /// How many parts somebody is asked for in the beginning, and at most.
    windows: (u64, u64),
    /// Where whoever has everything goes on.
    cursor: u64,
    /// Where they begin again when others have what comes next is a matter of chance, so that
    /// not everybody goes for the same.
    chance: u64,
    /// What goes before everything else, the most urgent first.
    wishes: Vec<Range<u64>>,
    /// Whether nothing else is wanted.
    is_picky: bool,
}

impl Plan {
    /// Everything that is not in `have` is still missing. Its parts have a size of `part`
    /// bytes. Looking for them starts at `start`, which should be somewhere else for
    /// everybody, and so should `chance`.
    pub(super) fn new(have: PartSet, part: u64, start: u64, chance: u64) -> Self {
        Self {
            asked: PartSet::none(have.size()),
            sources: HashMap::new(),
            rows: HashMap::new(),
            number: 0,
            // Even if parts are very large, the next one is asked for before one has come.
            windows: ((FIRST / part).max(2), (MOST / part).max(2)),
            cursor: start % have.size().max(1),
            chance: chance | 1,
            have,
            wishes: Vec::new(),
            is_picky: false,
        }
    }

    /// From now on, these parts go before everything else, the most urgent ones first. If this
    /// `is_all`, nothing else is wanted.
    pub(super) fn wish(&mut self, wishes: Vec<Range<u64>>, is_all: bool) {
        self.wishes = wishes;
        self.is_picky = is_all;
    }

    /// Takes back what nobody needs to send any more: if somebody is waiting for something, that is
    /// everything else. Returns the numbers of those rows.
    pub(super) fn call_off(&mut self) -> Vec<u64> {
        let have = &self.have;
        let is_waiting = |wish: &Range<u64>| wish.clone().any(|part| !have.contains(part));
        if !self.is_picky && !self.wishes.iter().any(is_waiting) {
            return Vec::new();
        }
        let wishes = &self.wishes;
        let is_of_use = |row: &Row| {
            let mut parts = row.parts.clone().filter(|part| !have.contains(*part));
            parts.any(|part| wishes.iter().any(|wish| wish.contains(&part)))
        };
        let rows = self.rows.iter().filter(|(_, row)| !is_of_use(row));
        let rows: Vec<u64> = rows.map(|(number, _)| *number).collect();
        for number in &rows {
            self.forget(*number);
        }
        rows
    }

    /// Nothing more comes of a row. What is missing of it has to come from somewhere else, unless
    /// somebody was asked for it anyway.
    fn forget(&mut self, number: u64) -> Option<Row> {
        let row = self.rows.remove(&number)?;
        for part in row.parts.clone() {
            let is_asked = |other: &Row| other.parts.contains(&part);
            if !self.rows.values().any(is_asked) {
                self.asked.remove(part);
            }
        }
        Some(row)
    }

    /// Whether nothing is missing.
    pub(super) const fn is_complete(&self) -> bool {
        self.have.is_complete()
    }

    /// Whether anybody was asked for anything.
    pub(super) fn is_waiting(&self) -> bool {
        !self.rows.is_empty()
    }

    /// Starts again with what is really here.
    pub(super) fn correct(&mut self, have: PartSet) {
        self.have = have;
    }

    /// Somebody has these parts.
    pub(super) fn hear(&mut self, peer: PeerId, has: PartSet, now: Instant) {
        if let Some(source) = self.sources.get_mut(&peer) {
            source.has = has;
            return;
        }
        let source = Source {
            has,
            window: self.windows.0,
            since: now,
            failed: None,
            failures: 0,
        };
        self.sources.insert(peer, source);
    }

    /// Somebody is gone or does not have it any more. Returns whether they were known. The
    /// rows that they were asked for end on their own.
    pub(super) fn lose(&mut self, peer: PeerId) -> bool {
        self.sources.remove(&peer).is_some()
    }

    /// A part has arrived. Returns whether it was missing.
    pub(super) fn arrived(&mut self, part: u64, peer: PeerId) -> bool {
        self.asked.remove(part);
        if let Some(source) = self.sources.get_mut(&peer) {
            source.failures = 0;
        }
        self.have.insert(part)
    }

    /// Somebody has answered, or has not. If it has failed, whoever was asked is left alone for a
    /// moment. Returns how often that has happened to them in a row.
    pub(super) fn ended(&mut self, number: u64, has_failed: bool, now: Instant) -> u32 {
        let Some(row) = self.forget(number) else {
            return 0;
        };
        let Some(source) = self.sources.get_mut(&row.peer) else {
            return 0;
        };
        if !has_failed {
            // What was asked before the last change says nothing about it.
            if row.since >= source.since {
                let took = now.duration_since(row.since);
                if took < QUICK && source.window < self.windows.1 {
                    source.window = (source.window * 2).min(self.windows.1);
                    source.since = now;
                } else if took > SLOW && source.window > 2 {
                    source.window = (source.window / 2).max(2);
                    source.since = now;
                }
            }
            return 0;
        }
        // What was asked before the last failure has failed for the same reason.
        if source.failed.is_none_or(|failed| row.since >= failed) {
            source.failures += 1;
            source.failed = Some(now);
        }
        source.failures
    }

    /// Whether somebody can be asked for something at the moment.
    pub(super) fn has_time(&self, peer: PeerId, now: Instant) -> bool {
        let Some(source) = self.sources.get(&peer) else {
            return false;
        };
        let rows = self.rows.values().filter(|row| row.peer == peer);
        let open: u64 = rows.map(|row| row.parts.end - row.parts.start).sum();
        open < source.window && !source.rests(now)
    }

    /// Everybody who can be asked for something at the moment.
    pub(super) fn idle(&self, now: Instant) -> Vec<PeerId> {
        let mut idle: Vec<_> = self.sources.iter().collect();
        idle.retain(|(peer, _)| self.has_time(**peer, now));
        // Whoever has less of it goes first. The others can be asked for anything.
        idle.sort_unstable_by_key(|(peer, source)| (source.has.count(), **peer));
        idle.into_iter().map(|(peer, _)| *peer).collect()
    }

    /// The next parts that somebody is asked for, with the number of that row.
    pub(super) fn next(&mut self, peer: PeerId, now: Instant) -> Option<(u64, Range<u64>)> {
        let urgent = self.wished(peer);
        let parts = urgent.or_else(|| self.help(peer, now, HURRY, true));
        let parts = match parts {
            None if self.is_picky => return None,
            None => self.untouched(peer),
            parts => parts,
        };
        let parts = parts.or_else(|| self.help(peer, now, PATIENCE, false))?;
        let number = self.number;
        self.number += 1;
        self.asked.insert_row(parts.start, parts.end - parts.start);
        let row = Row {
            peer,
            parts: parts.clone(),
            since: now,
            is_shared: false,
        };
        self.rows.insert(number, row);
        Some((number, parts))
    }

    /// Parts that somebody is waiting for and nobody was asked for.
    fn wished(&self, peer: PeerId) -> Option<Range<u64>> {
        let source = self.sources.get(&peer)?;
        let length = (source.window / QUESTIONS).clamp(1, SHORT);
        let is_free = |part: &u64| {
            source.has.contains(*part) && !self.have.contains(*part) && !self.asked.contains(*part)
        };
        let mut wishes = self.wishes.iter();
        wishes.find_map(|wish| {
            let first = wish.clone().find(is_free)?;
            let rest = first + 1..wish.end.min(first + length);
            Some(first..first + 1 + rest.take_while(is_free).count() as u64)
        })
    }

    /// Parts that nobody was asked for.
    fn untouched(&mut self, peer: PeerId) -> Option<Range<u64>> {
        let source = self.sources.get(&peer)?;
        let (has, length) = (&source.has, (source.window / QUESTIONS).max(1));
        let row = |first: u64, taken: &[&PartSet]| {
            let is_free = |part: &u64| {
                has.contains(*part) && !taken.iter().any(|others| others.contains(*part))
            };
            let rest = (first + 1..first + length).take_while(is_free);
            first..first + 1 + rest.count() as u64
        };
        let taken = [&self.have, &self.asked];
        if !has.is_complete() {
            return Some(row(has.next_without(0, &taken)?, &taken));
        }

        let mut elsewhere = PartSet::none(self.have.size());
        let mut others = self.sources.values();
        for other in others.by_ref().filter(|other| !other.has.is_complete()) {
            elsewhere.insert_all(&other.has);
        }
        let rare = [&self.have, &self.asked, &elsewhere];
        let find = |from: u64, taken: &[&PartSet]| {
            let next = has.next_without(from, taken);
            next.or_else(|| has.next_without(0, taken))
        };
        let row = match find(self.cursor, &rare) {
            Some(next) if next == self.cursor || elsewhere.count() == 0 => row(next, &rare),
            Some(_) => {
                self.chance ^= self.chance << 13;
                self.chance ^= self.chance >> 7;
                self.chance ^= self.chance << 17;
                row(find(self.chance % self.have.size(), &rare)?, &rare)
            }
            // Others have everything else, but that does not mean that they are any faster.
            None => row(find(self.cursor, &taken)?, &taken),
        };
        self.cursor = row.end;
        Some(row)
    }

    /// Parts that somebody else was asked for so long ago. They may be much slower. Either any of
    /// them, or `only` those that somebody is waiting for.
    fn help(
        &mut self,
        peer: PeerId,
        now: Instant,
        patience: Duration,
        only: bool,
    ) -> Option<Range<u64>> {
        let has = &self.sources.get(&peer)?.has;
        let (have, wishes) = (&self.have, &self.wishes);
        let missing = |row: &Row| {
            let is_wished = |part: &u64| wishes.iter().any(|wish| wish.contains(part));
            let missing = |part: &u64| {
                has.contains(*part) && !have.contains(*part) && (!only || is_wished(part))
            };
            let missing: Vec<u64> = row.parts.clone().filter(missing).collect();
            missing
        };
        let rows = self.rows.values_mut();
        let rows = rows.filter(|row| {
            row.peer != peer && !row.is_shared && now.duration_since(row.since) >= patience
        });
        let (row, missing) = rows
            .map(|row| {
                let missing = missing(row);
                (row, missing)
            })
            .filter(|(_, missing)| !missing.is_empty())
            .max_by_key(|(row, missing)| (missing.len(), std::cmp::Reverse(row.since)))?;
        row.is_shared = true;
        // They go on at the beginning, so this one starts in the middle.
        let half = &missing[missing.len() / 2..];
        let first = *half.first()?;
        let row = half.iter().zip(first..);
        let end = row.take_while(|(part, next)| *part == next).count() as u64;
        Some(first..first + end)
    }
}

#[cfg(test)]
mod tests {
    use lanlah_wire::file::Held;
    use proptest::prelude::*;

    use super::*;

    const PART: u64 = 256 * 1024;

    fn peer(number: u8) -> PeerId {
        PeerId::from_bytes([number; 32])
    }

    fn some(rows: &[(u64, u64)], size: u64) -> PartSet {
        PartSet::of(&Held::Rows(rows.to_vec()), size)
    }

    fn plan(size: u64, start: u64) -> Plan {
        Plan::new(PartSet::none(size), PART, start, 7)
    }

    impl Plan {
        /// Somebody has these parts, and is known to be fast.
        fn know(&mut self, number: u8, has: PartSet, now: Instant) {
            self.hear(peer(number), has, now);
            let source = self.sources.get_mut(&peer(number)).unwrap();
            source.window = self.windows.1;
        }
    }

    #[test]
    fn everything_is_asked_for_once() {
        let now = Instant::now();
        let mut plan = plan(100, 40);
        plan.know(1, PartSet::all(100), now);
        plan.know(2, PartSet::all(100), now);
        let mut rows = Vec::new();
        while let Some(who) = plan.idle(now).first().copied() {
            let Some((_, parts)) = plan.next(who, now) else {
                break;
            };
            rows.push(parts);
        }
        // Both have four questions to answer, and the rest has to wait.
        assert_eq!(rows.len(), 7);
        assert_eq!(rows[0], 40..56);
        assert_eq!(rows[4], 0..16);
        let sum: u64 = rows.iter().map(|row| row.end - row.start).sum();
        assert_eq!(sum, 100);
    }

    #[test]
    fn what_others_do_not_have_is_worth_more() {
        let now = Instant::now();
        let mut plan = plan(64, 0);
        plan.know(1, PartSet::all(64), now);
        plan.know(2, some(&[(0, 20)], 64), now);
        assert_eq!(plan.idle(now), [peer(2), peer(1)]);
        assert_eq!(plan.next(peer(1), now).unwrap().1, 20..36);
        assert_eq!(plan.next(peer(2), now).unwrap().1, 0..16);
        assert_eq!(plan.next(peer(1), now).unwrap().1, 36..52);
        assert_eq!(plan.next(peer(1), now).unwrap().1, 52..64);
        // Now there is nothing else to do.
        assert_eq!(plan.next(peer(1), now).unwrap().1, 16..20);
        assert_eq!(plan.next(peer(1), now), None);
    }

    #[test]
    fn everybody_goes_for_something_else() {
        // Three people want the same from one who is slow, and tell each other what they have.
        const SIZE: u64 = 60;
        let start = Instant::now();
        let sender = peer(9);
        let begin = |own: u64| Plan::new(PartSet::none(SIZE), PART, own * SIZE / 3, own + 5);
        let mut plans: Vec<Plan> = (0..3).map(begin).collect();
        for plan in &mut plans {
            plan.hear(sender, PartSet::all(SIZE), start);
        }
        let mut sent = 0;
        for round in 1..50 {
            let now = start + Duration::from_millis(600) * round;
            for plan in &mut plans {
                let mut rows = Vec::new();
                while plan.has_time(sender, now) {
                    let Some(next) = plan.untouched(sender).and_then(|_| plan.next(sender, now))
                    else {
                        break;
                    };
                    rows.push(next);
                }
                for (row, parts) in rows {
                    for part in parts {
                        sent += u64::from(plan.arrived(part, sender));
                    }
                    plan.ended(row, false, now + Duration::from_millis(600));
                }
            }
            for one in 0..3 {
                for other in (0..3).filter(|other| *other != one) {
                    let has = plans[other].have.clone();
                    let other = peer(other as u8);
                    plans[one].know(other.as_bytes()[0], has, now);
                    while let Some((row, parts)) = plans[one].next(other, now) {
                        for part in parts {
                            plans[one].arrived(part, other);
                        }
                        plans[one].ended(row, false, now);
                    }
                }
            }
        }
        assert!(plans.iter().all(Plan::is_complete));
        assert!(sent < SIZE * 5 / 4, "{sent} parts were sent");
    }

    #[test]
    fn whoever_is_done_helps_the_others() {
        let start = Instant::now();
        let mut plan = plan(16, 0);
        plan.know(1, PartSet::all(16), start);
        plan.know(2, PartSet::all(16), start);
        let (slow, parts) = plan.next(peer(1), start).unwrap();
        assert_eq!(parts, 0..16);
        assert_eq!(plan.next(peer(2), start), None);
        for part in 0..4 {
            plan.arrived(part, peer(1));
        }
        let later = start + PATIENCE;
        let (help, parts) = plan.next(peer(2), later).unwrap();
        assert_eq!(parts, 10..16);
        // Once is enough.
        assert_eq!(plan.next(peer(2), later), None);
        assert_eq!(plan.ended(slow, true, later), 1);
        assert_eq!(plan.next(peer(2), later).unwrap().1, 4..10);
        assert_eq!(plan.ended(help, false, later), 0);
        assert_eq!(plan.next(peer(2), later).unwrap().1, 10..16);
    }

    #[test]
    fn whoever_fails_is_left_alone_for_longer_every_time() {
        let mut now = Instant::now();
        let mut plan = plan(16, 0);
        plan.know(1, PartSet::all(16), now);
        let mut last = Duration::ZERO;
        for failures in 1..4 {
            let (row, _) = plan.next(peer(1), now).unwrap();
            assert_eq!(plan.ended(row, true, now), failures);
            let start = now;
            while plan.idle(now).is_empty() {
                now += Duration::from_millis(50);
            }
            assert!(now - start > last * 2);
            last = now - start;
        }
        let (row, _) = plan.next(peer(1), now).unwrap();
        plan.arrived(0, peer(1));
        assert_eq!(plan.ended(row, true, now), 1);
    }

    #[test]
    fn whoever_is_slow_is_asked_for_less() {
        let mut now = Instant::now();
        let mut plan = plan(10_000, 0);
        plan.hear(peer(1), PartSet::all(10_000), now);
        // Asks as much as possible, and answers all of it after some time.
        let mut round = |millis| {
            let mut open = Vec::new();
            while plan.has_time(peer(1), now) {
                open.push(plan.next(peer(1), now).unwrap());
            }
            now += Duration::from_millis(millis);
            let mut sum = 0;
            for (row, parts) in open {
                sum += parts.end - parts.start;
                for part in parts {
                    assert!(plan.arrived(part, peer(1)));
                }
                plan.ended(row, false, now);
            }
            sum
        };
        let rounds = [20, 20, 100, 200, 500, 20, 20].map(&mut round);
        assert_eq!(rounds, [4, 8, 16, 32, 64, 64, 64]);
        let rounds = [5000, 2000, 1000, 1500, 2000, 4000, 4000].map(&mut round);
        assert_eq!(rounds, [64, 32, 16, 16, 8, 4, 2]);
    }

    #[test]
    fn whoever_helps_is_only_asked_for_what_they_have() {
        let start = Instant::now();
        let mut plan = plan(16, 0);
        plan.know(1, PartSet::all(16), start);
        assert_eq!(plan.next(peer(1), start).unwrap().1, 0..16);
        plan.know(2, some(&[(2, 1), (9, 3), (14, 1)], 16), start);
        let later = start + PATIENCE;
        assert_eq!(plan.next(peer(2), later).unwrap().1, 10..12);
    }

    #[test]
    fn whoever_watches_gets_first_what_they_look_at() {
        let now = Instant::now();
        let mut plan = plan(100, 40);
        plan.know(1, PartSet::all(100), now);
        // Something else is on its way already.
        let (other, parts) = plan.next(peer(1), now).unwrap();
        assert_eq!(parts, 40..56);
        plan.wish(vec![10..11, 11..20], false);
        assert_eq!(plan.call_off(), [other]);
        assert_eq!(plan.next(peer(1), now).unwrap().1, 10..11);
        assert_eq!(plan.next(peer(1), now).unwrap().1, 11..13);
        let (ahead, parts) = plan.next(peer(1), now).unwrap();
        assert_eq!(parts, 13..15);
        assert_eq!(plan.call_off(), Vec::<u64>::new());

        // They look somewhere else, and have a part of that already.
        plan.arrived(60, peer(1));
        plan.wish(vec![60..61, 61..62], false);
        let mut gone = plan.call_off();
        gone.sort_unstable();
        assert_eq!(gone.len(), 3);
        assert!(gone.contains(&ahead));
        assert_eq!(plan.next(peer(1), now).unwrap().1, 61..62);
        // After that, everything else goes on, because all of it is wanted.
        assert_eq!(plan.next(peer(1), now).unwrap().1, 56..60);
        plan.arrived(61, peer(1));
        assert_eq!(plan.call_off(), Vec::<u64>::new());
    }

    #[test]
    fn whoever_only_watches_gets_nothing_else() {
        let start = Instant::now();
        let mut plan = plan(100, 40);
        plan.know(1, PartSet::all(100), start);
        plan.know(2, some(&[(0, 7)], 100), start);
        plan.wish(vec![5..6, 6..9], true);
        assert_eq!(plan.next(peer(2), start).unwrap().1, 5..6);
        assert_eq!(plan.next(peer(1), start).unwrap().1, 6..8);
        assert_eq!(plan.next(peer(1), start).unwrap().1, 8..9);
        assert_eq!(plan.next(peer(1), start), None);
        // Whoever was asked for the first one takes too long.
        let later = start + HURRY;
        assert_eq!(plan.next(peer(1), later).unwrap().1, 5..6);
        assert_eq!(plan.next(peer(1), later), None);
        for part in 5..9 {
            plan.arrived(part, peer(1));
        }
        // Nobody needs the answers any more that have not come.
        assert_eq!(plan.call_off().len(), 4);
        assert!(!plan.is_waiting());
        assert_eq!(plan.asked.count(), 0);
        plan.wish(Vec::new(), true);
        assert_eq!(plan.next(peer(1), later), None);
    }

    proptest! {
        /// Whatever happens, everything arrives as long as somebody has it.
        #[test]
        fn nothing_is_forgotten(
            size in 1_u64..200,
            start in 0_u64..200,
            first_chance in any::<u64>(),
            part in 18_u32..25,
            steps in prop::collection::vec((0_u8..6, 0_u8..3, 0_u64..200, 0_u64..60), 0..80),
        ) {
            let mut now = Instant::now();
            let mut plan = Plan::new(PartSet::none(size), 1 << part, start, first_chance);
            let mut open: Vec<(u64, u8, Range<u64>)> = Vec::new();
            for (what, who, first, count) in steps {
                now += Duration::from_millis(700);
                match what {
                    0 => plan.hear(peer(who), some(&[(first, count)], size), now),
                    1 => {
                        plan.lose(peer(who));
                    }
                    2 | 3 => {
                        if let Some((row, parts)) = plan.next(peer(who), now) {
                            prop_assert!(parts.end <= size);
                            prop_assert!(!parts.is_empty());
                            open.push((row, who, parts));
                        }
                    }
                    _ if open.is_empty() => {}
                    _ => {
                        let index = first as usize % open.len();
                        let (row, who, mut parts) = open.swap_remove(index);
                        for part in parts.by_ref().take(count as usize) {
                            plan.arrived(part, peer(who));
                        }
                        plan.ended(row, what == 4, now);
                    }
                }
            }
            // The rest comes from somebody who has everything.
            for (row, ..) in open {
                plan.ended(row, false, now);
            }
            let last = peer(9);
            plan.hear(last, PartSet::all(size), now);
            while let Some((row, parts)) = plan.next(last, now) {
                for part in parts {
                    prop_assert!(!plan.have.contains(part));
                    plan.arrived(part, last);
                }
                plan.ended(row, false, now);
            }
            prop_assert!(plan.is_complete());
            prop_assert_eq!(plan.asked.count(), 0);
            prop_assert!(!plan.is_waiting());
        }
    }
}
