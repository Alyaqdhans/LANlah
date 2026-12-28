//! Finds out when something entirely new is shown, such as another page or another scene.
//!
//! Then the encoder has nothing to build on and far too few bits, so it makes a very coarse
//! picture and improves it bit by bit. A picture that is a little larger can be read at once, and
//! needs fewer bits altogether. But that is only good if it is the only one: while somebody
//! scrolls or plays, there is something new all the time.

use crate::codec::Content;

/// One of so many pixels in both directions is enough to see whether everything has moved.
const GLIMPSE: usize = 8;
/// Values that are further apart than this belong to something else.
const APART: u8 = 16;
/// Something is new when so much of the picture shows something else. Letters are thin.
const NEW: f64 = 0.4;
const NEW_LETTERS: f64 = 0.02;
/// Only what comes after so many microseconds without anything new is worth it.
const CALM: u64 = 300_000;

/// What a picture looks like from far away.
pub(super) fn glimpse(brightness: &[u8], width: usize) -> impl Iterator<Item = u8> {
    let rows = brightness.chunks_exact(width.max(1)).step_by(GLIMPSE);
    rows.flat_map(|row| row.iter().copied().step_by(GLIMPSE))
}

/// Which share of a picture shows something else than another one.
pub(super) fn difference(one: &[u8], other: &[u8]) -> f64 {
    let pixels = one.iter().zip(other);
    let moved = pixels.filter(|(one, other)| one.abs_diff(**other) > APART);
    moved.count() as f64 / one.len().max(1) as f64
}

/// What was seen until now.
#[derive(Debug, Default)]
pub(super) struct Novelty {
    /// The last picture from far away, and room for the next one.
    seen: Vec<u8>,
    next: Vec<u8>,
    /// When there was something new at last.
    last: Option<u64>,
    /// Whether that was coarse, and nothing better came after it.
    is_coarse: bool,
}

impl Novelty {
    /// The last picture from far away.
    pub(super) fn seen(&self) -> &[u8] {
        &self.seen
    }

    /// Looks at the next picture. Returns whether it deserves more bits than usual: because it
    /// is entirely new, or because it is the first one that shows calmly what has moved until
    /// now.
    pub(super) fn look(
        &mut self,
        time: u64,
        content: Content,
        picture: impl Iterator<Item = u8>,
    ) -> bool {
        self.next.clear();
        self.next.extend(picture);
        std::mem::swap(&mut self.seen, &mut self.next);
        // After a change of the size, everything looks different from far away as well.
        let is_known = self.seen.len() == self.next.len();
        let limit = match content {
            Content::Still => NEW_LETTERS,
            Content::Lively => NEW,
        };
        let is_new = !is_known || difference(&self.seen, &self.next) > limit;
        if !is_new {
            let is_letters = content == Content::Still;
            return is_letters && std::mem::take(&mut self.is_coarse);
        }
        let was_calm = |last: u64| time.saturating_sub(last) >= CALM;
        let is_single = is_known && self.last.is_none_or(was_calm);
        self.last = Some(time);
        self.is_coarse = !is_single;
        is_single
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SECOND: u64 = 1_000_000;

    /// A white picture in which so many of a hundred pixels have the colour of this one.
    fn page(number: u8, share: usize) -> impl Iterator<Item = u8> {
        (0..100).map(move |place| if place < share { 40 * number } else { 255 })
    }

    #[test]
    fn a_new_page_gets_what_it_needs() {
        let mut novelty = Novelty::default();
        let mut look =
            |time, number, share| novelty.look(time, Content::Still, page(number, share));
        // The first one is needed at once. As soon as nothing moves, it gets better.
        assert!(!look(0, 1, 50));
        assert!(look(SECOND / 8, 1, 50));
        assert!(!look(SECOND / 4, 1, 50));
        // Then there is another one.
        assert!(look(SECOND, 2, 50));
        assert!(!look(9 * SECOND / 8, 2, 50));
        // Somebody writes something.
        assert!(!look(2 * SECOND, 2, 51));
        assert!(!look(17 * SECOND / 8, 2, 51));
        // Somebody scrolls.
        assert!(look(3 * SECOND, 1, 50));
        for step in 1..50 {
            let time = 3 * SECOND + step * SECOND / 30;
            assert!(!look(time, step as u8 % 5, 50), "{step}");
        }
        assert!(look(6 * SECOND, 4, 50));
        assert!(!look(7 * SECOND, 4, 50));
    }

    #[test]
    fn a_game_is_not_a_new_page() {
        let mut novelty = Novelty::default();
        let mut look =
            |time, number, share| novelty.look(time, Content::Lively, page(number, share));
        for step in 0..60 {
            let is_new = look(step * SECOND / 60, step as u8 % 5, 30);
            assert!(!is_new, "{step}");
        }
        // But another scene is one.
        assert!(look(SECOND, 5, 90));
        assert!(!look(SECOND + SECOND / 60, 1, 90));
        assert!(!look(SECOND + SECOND / 30, 1, 90));
    }
}
