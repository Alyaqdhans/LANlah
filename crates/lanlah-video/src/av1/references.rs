//! Which older pictures the encoder keeps, and on which of them the next one builds.
//!
//! AV1 has room for eight. The last five go around. Another one stays for some seconds, for
//! whatever was only hidden for a while, for instance by a menu. Two more take turns, so that
//! there always is one that is not old, and not from this very moment either. When somebody has
//! missed something, the show goes on with one of those that are kept, instead of a picture
//! that builds on nothing.

use libaom_sys as aom;

use crate::codec::Base;
use crate::picture::Size;

/// Places for the last pictures.
const LATEST: usize = 5;
/// Places for those that are kept: two that take turns, and one for a longer time.
const TURNS: [usize; 2] = [5, 7];
const LONG: usize = 6;
/// Microseconds after which they are renewed.
const SOON: u64 = 400_000;
const LATE: u64 = 3_000_000;
/// The names under which a picture looks at others: the one before it, a good one from longer
/// ago, and one from a moment ago.
const LAST: usize = 0;
const GOLDEN: usize = 3;
const EARLIER: usize = 6;
/// How many pictures ago that moment is.
const MOMENT: usize = 4;
/// Names that only say which places are renewed. With others, the encoder would believe that
/// every picture is something special, and give it the wrong number of bits.
const RENEWED: [usize; 2] = [1, 2];

/// How many pictures are kept at most.
pub(crate) const KEPT: usize = 3;

/// Which older pictures the encoder keeps.
///
/// Every second picture can be a spare one. It takes no place, so nothing can build on it.
#[derive(Debug, Default)]
pub(super) struct References {
    /// When the picture in every place was taken, unless nothing may build on it any more.
    places: [Option<u64>; 8],
    /// How large they are, and how large the next one is.
    sizes: [Size; 8],
    size: Size,
    /// Pictures so far that were not spare, and whether the last one was.
    count: usize,
    was_spare: bool,
    /// When something was kept at last, and for a longer time, and whose turn it is next.
    kept: u64,
    long: u64,
    turn: usize,
}

/// How a picture has to be encoded.
#[derive(Clone, Copy, Debug)]
pub(super) struct Plan {
    /// Which places it looks at, and which ones it takes.
    pub(super) references: aom::aom_svc_ref_frame_config_t,
    /// What it builds on in the end.
    pub(super) base: Base,
    /// Whether nothing will build on it.
    pub(super) is_spare: bool,
}

impl References {
    /// For pictures of this size.
    pub(super) fn new(size: Size) -> Self {
        Self {
            size,
            ..Self::default()
        }
    }

    /// Goes on with pictures of another size, unless they have to begin anew for that.
    ///
    /// None of the others may be more than twice as large, not even one that is not used, or
    /// more than 16 times smaller. And everybody has to have all of them, because the format
    /// says "as large as that one".
    pub(super) fn resize(&mut self, size: Size) -> bool {
        let is_close = |other: u32, this: u32| 2 * this >= other && this <= 16 * other;
        let mut places = self.places.iter().zip(&self.sizes);
        let is_possible = places.all(|(picture, other)| {
            let is_right = is_close(other.width, size.width) && is_close(other.height, size.height);
            picture.is_some() && is_right
        });
        if is_possible {
            self.size = size;
        }
        is_possible
    }

    /// Everything that is kept, by when it was taken.
    pub(super) fn kept(&self) -> [Option<u64>; KEPT] {
        [TURNS[0], TURNS[1], LONG].map(|place| self.places[place])
    }

    /// Decides what a picture builds on and which places it takes. If the one that it should
    /// build on is gone, it builds on nothing. Every second one is spare if there should be any.
    pub(super) fn plan(&mut self, time: u64, wish: Base, has_spares: bool) -> Plan {
        let mut references = aom::aom_svc_ref_frame_config_t {
            reference: [0; 7],
            ref_idx: [0; 7],
            refresh: [0; 8],
        };
        // One that was just taken is at several places, and these are the ones where it stays.
        let mut places = [LONG, TURNS[0], TURNS[1]].into_iter();
        let mut kept = |time| {
            let is_it = |place: &usize| {
                self.places[*place] == Some(time) && self.sizes[*place] == self.size
            };
            places.find(is_it)
        };
        let base = match wish {
            Base::Kept(time) => kept(time).map(|place| (wish, place)),
            Base::Last if self.count > 0 => Some((wish, (self.count - 1) % LATEST)),
            Base::Last | Base::Nothing => None,
        };
        let Some((base, place)) = base else {
            // It takes all places.
            *self = Self {
                places: [Some(time); 8],
                sizes: [self.size; 8],
                size: self.size,
                count: 1,
                was_spare: false,
                kept: time,
                long: time,
                turn: 0,
            };
            return Plan {
                references,
                base: Base::Nothing,
                is_spare: false,
            };
        };
        let is_spare = has_spares && base == Base::Last && !self.was_spare;
        self.was_spare = is_spare;
        // Names that are not used must not belong to a place that is renewed.
        references.ref_idx = [place as i32; 7];
        let mut look = |name: usize, place: usize| {
            references.ref_idx[name] = place as i32;
            references.reference[name] = 1;
        };
        if let Base::Kept(since) = base {
            look(GOLDEN, place);
            // Nobody knows who has seen the others.
            for picture in &mut self.places {
                *picture = picture.filter(|picture| *picture == since);
            }
            // It stays as long as possible, because this picture may get lost as well.
            (self.kept, self.long) = (time, time);
            self.turn = usize::from(place == TURNS[0]);
        } else {
            look(LAST, place);
            if self.places[LONG].is_some() {
                look(GOLDEN, LONG);
            }
            let earlier = (self.count + LATEST - MOMENT) % LATEST;
            if self.count > MOMENT && self.places[earlier].is_some() {
                look(EARLIER, earlier);
            }
        }
        if is_spare {
            return Plan {
                references,
                base,
                is_spare,
            };
        }
        let has_long = self.places[LONG].is_some();
        let mut take = |name: usize, place: usize| {
            references.ref_idx[name] = place as i32;
            references.refresh[place] = 1;
            self.places[place] = Some(time);
            self.sizes[place] = self.size;
        };
        take(RENEWED[0], self.count % LATEST);
        if base == Base::Last {
            if time.saturating_sub(self.kept) >= SOON {
                take(RENEWED[1], TURNS[self.turn]);
                self.turn = 1 - self.turn;
                self.kept = time;
            }
            if !has_long || time.saturating_sub(self.long) >= LATE {
                take(GOLDEN, LONG);
                self.long = time;
            }
        }
        self.count += 1;
        Plan {
            references,
            base,
            is_spare,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const STEP: u64 = 16_667;

    /// The places a plan looks at.
    fn looks(plan: &Plan) -> Vec<usize> {
        let names = 0..7;
        let used = names.filter(|name| plan.references.reference[*name] == 1);
        used.map(|name| plan.references.ref_idx[name] as usize)
            .collect()
    }

    #[test]
    fn everybody_can_follow() {
        let mut references = References::default();
        assert_eq!(references.plan(0, Base::Last, false).base, Base::Nothing);
        // What a viewer has who has seen everything.
        let mut seen = [Some(0); 8];
        for number in 1..2000 {
            let time = number * STEP;
            let plan = references.plan(time, Base::Last, false);
            assert_eq!(plan.base, Base::Last);
            assert_eq!(seen[looks(&plan)[0]], Some(time - STEP));
            // The encoder treats a picture in another way if one of these names is renewed.
            for name in [LAST, 4, 5, EARLIER] {
                let place = plan.references.ref_idx[name] as usize;
                assert_eq!(plan.references.refresh[place], 0);
            }
            for (place, picture) in seen.iter_mut().enumerate() {
                if plan.references.refresh[place] == 1 {
                    // The encoder only hears about places that have a name.
                    assert!(plan.references.ref_idx.contains(&(place as i32)));
                    *picture = Some(time);
                }
            }
            assert_eq!(seen, references.places);
            // There always is one that is not from this moment, and none is very old.
            let ages = references.kept().map(|kept| time - kept.unwrap());
            assert!(ages.iter().all(|age| *age <= LATE + STEP), "{ages:?}");
            let is_good = |age: &u64| (SOON / 2..=2 * SOON + STEP).contains(age);
            assert!(time < 2 * SOON || ages.iter().any(is_good), "{ages:?}");
        }
    }

    #[test]
    fn whoever_has_missed_something_can_go_on() {
        let mut references = References::default();
        for number in 0..100 {
            references.plan(number * STEP, Base::Last, false);
        }
        let kept = references.kept().into_iter().flatten().max().unwrap();
        let time = 100 * STEP;
        let plan = references.plan(time, Base::Kept(kept), false);
        assert_eq!((plan.base, looks(&plan).len()), (Base::Kept(kept), 1));
        // From then on, nothing builds on what may be missing.
        let mut known = vec![kept, time];
        for number in 101..200 {
            let time = number * STEP;
            let before = references.places;
            let plan = references.plan(time, Base::Last, false);
            for place in looks(&plan) {
                assert!(before[place].is_some_and(|picture| known.contains(&picture)));
            }
            known.push(time);
            // The picture that repairs it may get lost as well.
            let is_kept = references.kept().contains(&Some(kept));
            assert!(is_kept || number > 100 + 2 * SOON / STEP, "{number}");
        }
        // What is gone cannot be used.
        let gone = references.plan(200 * STEP, Base::Kept(kept), false);
        assert_eq!(gone.base, Base::Nothing);
    }

    #[test]
    fn anybody_can_do_without_spare_pictures() {
        let mut references = References::default();
        references.plan(0, Base::Last, true);
        let mut last = 0;
        for number in 1..500 {
            let time = number * STEP;
            let before = references.places;
            let plan = references.plan(time, Base::Last, true);
            assert_eq!(plan.is_spare, number % 2 == 1, "{number}");
            assert_eq!(before[looks(&plan)[0]], Some(last), "{number}");
            if plan.is_spare {
                assert_eq!(plan.references.refresh, [0; 8]);
                assert_eq!(references.places, before);
            } else {
                last = time;
            }
        }
        // Whatever repairs something is never spare.
        let kept = references.kept().into_iter().flatten().max().unwrap();
        for time in [600, 601, 602] {
            let plan = references.plan(time * STEP, Base::Kept(kept), true);
            assert!(!plan.is_spare && plan.base == Base::Kept(kept));
        }
    }

    #[test]
    fn pictures_can_change_their_size() {
        let large = Size::new(1920, 1080);
        let mut references = References::new(large);
        let mut number = 0;
        let mut go_on = |references: &mut References, count, wish| {
            for _ in 0..count {
                references.plan(number * STEP, wish, false);
                number += 1;
            }
        };
        go_on(&mut references, 10, Base::Last);
        assert!(!references.resize(Size::new(480, 270)));
        assert!(references.resize(Size::new(960, 540)));
        go_on(&mut references, 1, Base::Last);
        // Some of the others are too large until they have been replaced.
        assert!(!references.resize(Size::new(480, 270)));
        go_on(&mut references, 200, Base::Last);
        assert!(references.resize(Size::new(480, 270)));
        go_on(&mut references, 100, Base::Last);
        // Whoever has missed something does not have all of them.
        let kept = references.kept().into_iter().flatten().max().unwrap();
        go_on(&mut references, 1, Base::Kept(kept));
        assert!(!references.resize(large));
        go_on(&mut references, 100, Base::Last);
        assert!(references.resize(large));
    }
}
