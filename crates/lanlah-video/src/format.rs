//! The formats that moving pictures can have.

/// A format for moving pictures, from the newest to the oldest. The newer one is,
/// the fewer bits it needs for the same picture.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Format {
    /// Free for everybody. LANlah brings what is needed, so every client knows it.
    Av1,
    /// H.265, as far as the graphics adapter and the system know it.
    Hevc,
    /// The one that every graphics adapter knows.
    H264,
}

impl Format {
    /// All of them, from the newest to the oldest.
    pub const ALL: [Self; 3] = [Self::Av1, Self::Hevc, Self::H264];

    /// What people call it.
    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Self::Av1 => "AV1",
            Self::Hevc => "HEVC",
            Self::H264 => "H.264",
        }
    }
}

/// Some of the formats.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Formats(u8);

impl Formats {
    /// These and one more.
    #[must_use]
    pub const fn with(self, format: Format) -> Self {
        Self(self.0 | 1 << format as u8)
    }

    /// Whether a format is among them.
    #[must_use]
    pub const fn has(self, format: Format) -> bool {
        self.0 & 1 << format as u8 != 0
    }

    /// Those that are also among others.
    #[must_use]
    pub const fn shared(self, others: Self) -> Self {
        Self(self.0 & others.0)
    }

    pub(crate) const fn bits(self) -> u8 {
        self.0
    }

    pub(crate) const fn without(self, bits: u8) -> Self {
        Self(self.0 & !bits)
    }

    /// From the newest to the oldest.
    pub fn iter(self) -> impl Iterator<Item = Format> {
        Format::ALL
            .into_iter()
            .filter(move |format| self.has(*format))
    }
}

impl FromIterator<Format> for Formats {
    fn from_iter<I: IntoIterator<Item = Format>>(iter: I) -> Self {
        iter.into_iter().fold(Self::default(), Self::with)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_newest_comes_first() {
        let old: Formats = [Format::H264, Format::Hevc].into_iter().collect();
        let new = Formats::default().with(Format::Av1).with(Format::Hevc);
        assert_eq!(old.iter().next(), Some(Format::Hevc));
        assert_eq!(old.shared(new).iter().collect::<Vec<_>>(), [Format::Hevc]);
        assert!(!new.has(Format::H264));
        assert_eq!(Formats::default().iter().count(), 0);
    }
}
