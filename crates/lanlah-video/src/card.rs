//! Which graphics adapter should encode what is shown.

use std::sync::{Mutex, PoisonError};

/// An adapter, by the numbers that every system knows it by.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Card {
    /// PCI vendor.
    pub vendor: u32,
    /// PCI device.
    pub device: u32,
}

static WISH: Mutex<Option<Card>> = Mutex::new(None);

/// Says which one the user would like to encode, from the next show on. Without a wish, the
/// strongest one does, unless the computer runs on its battery.
pub fn encode_on(card: Option<Card>) {
    *WISH.lock().unwrap_or_else(PoisonError::into_inner) = card;
}

/// What the user would like.
#[cfg_attr(
    target_os = "macos",
    expect(dead_code, reason = "the system decides there")
)]
pub(crate) fn wish() -> Option<Card> {
    *WISH.lock().unwrap_or_else(PoisonError::into_inner)
}

/// The card that Vulkan should take, if that is decided elsewhere.
static AIM: Mutex<Option<Card>> = Mutex::new(None);

#[cfg_attr(not(windows), allow(dead_code, reason = "Vulkan decides itself there"))]
pub(crate) fn aim(card: Card) {
    *AIM.lock().unwrap_or_else(PoisonError::into_inner) = Some(card);
}

/// The card that Vulkan should take first.
#[cfg_attr(target_os = "macos", allow(dead_code, reason = "there is no Vulkan"))]
pub(crate) fn aimed() -> Option<Card> {
    let aim = *AIM.lock().unwrap_or_else(PoisonError::into_inner);
    aim.or_else(wish)
}

/// The place of the adapter that encodes, among some of them with their own memory in bytes.
/// `home` is the one that has the pictures. Nothing means that it stays there.
#[cfg_attr(not(windows), allow(dead_code, reason = "others only have a wish"))]
pub(crate) fn pick(
    cards: &[(Card, u64)],
    home: Option<usize>,
    wish: Option<Card>,
    has_power: bool,
) -> Option<usize> {
    /// Nobody calls less than this a graphics card of its own.
    const OWN: u64 = 1 << 30;

    let wished = wish.and_then(|wish| cards.iter().position(|(card, _)| *card == wish));
    if wished.is_some() {
        return wished.filter(|place| Some(*place) != home);
    }
    let (place, (_, most)) = cards
        .iter()
        .enumerate()
        .max_by_key(|(_, (_, size))| *size)?;
    let here = home.and_then(|home| cards.get(home));
    let here = here.map_or(0, |(_, size)| *size);
    // One that is only a little stronger is not worth the way there.
    let is_worth_it = has_power && *most >= OWN && *most / 2 >= here;
    (is_worth_it && Some(place) != home).then_some(place)
}

#[cfg(test)]
mod tests {
    use super::*;

    const SMALL: Card = Card {
        vendor: 0x8086,
        device: 1,
    };
    const LARGE: Card = Card {
        vendor: 0x10de,
        device: 2,
    };
    const LAPTOP: [(Card, u64); 2] = [(SMALL, 128 << 20), (LARGE, 6 << 30)];

    #[test]
    fn the_strong_one_encodes_while_there_is_power() {
        assert_eq!(pick(&LAPTOP, Some(0), None, true), Some(1));
        assert_eq!(pick(&LAPTOP, Some(0), None, false), None);
        assert_eq!(pick(&LAPTOP, Some(1), None, true), None);
        assert_eq!(pick(&LAPTOP[..1], Some(0), None, true), None);
        assert_eq!(pick(&[], None, None, true), None);
    }

    #[test]
    fn whoever_has_chosen_one_gets_it() {
        assert_eq!(pick(&LAPTOP, Some(1), Some(SMALL), true), Some(0));
        assert_eq!(pick(&LAPTOP, Some(0), Some(LARGE), false), Some(1));
        assert_eq!(pick(&LAPTOP, Some(0), Some(SMALL), true), None);
        // It is not there any more.
        let gone = Card {
            vendor: 1,
            device: 1,
        };
        assert_eq!(pick(&LAPTOP, Some(0), Some(gone), true), Some(1));
    }
}
