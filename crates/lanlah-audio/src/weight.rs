//! How heavy a sound is on a connection.

use std::time::Duration;

/// How heavy a sound is on a connection. Whoever has a weak one gets a lighter sound.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Weight {
    /// As good as the user wants it.
    #[default]
    Full,
    /// Nearly as good, with less than half of the bits.
    Light,
    /// As little as possible that everybody still understands without an effort.
    Least,
}

impl Weight {
    /// All of them, the heaviest first.
    pub const ALL: [Self; 3] = [Self::Full, Self::Light, Self::Least];

    /// What the packets of a voice look like that has this shape when it is as good as the
    /// user wants it.
    #[must_use]
    pub fn voice(self, full: Shape) -> Shape {
        match self {
            Self::Full => full,
            Self::Light => full.within(24_000, 40),
            Self::Least => full.within(12_000, 60),
        }
    }

    /// The same for the sound of a show.
    #[must_use]
    pub fn show(self, full: Shape) -> Shape {
        match self {
            Self::Full => full,
            Self::Light => full.within(48_000, 40),
            Self::Least => full.within(24_000, 60),
        }
    }
}

/// What the packets of a sound look like.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Shape {
    /// Bits per second.
    pub bitrate: u32,
    /// Length of a packet: 10, 20, 40 or 60 milliseconds. Every packet needs an address and
    /// more, so there is less to carry when there are fewer of them.
    pub packet: Duration,
}

impl Shape {
    /// The same with so many bits per second at most, and packets of so many milliseconds at
    /// least.
    fn within(self, bitrate: u32, milliseconds: u64) -> Self {
        Self {
            bitrate: self.bitrate.min(bitrate),
            packet: self.packet.max(Duration::from_millis(milliseconds)),
        }
    }
}

/// Some weights.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Weights(u8);

impl Weights {
    /// Whether a weight is among them.
    #[must_use]
    pub const fn has(self, weight: Weight) -> bool {
        self.0 & (1 << weight as u8) != 0
    }

    pub(crate) const fn to_bits(self) -> u8 {
        self.0
    }

    pub(crate) const fn from_bits(bits: u8) -> Self {
        Self(bits)
    }
}

impl From<Weight> for Weights {
    fn from(weight: Weight) -> Self {
        Self(1 << weight as u8)
    }
}

impl FromIterator<Weight> for Weights {
    fn from_iter<T: IntoIterator<Item = Weight>>(iter: T) -> Self {
        let weights = iter.into_iter().map(Self::from);
        weights.fold(Self::default(), |all, one| Self(all.0 | one.0))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lighter_sounds_never_need_more() {
        for (bitrate, milliseconds) in [(64_000, 20), (16_000, 60), (128_000, 10), (8000, 40)] {
            let full = Shape {
                bitrate,
                packet: Duration::from_millis(milliseconds),
            };
            for shapes in [
                Weight::ALL.map(|weight| weight.voice(full)),
                Weight::ALL.map(|weight| weight.show(full)),
            ] {
                assert_eq!(shapes[0], full);
                assert!(shapes.is_sorted_by(|a, b| a.bitrate >= b.bitrate));
                assert!(shapes.is_sorted_by(|a, b| a.packet <= b.packet));
            }
        }
    }

    #[test]
    fn sets_know_what_is_in_them() {
        let some: Weights = [Weight::Least, Weight::Full].into_iter().collect();
        assert_eq!(
            Weight::ALL.map(|weight| some.has(weight)),
            [true, false, true]
        );
        assert_eq!(Weights::from_bits(some.to_bits()), some);
        assert!(!Weights::default().has(Weight::Full));
    }
}
