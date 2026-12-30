//! Reads the headers of H.264 and H.265 bit by bit.
//!
//! Whoever has sent them may have made them up, so every number has a limit, and nothing is there
//! before it was read.

use std::ops::RangeInclusive;

/// What is in a unit, up to so many bytes. After two zeros, a three only keeps the rest from
/// looking like a mark.
pub(super) fn content(unit: &[u8], most: usize) -> Vec<u8> {
    let mut content = Vec::with_capacity(unit.len().min(most));
    let mut zeros = 0;
    for byte in unit {
        if content.len() == most {
            break;
        }
        if zeros >= 2 && *byte == 3 {
            zeros = 0;
            continue;
        }
        zeros = if *byte == 0 { zeros + 1 } else { 0 };
        content.push(*byte);
    }
    content
}

/// Bits that are read one after the other. There is nothing any more after the end.
pub(super) struct Bits<'a> {
    data: &'a [u8],
    place: usize,
}

impl<'a> Bits<'a> {
    pub(super) const fn new(data: &'a [u8]) -> Self {
        Self { data, place: 0 }
    }

    /// How many were read.
    pub(super) const fn place(&self) -> usize {
        self.place
    }

    /// A yes or no.
    pub(super) fn bit(&mut self) -> Option<bool> {
        let byte = self.data.get(self.place / 8)?;
        let bit = byte >> (7 - self.place % 8) & 1;
        self.place += 1;
        Some(bit == 1)
    }

    /// The same as headers want to have it.
    pub(super) fn flag(&mut self) -> Option<u32> {
        self.bit().map(u32::from)
    }

    /// A number of so many bits, which are at most 32.
    pub(super) fn number(&mut self, bits: u32) -> Option<u32> {
        let mut number = 0;
        for _ in 0..bits {
            number = number << 1 | self.flag()?;
        }
        Some(number)
    }

    pub(super) fn skip(&mut self, bits: usize) -> Option<()> {
        self.place = self.place.checked_add(bits)?;
        (self.place <= self.data.len() * 8).then_some(())
    }

    /// A number that is as long as it has to be: so many zeros, and then as many bits.
    fn any(&mut self) -> Option<u32> {
        let mut zeros = 0;
        while !self.bit()? {
            zeros += 1;
            if zeros > 31 {
                return None;
            }
        }
        let rest = self.number(zeros)?;
        Some((1_u32 << zeros) - 1 + rest)
    }

    /// The same, if it is not larger than that.
    pub(super) fn upto(&mut self, most: u32) -> Option<u32> {
        self.any().filter(|number| *number <= most)
    }

    /// The same for something that has to fit into a byte.
    pub(super) fn small(&mut self, most: u8) -> Option<u8> {
        self.upto(most.into())
            .and_then(|number| number.try_into().ok())
    }

    /// The same with a sign, if it is in there.
    pub(super) fn within(&mut self, range: RangeInclusive<i32>) -> Option<i32> {
        let number = i64::from(self.any()?);
        let number = if number % 2 == 1 {
            (number + 1) / 2
        } else {
            -(number / 2)
        };
        i32::try_from(number)
            .ok()
            .filter(|number| range.contains(number))
    }

    /// The same for a byte.
    pub(super) fn tiny(&mut self, range: RangeInclusive<i8>) -> Option<i8> {
        let (least, most) = (i32::from(*range.start()), i32::from(*range.end()));
        self.within(least..=most)
            .and_then(|number| number.try_into().ok())
    }

    /// Whether something comes before the end, which is a one and nothing but zeros after it.
    pub(super) fn has_more(&self) -> bool {
        let last = self.data.iter().rposition(|byte| *byte != 0);
        last.is_some_and(|last| {
            let end = last * 8 + 7 - self.data[last].trailing_zeros() as usize;
            self.place < end
        })
    }
}

/// Writes headers, so that tests can read them.
#[cfg(test)]
#[derive(Clone, Default)]
pub(super) struct Pen(Vec<bool>);

#[cfg(test)]
impl Pen {
    /// A number of so many bits.
    pub(super) fn number(mut self, bits: u32, number: u32) -> Self {
        self.0
            .extend((0..bits).rev().map(|bit| number >> bit & 1 == 1));
        self
    }

    pub(super) fn flags<const N: usize>(self, flags: [u32; N]) -> Self {
        flags
            .into_iter()
            .fold(self, |pen, flag| pen.number(1, flag))
    }

    /// Numbers that are as long as they have to be.
    pub(super) fn any<const N: usize>(self, numbers: [u32; N]) -> Self {
        numbers.into_iter().fold(self, |pen, number| {
            let bits = (number + 1).bit_width();
            pen.number(2 * bits - 1, number + 1)
        })
    }

    /// The unit that begins with these bytes, with its end and without anything that looks like a
    /// mark.
    pub(super) fn unit(self, head: &[u8]) -> Vec<u8> {
        let mut bits = self.0;
        bits.push(true);
        bits.resize(bits.len().next_multiple_of(8), false);
        let (bytes, _) = bits.as_chunks::<8>();
        let bytes = bytes.iter().map(|bits| {
            bits.iter()
                .fold(0_u8, |byte, bit| byte << 1 | u8::from(*bit))
        });
        let mut unit = head.to_vec();
        for byte in bytes {
            if byte <= 3 && unit.ends_with(&[0, 0]) {
                unit.push(3);
            }
            unit.push(byte);
        }
        unit
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn numbers_are_as_long_as_they_have_to_be() {
        // 1, 010, 011, 00100, 00111, and then the end.
        let data = [0b1010_0110, 0b0100_0011, 0b1100_0000];
        let mut bits = Bits::new(&data);
        let numbers: Vec<_> = std::iter::from_fn(|| bits.has_more().then(|| bits.upto(9)))
            .flatten()
            .collect();
        assert_eq!(numbers, [0, 1, 2, 3, 6]);
        let mut bits = Bits::new(&data);
        let signed: Vec<_> = (0..5).map(|_| bits.within(-9..=9).unwrap()).collect();
        assert_eq!(signed, [0, 1, -1, 2, -3]);
        // What is too large is not there.
        let mut bits = Bits::new(&data);
        assert_eq!((bits.upto(0), bits.upto(0)), (Some(0), None));
    }

    #[test]
    fn whatever_is_written_can_be_read() {
        let pen = Pen::default()
            .number(5, 19)
            .any([0, 7, 1000])
            .flags([1, 0])
            .number(32, 1);
        let unit = pen.unit(&[0x67]);
        let data = content(&unit[1..], 99);
        let mut bits = Bits::new(&data);
        assert_eq!(bits.number(5), Some(19));
        assert_eq!(
            [(); 3].map(|()| bits.upto(1000)),
            [Some(0), Some(7), Some(1000)]
        );
        assert_eq!((bits.bit(), bits.bit()), (Some(true), Some(false)));
        assert_eq!((bits.number(32), bits.has_more()), (Some(1), false));
    }

    #[test]
    fn nothing_comes_after_the_end() {
        for data in [&[][..], &[0], &[0; 9], &[0, 0, 0, 0, 1]] {
            let mut bits = Bits::new(data);
            assert_eq!(bits.upto(u32::MAX), None, "{data:?}");
        }
        let mut bits = Bits::new(&[0xff]);
        assert_eq!(bits.number(8), Some(255));
        assert_eq!(
            (bits.bit(), bits.number(1), bits.skip(1)),
            (None, None, None)
        );
        assert!(!bits.has_more() && !Bits::new(&[0x80]).has_more());
        // The largest number there is.
        let data = [0, 0, 0, 1, 0xff, 0xff, 0xff, 0xff];
        assert_eq!(Bits::new(&data).upto(u32::MAX), Some(u32::MAX - 1));
        assert_eq!(
            Bits::new(&data).within(i32::MIN..=i32::MAX),
            Some(-i32::MAX)
        );
    }

    #[test]
    fn nothing_in_a_unit_looks_like_a_mark() {
        let unit = [7, 0, 0, 3, 1, 0, 0, 3, 0, 0, 3, 3, 0, 3];
        assert_eq!(content(&unit, 99), [7, 0, 0, 1, 0, 0, 0, 0, 3, 0, 3]);
        assert_eq!(content(&unit, 4), [7, 0, 0, 1]);
    }
}
