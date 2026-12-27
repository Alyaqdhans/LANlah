//! Where pictures are put together that arrive in pieces.

use std::collections::{BTreeMap, BTreeSet};
use std::time::{Duration, Instant};

use bytes::Bytes;
use lanlah_wire::piece::{Puzzle, Slip};
use lanlah_wire::show::Caption;

/// What is so many pictures older than the newest one is of no use any more.
const OLD: u32 = 240;
/// A piece is lost when so many later pictures are complete, and at least so much time has
/// passed. Until then it is only late.
const LATER: usize = 8;
const LATE: Duration = Duration::from_millis(50);
/// Bytes of pictures that are not complete.
const WEIGHT: usize = 64 * 1024 * 1024;

/// A picture that is not complete.
struct Open {
    puzzle: Puzzle,
    since: Instant,
    /// Whether nothing builds on it.
    is_spare: bool,
    /// Whether somebody was asked for what is missing.
    is_asked: bool,
}

/// Where pictures are put together that arrive in pieces.
#[derive(Default)]
pub(super) struct Table {
    /// Those that are not complete, by their number.
    open: BTreeMap<u32, Open>,
    /// Those that are.
    done: BTreeSet<u32>,
    /// Everything before this one is of no use.
    first: u32,
}

impl Table {
    /// Takes a piece. Returns the picture as soon as there is enough of it.
    pub(super) fn take(&mut self, now: Instant, slip: &Slip, content: Bytes) -> Option<Bytes> {
        let caption = slip.cutting.caption;
        let number = caption.number;
        if number < self.first || self.done.contains(&number) {
            return None;
        }
        let open = self.open.entry(number).or_insert_with(|| Open {
            puzzle: Puzzle::new(slip.cutting),
            since: now,
            is_spare: caption.is_spare,
            is_asked: false,
        });
        open.puzzle.add(slip, content);
        if !open.puzzle.is_complete() {
            self.tidy();
            return None;
        }
        let picture = open.puzzle.solve();
        self.note(&caption);
        picture
    }

    /// A picture is complete.
    pub(super) fn note(&mut self, caption: &Caption) {
        let number = caption.number;
        self.open.remove(&number);
        self.done.insert(number);
        // Nobody needs what is between this one and the one on which it builds. That was a spare
        // one, or whoever has missed something goes on from here.
        let between = caption.base.map_or(0, |base| base.saturating_add(1))..number;
        if caption.base.is_none() || between.len() > 1 {
            self.first = self.first.max(number);
        } else {
            for number in between {
                self.open.remove(&number);
                self.done.insert(number);
            }
        }
        self.tidy();
    }

    /// Forgets what is of no use any more.
    fn tidy(&mut self) {
        let newest = self.open.keys().last().max(self.done.last());
        let oldest = newest.map_or(0, |newest| newest.saturating_sub(OLD));
        self.first = self.first.max(oldest);
        let is_over = |number: &u32| *number < self.first;
        while self.done.first().is_some_and(is_over) {
            self.done.pop_first();
        }
        let weigh = |open: &BTreeMap<u32, Open>| -> usize {
            let puzzles = open.values().map(|open| open.puzzle.weight());
            puzzles.sum()
        };
        while let Some((number, _)) = self.open.first_key_value()
            && (is_over(number) || weigh(&self.open) > WEIGHT)
        {
            self.open.pop_first();
        }
    }

    /// The pieces of a picture that must be lost, if nobody was asked for them yet.
    pub(super) fn missing(&mut self, now: Instant) -> Option<(u32, u32)> {
        let done = &self.done;
        let lost = self.open.iter_mut().find(|(number, open)| {
            let later = done.range(**number..).count();
            let passed = now.saturating_duration_since(open.since);
            !open.is_asked && !open.is_spare && later >= LATER && passed >= LATE
        });
        lost.map(|(number, open)| {
            open.is_asked = true;
            (*number, open.puzzle.missing())
        })
    }
}

#[cfg(test)]
mod tests {
    use lanlah_wire::id::Stub;
    use lanlah_wire::piece::Cut;
    use lanlah_wire::show::Codec;

    use super::*;

    fn cut(number: u32, is_start: bool) -> Cut {
        let base = number.checked_sub(1).filter(|_| !is_start);
        cut_on(number, base, false)
    }

    /// A picture that builds on another one, and on which nothing builds if it `is_spare`.
    fn cut_on(number: u32, base: Option<u32>, is_spare: bool) -> Cut {
        let caption = Caption {
            show: 1,
            number,
            layer: 0,
            base,
            is_kept: false,
            is_spare,
            time: u64::from(number) * 16_000,
            width: 640,
            height: 360,
            codec: Codec::Av1,
        };
        let picture = Bytes::from(vec![number as u8; 100]);
        Cut::new(Stub::from_bytes([1; 8]), caption, picture, [30, 30, 40]).unwrap()
    }

    /// Puts pieces of a picture on the table. Returns whether it is complete.
    fn put(table: &mut Table, now: Instant, cut: &Cut, places: &[usize]) -> bool {
        let pictures = places.iter().filter_map(|place| {
            let (slip, content) = cut.piece(*place).unwrap();
            table.take(now, &slip, content)
        });
        let pictures: Vec<_> = pictures.collect();
        assert!(pictures.len() < 2, "a picture was finished twice");
        pictures.first().is_some_and(|picture| {
            assert_eq!(picture.len(), 100);
            true
        })
    }

    #[test]
    fn pictures_are_finished_once_and_in_any_order() {
        let now = Instant::now();
        let mut table = Table::default();
        let (one, two) = (cut(1, false), cut(2, false));
        assert!(!put(&mut table, now, &one, &[0, 2]));
        assert!(put(&mut table, now, &two, &[3, 1, 0, 2]));
        assert!(put(&mut table, now, &one, &[1, 3]));
        assert!(!put(&mut table, now, &one, &[0, 1, 2, 3]));
        // What comes before a start is of no use.
        assert!(!put(&mut table, now, &cut(4, false), &[0]));
        assert!(put(&mut table, now, &cut(5, true), &[0, 1, 2]));
        assert!(!put(&mut table, now, &cut(4, false), &[1, 2]));
        assert!(!put(&mut table, now, &cut(3, false), &[0, 1, 2]));
        // The same goes for what is very old.
        assert!(!put(&mut table, now, &cut(6, false), &[0]));
        assert!(put(&mut table, now, &cut(7 + OLD, false), &[0, 1, 2]));
        assert!(!put(&mut table, now, &cut(6, false), &[1, 2]));
        assert!(table.open.is_empty() && table.done.len() == 1);
    }

    #[test]
    fn nobody_waits_for_spare_pictures() {
        let now = Instant::now();
        let mut table = Table::default();
        assert!(put(&mut table, now, &cut(0, true), &[0, 1, 2]));
        // Every second one only arrives in part, or not at all. The others may still overtake
        // each other.
        let picture = |number: u32| cut_on(number, Some((number - 1) / 2 * 2), number % 2 == 1);
        assert!(!put(&mut table, now, &picture(2), &[0]));
        for number in [1, 3, 4, 6, 7, 8, 10, 12, 14, 16, 18, 20] {
            let has_all = number % 2 == 0;
            let places = if has_all { &[0, 1, 2][..] } else { &[1] };
            assert_eq!(put(&mut table, now, &picture(number), places), has_all);
        }
        // Only the one that others build on is missed.
        let later = now + LATE;
        assert_eq!(table.missing(later).map(|(number, _)| number), Some(2));
        assert_eq!(table.missing(later), None);
        assert!(!put(&mut table, now, &picture(7), &[0, 2]));
        assert!(put(&mut table, now, &picture(2), &[1, 2]));
        // Whoever has missed more goes on from an older one, and nothing in between is of use.
        assert!(!put(&mut table, now, &picture(22), &[0]));
        assert!(put(
            &mut table,
            now,
            &cut_on(30, Some(12), false),
            &[0, 1, 2]
        ));
        assert!(!put(&mut table, now, &picture(22), &[1, 2]));
    }

    #[test]
    fn what_is_lost_is_asked_for_once() {
        let start = Instant::now();
        let mut table = Table::default();
        assert!(!put(&mut table, start, &cut(1, false), &[0, 3]));
        let later = |millis| start + Duration::from_millis(millis);
        for number in 2..=8 {
            let now = later(u64::from(number) * 16);
            assert!(put(&mut table, now, &cut(number, false), &[0, 1, 2]));
            assert_eq!(table.missing(now), None);
        }
        table.note(&cut(9, false).cutting().caption);
        // Many pictures at once do not mean that something is lost.
        assert_eq!(table.missing(later(10)), None);
        assert_eq!(table.missing(later(150)), Some((1, 0b0110)));
        assert_eq!(table.missing(later(500)), None);
        assert!(put(&mut table, later(600), &cut(1, false), &[2]));
    }
}
