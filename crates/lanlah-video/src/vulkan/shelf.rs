//! Which older pictures stay on the adapter, and on which of them the next one builds.
//!
//! Usually that is the last one. Others stay for a while, for somebody who has missed something:
//! two that take turns, so that there always is one that is neither old nor from this very moment,
//! and one for some seconds. The encoder of the processor does the same, see
//! [`crate::av1::References`].

use crate::codec::{Base, KEPT};

/// Which of the kept ones take turns, and which one stays longer.
const TURNS: [usize; 2] = [0, 1];
const LONG: usize = 2;
/// Microseconds after which they are renewed.
const SOON: u64 = 400_000;
const LATE: u64 = 3_000_000;

/// A picture that the adapter still has.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct Known {
    /// When it was taken.
    time: u64,
    /// Its number since the last one that builds on nothing.
    pub(super) order: i32,
}

/// A picture that everybody has to keep.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct Kept {
    pub(super) place: usize,
    pub(super) order: i32,
}

/// How a picture has to be encoded.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct Plan {
    pub(super) base: Base,
    /// Whether nothing will build on it. Then it takes no place.
    pub(super) is_spare: bool,
    /// Its number since the last one that builds on nothing, how many of those before it others
    /// could build on, and how many times everything began anew.
    pub(super) order: i32,
    pub(super) number: u32,
    pub(super) start: u16,
    /// The place it takes, and that of the one that it builds on.
    pub(super) to: Option<usize>,
    pub(super) from: Option<usize>,
    /// All older pictures that have to be kept, the newest one first.
    pub(super) keeps: Vec<Kept>,
}

impl Plan {
    /// One that builds on nothing, and that nobody will ever see.
    pub(super) const fn secret() -> Self {
        Self {
            base: Base::Nothing,
            is_spare: false,
            order: 0,
            number: 0,
            start: 0,
            to: Some(0),
            from: None,
            keeps: Vec::new(),
        }
    }
}

/// The pictures on an adapter.
#[derive(Clone, Debug)]
pub(super) struct Shelf {
    places: Vec<Option<Known>>,
    /// Where the last one is that was not spare.
    last: Option<usize>,
    /// Where those are that stay longer. There are only as many as there is room for.
    kept: [Option<usize>; KEPT],
    room: usize,
    /// The number of the next picture, how many of those before it others could build on, and how
    /// many times everything began anew.
    order: i32,
    number: u32,
    start: u16,
    was_spare: bool,
    /// When something was kept at last, and for a longer time, and whose turn it is next.
    soon: u64,
    long: u64,
    turn: usize,
}

impl Shelf {
    /// One with room for so many pictures, at least two.
    pub(super) fn new(places: usize) -> Self {
        Self {
            places: vec![None; places],
            last: None,
            kept: [None; KEPT],
            // The last one and the next one need a place as well.
            room: places.saturating_sub(2).min(KEPT),
            order: 0,
            number: 0,
            start: 0,
            was_spare: false,
            soon: 0,
            long: 0,
            turn: 0,
        }
    }

    /// How many pictures a viewer has to keep at most, and how many places are needed for that.
    pub(super) const fn needed() -> usize {
        KEPT + 2
    }

    pub(super) fn known(&self, place: usize) -> Option<Known> {
        self.places.get(place).copied().flatten()
    }

    /// When everything was taken that stays.
    pub(super) fn kept(&self) -> [Option<u64>; KEPT] {
        self.kept
            .map(|place| self.known(place?).map(|known| known.time))
    }

    /// A place that nobody needs any more.
    fn free(&self) -> usize {
        let is_free =
            |place: &usize| Some(*place) != self.last && !self.kept.contains(&Some(*place));
        let mut places = 0..self.places.len();
        // There always is one, because no more are kept than there is room for.
        places.find(is_free).unwrap_or(0)
    }

    /// Forgets everything that nobody needs any more.
    fn tidy(&mut self) {
        for place in 0..self.places.len() {
            if Some(place) != self.last && !self.kept.contains(&Some(place)) {
                self.places[place] = None;
            }
        }
    }

    /// Decides what a picture builds on that was taken at this time. If that is gone, it builds on
    /// nothing. Every second one is spare if there should be any.
    pub(super) fn plan(&mut self, time: u64, wish: Base, has_spares: bool) -> Plan {
        let from = match wish {
            Base::Nothing => None,
            Base::Last => self.last,
            Base::Kept(since) => {
                let is_it = |place: &usize| self.known(*place).is_some_and(|k| k.time == since);
                self.kept.into_iter().flatten().find(is_it)
            }
        };
        let Some(from) = from else {
            return self.begin(time);
        };
        let order = self.order;
        self.order += 1;
        let is_spare = has_spares && wish == Base::Last && !self.was_spare;
        self.was_spare = is_spare;
        if let Base::Kept(_) = wish {
            // Nobody knows who has seen the others.
            self.last = Some(from);
            self.kept = self.kept.map(|place| place.filter(|place| *place == from));
            self.tidy();
        }
        let places = self.places.iter().enumerate();
        let mut keeps: Vec<_> = places
            .filter_map(|(place, known)| {
                let order = known.as_ref()?.order;
                Some(Kept { place, order })
            })
            .collect();
        keeps.sort_unstable_by_key(|kept| std::cmp::Reverse(kept.order));
        let mut plan = Plan {
            base: wish,
            is_spare,
            order,
            number: self.number,
            start: self.start,
            to: None,
            from: Some(from),
            keeps,
        };
        if is_spare {
            return plan;
        }
        self.number += 1;
        let to = self.free();
        plan.to = Some(to);
        self.places[to] = Some(Known { time, order });
        self.last = Some(to);
        if let Base::Kept(_) = wish {
            // What it builds on stays as long as possible, because this one may get lost as well.
            (self.soon, self.long) = (time, time);
            self.turn = usize::from(self.kept[TURNS[0]].is_some());
        } else {
            self.keep(to, time);
        }
        self.tidy();
        plan
    }

    /// Everything begins with this picture.
    fn begin(&mut self, time: u64) -> Plan {
        self.places.fill(None);
        self.places[0] = Some(Known { time, order: 0 });
        self.last = Some(0);
        self.kept = std::array::from_fn(|kept| (kept < self.room).then_some(0));
        (self.order, self.number) = (1, 1);
        self.start = self.start.wrapping_add(1);
        self.was_spare = false;
        (self.soon, self.long, self.turn) = (time, time, 0);
        Plan {
            base: Base::Nothing,
            is_spare: false,
            order: 0,
            number: 0,
            start: self.start,
            to: Some(0),
            from: None,
            keeps: Vec::new(),
        }
    }

    /// Lets the picture stay if one of the others is too old.
    fn keep(&mut self, place: usize, time: u64) {
        let turns = self.room.min(TURNS.len());
        if turns > 0 && time.saturating_sub(self.soon) >= SOON {
            let turn = self.turn % turns;
            self.kept[TURNS[turn]] = Some(place);
            self.turn = turn + 1;
            self.soon = time;
        }
        let is_missing = self.kept[LONG].is_none();
        if self.room > LONG && (is_missing || time.saturating_sub(self.long) >= LATE) {
            self.kept[LONG] = Some(place);
            self.long = time;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const STEP: u64 = 16_667;

    /// Somebody who keeps exactly what every picture says.
    #[derive(Default)]
    struct Viewer(Vec<i32>);

    impl Viewer {
        fn see(&mut self, plan: &Plan) {
            let mut used = plan.keeps.iter();
            let used = used.find(|kept| Some(kept.place) == plan.from).unwrap();
            assert!(self.0.contains(&used.order), "{plan:?} {:?}", self.0);
            self.0
                .retain(|known| plan.keeps.iter().any(|kept| kept.order == *known));
            if !plan.is_spare {
                self.0.push(plan.order);
            }
            assert!(plan.keeps.len() < Shelf::needed(), "{:?}", self.0);
        }
    }

    #[test]
    fn everybody_can_follow() {
        for places in [2, 3, 5, 16] {
            let mut shelf = Shelf::new(places);
            let mut viewer = Viewer::default();
            assert_eq!(shelf.plan(0, Base::Last, true).base, Base::Nothing);
            viewer.0.push(0);
            for number in 1..2000 {
                let time = number * STEP;
                let plan = shelf.plan(time, Base::Last, true);
                assert_eq!((plan.base, plan.is_spare), (Base::Last, number % 2 == 1));
                assert_eq!(plan.number, number.div_ceil(2) as u32);
                assert_ne!(plan.to, plan.from);
                viewer.see(&plan);
                let ages = shelf.kept().into_iter().flatten().map(|kept| time - kept);
                let ages: Vec<_> = ages.collect();
                assert_eq!(ages.len(), places.saturating_sub(2).min(KEPT));
                assert!(ages.iter().all(|age| *age <= LATE + 3 * STEP), "{ages:?}");
                let is_good = |age: &u64| (SOON / 2..=2 * SOON + 3 * STEP).contains(age);
                assert!(
                    places < 5 || time < 2 * SOON || ages.iter().any(is_good),
                    "{ages:?}"
                );
            }
        }
    }

    #[test]
    fn whoever_has_missed_something_can_go_on() {
        let mut shelf = Shelf::new(5);
        for number in 0..100 {
            shelf.plan(number * STEP, Base::Last, false);
        }
        let kept = shelf.kept().into_iter().flatten().max().unwrap();
        let place = shelf.kept.into_iter().flatten().find(|place| {
            let known = shelf.known(*place);
            known.is_some_and(|known| known.time == kept)
        });
        let known = shelf.known(place.unwrap()).unwrap();
        // They have nothing else.
        let mut viewer = Viewer(vec![known.order]);
        let plan = shelf.plan(100 * STEP, Base::Kept(kept), true);
        assert_eq!((plan.base, plan.is_spare), (Base::Kept(kept), false));
        assert_eq!(plan.keeps.len(), 1);
        viewer.see(&plan);
        for number in 101..200 {
            let plan = shelf.plan(number * STEP, Base::Last, false);
            viewer.see(&plan);
            // The picture that repairs it may get lost as well.
            let is_kept = shelf.kept().contains(&Some(kept));
            assert!(is_kept || number > 100 + 2 * SOON / STEP, "{number}");
        }
        // What is gone cannot be used.
        let gone = shelf.plan(200 * STEP, Base::Kept(kept), false);
        assert_eq!((gone.base, gone.order), (Base::Nothing, 0));
        assert_eq!(shelf.kept(), [Some(200 * STEP); KEPT]);
    }
}
