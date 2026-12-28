//! Which parts of something are there.

use std::iter;
use std::ops::Range;

use lanlah_wire::file::Held;
use serde::{Deserialize, Serialize};

/// Bits of a word.
const BITS: u64 = u64::BITS as u64;

/// Some of the parts that something consists of, or some of the files in a folder.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PartSet {
    /// How many parts there are at all.
    size: u64,
    /// How many of them are in the set.
    count: u64,
    words: Vec<u64>,
}

impl PartSet {
    /// None of `size` parts.
    #[must_use]
    pub fn none(size: u64) -> Self {
        Self {
            size,
            count: 0,
            words: vec![0; size.div_ceil(BITS) as usize],
        }
    }

    /// All of `size` parts.
    #[must_use]
    pub fn all(size: u64) -> Self {
        let mut set = Self::none(size);
        set.insert_row(0, size);
        set
    }

    /// What somebody says they have of `size` parts. Whatever makes no sense is ignored.
    #[must_use]
    pub fn of(held: &Held, size: u64) -> Self {
        match held {
            Held::Nothing => Self::none(size),
            Held::Everything => Self::all(size),
            Held::Rows(rows) => {
                let mut set = Self::none(size);
                for (first, count) in rows {
                    set.insert_row(*first, *count);
                }
                set
            }
        }
    }

    /// The same for others. Of more than `most` rows only the longest ones are told.
    #[must_use]
    pub fn held(&self, most: usize) -> Held {
        if self.is_complete() {
            return Held::Everything;
        }
        let mut rows: Vec<_> = self.rows().collect();
        if rows.is_empty() {
            return Held::Nothing;
        }
        if rows.len() > most {
            rows.sort_unstable_by_key(|(_, count)| std::cmp::Reverse(*count));
            rows.truncate(most);
            rows.sort_unstable();
        }
        Held::Rows(rows)
    }

    /// How many parts there are at all.
    #[must_use]
    pub const fn size(&self) -> u64 {
        self.size
    }

    /// How many parts are in the set.
    #[must_use]
    pub const fn count(&self) -> u64 {
        self.count
    }

    /// Whether all parts are in the set.
    #[must_use]
    pub const fn is_complete(&self) -> bool {
        self.count == self.size
    }

    /// Whether a part is in the set.
    #[must_use]
    pub fn contains(&self, part: u64) -> bool {
        self.words
            .get((part / BITS) as usize)
            .is_some_and(|word| word >> (part % BITS) & 1 == 1)
    }

    /// Adds a part. Returns whether it was missing.
    pub fn insert(&mut self, part: u64) -> bool {
        self.change(part, true)
    }

    /// Removes a part. Returns whether it was there.
    pub fn remove(&mut self, part: u64) -> bool {
        self.change(part, false)
    }

    fn change(&mut self, part: u64, is_in: bool) -> bool {
        if part >= self.size || self.contains(part) == is_in {
            return false;
        }
        self.words[(part / BITS) as usize] ^= 1 << (part % BITS);
        if is_in {
            self.count += 1;
        } else {
            self.count -= 1;
        }
        true
    }

    /// The words that some parts in a row are in, each with the bits that are meant. Parts
    /// that do not exist are left out.
    fn masks(&self, first: u64, count: u64) -> impl Iterator<Item = (usize, u64)> + use<> {
        let end = first.saturating_add(count).min(self.size);
        let mut part = first;
        iter::from_fn(move || {
            let row = end.checked_sub(part).filter(|left| *left > 0)?;
            let row = row.min(BITS - part % BITS);
            let bits = (u64::MAX >> (BITS - row)) << (part % BITS);
            let word = (part / BITS) as usize;
            part += row;
            Some((word, bits))
        })
    }

    /// Adds parts that follow each other. Those that do not exist are left out.
    pub fn insert_row(&mut self, first: u64, count: u64) {
        for (word, bits) in self.masks(first, count) {
            let word = &mut self.words[word];
            self.count += u64::from((bits & !*word).count_ones());
            *word |= bits;
        }
    }

    /// Removes parts that follow each other.
    pub fn remove_row(&mut self, first: u64, count: u64) {
        for (word, bits) in self.masks(first, count) {
            let word = &mut self.words[word];
            self.count -= u64::from((bits & *word).count_ones());
            *word &= !bits;
        }
    }

    /// How many of some parts in a row are in the set.
    #[must_use]
    pub fn count_in(&self, row: Range<u64>) -> u64 {
        let masks = self.masks(row.start, row.end.saturating_sub(row.start));
        let counts = masks.map(|(word, bits)| u64::from((bits & self.words[word]).count_ones()));
        counts.sum()
    }

    /// The first part from `from` on that `accept` keeps. It is given 64 parts at a time:
    /// their position, and one bit for each of them that is set if the part is in the set.
    fn find(&self, from: u64, accept: impl Fn(usize, u64) -> u64) -> Option<u64> {
        let start = (from / BITS) as usize;
        let mut mask = u64::MAX << (from % BITS);
        for (index, word) in self.words.iter().enumerate().skip(start) {
            let bits = accept(index, *word) & mask;
            if bits != 0 {
                let part = index as u64 * BITS + u64::from(bits.trailing_zeros());
                return (part < self.size).then_some(part);
            }
            mask = u64::MAX;
        }
        None
    }

    /// The first part from `from` on that is in the set.
    #[must_use]
    pub fn next(&self, from: u64) -> Option<u64> {
        self.find(from, |_, word| word)
    }

    /// The first part from `from` on that is not in the set.
    #[must_use]
    pub fn next_missing(&self, from: u64) -> Option<u64> {
        self.find(from, |_, word| !word)
    }

    /// The first part from `from` on that is in this set and in none of the others.
    #[must_use]
    pub fn next_without(&self, from: u64, others: &[&Self]) -> Option<u64> {
        self.find(from, |index, word| {
            let words = others.iter().filter_map(|other| other.words.get(index));
            word & !words.fold(0, |all, word| all | word)
        })
    }

    /// Adds everything that is in another set.
    pub fn insert_all(&mut self, other: &Self) {
        let mut count = 0;
        for (word, other) in self.words.iter_mut().zip(&other.words) {
            *word |= other;
            count += u64::from(word.count_ones());
        }
        self.count = count;
    }

    /// Removes everything that is in another set.
    pub fn remove_all(&mut self, other: &Self) {
        let mut count = 0;
        for (word, other) in self.words.iter_mut().zip(&other.words) {
            *word &= !other;
            count += u64::from(word.count_ones());
        }
        for word in self.words.iter().skip(other.words.len()) {
            count += u64::from(word.count_ones());
        }
        self.count = count;
    }

    /// Parts that follow each other, as the first one and how many there are.
    pub fn rows(&self) -> impl Iterator<Item = (u64, u64)> {
        let mut from = 0;
        iter::from_fn(move || {
            let first = self.next(from)?;
            let end = self.next_missing(first).unwrap_or(self.size);
            from = end;
            Some((first, end - first))
        })
    }

    /// The same for the parts that are not in the set.
    pub fn gaps(&self) -> impl Iterator<Item = (u64, u64)> {
        let mut from = 0;
        iter::from_fn(move || {
            let first = self.next_missing(from)?;
            let end = self.next(first).unwrap_or(self.size);
            from = end;
            Some((first, end - first))
        })
    }
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeSet;

    use proptest::prelude::*;

    use super::*;

    #[test]
    fn whole_words_are_handled_as_well() {
        for size in [0, 1, 63, 64, 65, 200] {
            let all = PartSet::all(size);
            assert!(all.is_complete());
            assert_eq!(all.next_missing(0), None);
            assert_eq!(all.held(9), Held::Everything);
            assert_eq!(all.rows().count(), usize::from(size > 0));
            let none = PartSet::none(size);
            assert_eq!(none.next(0), None);
            assert_eq!(none.next_missing(0), (size > 0).then_some(0));
        }
    }

    #[test]
    fn nonsense_from_others_is_ignored() {
        let rows = vec![(5, 2), (6, 10), (90, 50), (100, 1), (u64::MAX, u64::MAX)];
        let set = PartSet::of(&Held::Rows(rows), 100);
        assert_eq!(set.rows().collect::<Vec<_>>(), [(5, 11), (90, 10)]);
        assert_eq!(set.count(), 21);
        assert!(!set.contains(u64::MAX));
    }

    #[test]
    fn only_the_longest_rows_are_told() {
        let rows = vec![(1, 1), (10, 5), (20, 1), (30, 9), (50, 2)];
        let set = PartSet::of(&Held::Rows(rows), 100);
        assert_eq!(set.held(3), Held::Rows(vec![(10, 5), (30, 9), (50, 2)]));
        assert_eq!(PartSet::none(7).held(3), Held::Nothing);
    }

    proptest! {
        #[test]
        fn it_behaves_like_a_set(
            size in 1_u64..300,
            changes in prop::collection::vec((0..3, 0_u64..300, 1_u64..90), 0..40),
            others in prop::collection::vec(0_u64..300, 0..60),
        ) {
            let mut set = PartSet::none(size);
            let mut model = BTreeSet::new();
            for (change, first, count) in changes {
                let row = first..first + count;
                match change {
                    0 => {
                        set.insert_row(first, count);
                        model.extend(row.clone().filter(|part| *part < size));
                    }
                    1 => {
                        set.remove_row(first, count);
                        model.retain(|part| !row.contains(part));
                    }
                    _ => prop_assert_eq!(set.remove(first), model.remove(&first)),
                }
                let own = model.iter().filter(|part| **part >= first).count() as u64;
                prop_assert_eq!(set.count_in(first..u64::MAX), own);
                prop_assert_eq!(set.count_in(row.clone()), model.range(row).count() as u64);
            }
            let mut other = PartSet::none(size);
            for part in others {
                other.insert(part);
            }
            prop_assert_eq!(set.count(), model.len() as u64);
            for part in 0..size + 5 {
                prop_assert_eq!(set.contains(part), model.contains(&part));
                prop_assert_eq!(set.next(part), model.range(part..).next().copied());
                let missing = (part..size).find(|part| !model.contains(part));
                prop_assert_eq!(set.next_missing(part), missing);
                let alone = model.range(part..).find(|part| !other.contains(**part));
                prop_assert_eq!(set.next_without(part, &[&other]), alone.copied());
            }
            let mut again = PartSet::of(&set.held(1000), size);
            prop_assert_eq!(&again, &set);
            let sum = set.rows().map(|(_, count)| count).sum::<u64>();
            prop_assert_eq!(sum, set.count());
            let mut rest = PartSet::all(size);
            set.rows().for_each(|(first, count)| rest.remove_row(first, count));
            prop_assert_eq!(set.gaps().collect::<Vec<_>>(), rest.rows().collect::<Vec<_>>());
            set.insert_all(&other);
            prop_assert_eq!(set.count(), (0..size).filter(|part| set.contains(*part)).count() as u64);
            prop_assert_eq!(set.next_without(0, &[&other, &again]), None);
            set.remove_all(&other);
            again.remove_all(&other);
            prop_assert_eq!(&set, &again);
            prop_assert_eq!(set.next_without(0, &[&other]), set.next(0));
        }
    }
}
