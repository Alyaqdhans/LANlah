//! What is in a film.

use serde::{Deserialize, Serialize};

/// How many times wider than high a pixel can be at most, or the other way round.
const STRANGE: u64 = 4;

/// What a track is for.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum Kind {
    /// Something that cannot be seen or heard.
    Other,
    /// Pictures.
    Pictures,
    /// Sound.
    Sound,
    /// What is said, to be read.
    Words,
}

/// What the pictures of a track are like.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Look {
    /// Their size in pixels, as they are stored.
    pub width: u32,
    /// The same from top to bottom.
    pub height: u32,
    /// What shape a pixel has: how wide and how high. Mostly, both are the same.
    pub pixel: (u32, u32),
    /// How many quarters of a circle they have to be turned to the right.
    pub turn: u8,
    /// Pictures per second, or 0 if nobody knows.
    pub rate: f32,
    /// Bits for every colour.
    pub depth: u8,
    /// Whether they are made for screens that are much brighter than usual.
    pub is_bright: bool,
}

impl Look {
    /// What everybody sees: the right way up, and with pixels that are as wide as they are high.
    #[must_use]
    pub fn shown(&self) -> (u32, u32) {
        let (across, down) = (
            u64::from(self.pixel.0.max(1)),
            u64::from(self.pixel.1.max(1)),
        );
        // No camera has pixels like that, so the file is wrong.
        let is_likely = across <= STRANGE * down && down <= STRANGE * across;
        let (across, down) = if is_likely { (across, down) } else { (1, 1) };
        // Nothing gets lost when the longer side grows.
        let (width, height) = if across >= down {
            let width = (u64::from(self.width) * across + down / 2) / down;
            (width, u64::from(self.height))
        } else {
            let height = (u64::from(self.height) * down + across / 2) / across;
            (u64::from(self.width), height)
        };
        let side = |side: u64| u32::try_from(side).unwrap_or(u32::MAX).max(1);
        if self.turn % 2 == 1 {
            (side(height), side(width))
        } else {
            (side(width), side(height))
        }
    }
}

/// What the sound of a track is like.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Ring {
    /// From how many directions it comes.
    pub channels: u32,
    /// Samples per second.
    pub samples: u32,
}

/// One of the things that run side by side in a film.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Track {
    /// Its place among all of them.
    pub number: u32,
    /// What it is for.
    pub kind: Kind,
    /// What FFmpeg calls the way in which it is encoded.
    pub codec: String,
    /// Three letters for the language, if the file says so.
    pub language: String,
    /// What it is called, if the file says so.
    pub title: String,
    /// Whether the file recommends it.
    pub is_default: bool,
    /// About its pictures, if it has any.
    pub look: Option<Look>,
    /// About its sound, if it has any.
    pub ring: Option<Ring>,
}

/// A place where a film can begin, because the picture there builds on nothing.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Key {
    /// When that is, in microseconds.
    pub time: i64,
    /// Where it is in the file, in bytes.
    pub offset: u64,
}

/// What is in a film.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Contents {
    /// What FFmpeg calls the kind of file.
    pub container: String,
    /// How long it is, in microseconds, if the file says so.
    pub duration: Option<i64>,
    /// Bits per second of everything together, or 0 if nobody knows.
    pub bits: u64,
    /// Everything that runs side by side.
    pub tracks: Vec<Track>,
}

impl Contents {
    /// All tracks of a kind.
    pub fn of(&self, kind: Kind) -> impl Iterator<Item = &Track> {
        self.tracks.iter().filter(move |track| track.kind == kind)
    }

    /// The track of a kind that everybody plays who has not chosen another one.
    #[must_use]
    pub fn usual(&self, kind: Kind) -> Option<&Track> {
        let recommended = self.of(kind).find(|track| track.is_default);
        recommended.or_else(|| self.of(kind).next())
    }

    /// What everybody sees of its pictures, if there are any: width and height.
    #[must_use]
    pub fn shown(&self) -> Option<(u32, u32)> {
        Some(self.usual(Kind::Pictures)?.look?.shown())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn look(width: u32, height: u32, pixel: (u32, u32), turn: u8) -> Look {
        Look {
            width,
            height,
            pixel,
            turn,
            rate: 25.0,
            depth: 8,
            is_bright: false,
        }
    }

    #[test]
    fn everybody_sees_the_right_shape() {
        assert_eq!(look(1920, 1080, (1, 1), 0).shown(), (1920, 1080));
        // A telephone that was held upright.
        assert_eq!(look(1920, 1080, (1, 1), 1).shown(), (1080, 1920));
        assert_eq!(look(1920, 1080, (1, 1), 2).shown(), (1920, 1080));
        // A DVD, whose pixels are wider than high, and one whose pixels are narrow.
        assert_eq!(look(720, 576, (64, 45), 0).shown(), (1024, 576));
        assert_eq!(look(720, 480, (8, 9), 0).shown(), (720, 540));
        assert_eq!(look(0, 0, (0, 0), 0).shown(), (1, 1));
        // Nobody has made these.
        assert_eq!(look(640, 480, (90_000, 1), 0).shown(), (640, 480));
        assert_eq!(look(640, 480, (1, 5), 0).shown(), (640, 480));
    }
}
