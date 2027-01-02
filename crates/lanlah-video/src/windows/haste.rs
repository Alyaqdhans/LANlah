//! Decides how much a card does for every picture.
//!
//! The more it does, the better everything looks, and the longer it takes. What a card can do in
//! time is only known for those that were measured. All others begin with the same, and whenever
//! one cannot keep up, it does less for every picture from then on.

use std::sync::{Mutex, MutexGuard, PoisonError};

use windows::Win32::Foundation::LUID;

use crate::format::Format;
use crate::picture::Size;

/// The most haste there is, as in `chip.h`.
const MOST: i32 = 2;
/// Up to so many pixels per second, there is time for everything that makes pictures look better,
/// and for some of it. With everything, an RTX 2060 can do 550 million of them in HEVC and about 410
/// million in H.264. With some of it, it is 820 million, and with next to nothing 1460 million. But
/// it also has to be quick, and other cards are slower.
const LIMITS: [u64; 2] = [300_000_000, 550_000_000];

/// What a card has to do: pictures of a format, with so many pixels per second.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct Work {
    card: LUID,
    format: Format,
    pixels: u64,
}

/// What was too much for a card, and with which haste.
static TOO_MUCH: Mutex<Vec<(Work, i32)>> = Mutex::new(Vec::new());

fn too_much() -> MutexGuard<'static, Vec<(Work, i32)>> {
    TOO_MUCH.lock().unwrap_or_else(PoisonError::into_inner)
}

impl Work {
    pub(super) fn new(card: LUID, format: Format, size: Size, rate: u32) -> Self {
        Self {
            card,
            format,
            pixels: size.pixels() * u64::from(rate),
        }
    }

    /// How much haste it needs, as in `chip.h`.
    pub(super) fn haste(self) -> i32 {
        let usual = LIMITS.iter().filter(|limit| self.pixels > **limit).count() as i32;
        let known = too_much();
        let is_like_this = |work: &Work| {
            (work.card, work.format) == (self.card, self.format) && work.pixels <= self.pixels
        };
        let known = known.iter().filter(|(work, _)| is_like_this(work));
        known.fold(usual, |most, (_, haste)| most.max(haste + 1))
    }

    /// The card could not keep up with this haste. Returns whether there is any more.
    pub(super) fn is_too_much(self, haste: i32) -> bool {
        if haste >= MOST {
            return false;
        }
        let mut known = too_much();
        if !known.contains(&(self, haste)) {
            tracing::info!(format = self.format.name(), haste, "a card cannot keep up");
            known.push((self, haste));
        }
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn work(format: Format, lines: u32, rate: u32) -> Work {
        // No real card.
        let card = LUID {
            LowPart: 7,
            HighPart: -7,
        };
        Work::new(card, format, Size::new(lines * 16 / 9, lines), rate)
    }

    #[test]
    fn large_pictures_are_made_in_a_hurry() {
        let haste = |lines, rate| work(Format::Hevc, lines, rate).haste();
        assert_eq!(haste(1080, 60), 0);
        assert_eq!(haste(1080, 144), 0);
        assert_eq!(haste(1440, 60), 0);
        assert_eq!(haste(1440, 144), 1);
        assert_eq!(haste(2160, 60), 1);
        assert_eq!(haste(2160, 120), 2);
    }

    #[test]
    fn whoever_cannot_keep_up_does_less() {
        let haste = |lines, rate| work(Format::H264, lines, rate).haste();
        assert_eq!(haste(1080, 60), 0);
        assert!(work(Format::H264, 1080, 60).is_too_much(0));
        // It is the same with more, but not with less, and nobody knows about other formats.
        assert_eq!(
            [haste(1080, 60), haste(1440, 60), haste(720, 60)],
            [1, 1, 0]
        );
        assert_eq!(work(Format::Av1, 1080, 60).haste(), 0);
        assert!(work(Format::H264, 1440, 60).is_too_much(1));
        assert_eq!([haste(1080, 60), haste(1440, 60)], [1, 2]);
        // At some point, there is nothing left to leave out.
        assert!(!work(Format::H264, 1440, 60).is_too_much(2));
        assert_eq!(haste(1440, 60), 2);
    }
}
