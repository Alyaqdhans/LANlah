//! Pictures in files.
//!
//! - [`open`] reads one, no larger than it is going to be shown, with the right side up and
//!   in the colours of an ordinary screen.
//! - A [`Movie`] is one that moves.
//! - [`look`] finds out what others should know about a picture before they have it, and
//!   [`blurred`] shows that.
//! - [`pack`] writes one that was copied from somewhere, without losing anything.
//!
//! They come from other people, so everything is read by code that cannot be made to do
//! something else, and nobody can ask for more memory than there is.

mod avif;
mod blur;
mod moving;
mod open;
mod pack;

use std::io;

pub use crate::blur::{Look, blur, blurred, look};
pub use crate::moving::Movie;
pub use crate::open::{Opened, open};
pub use crate::pack::{Raw, pack, to_png, unpack};

/// Why a picture cannot be shown.
#[derive(Debug, thiserror::Error)]
#[non_exhaustive]
pub enum PictureError {
    /// It is not there, or cannot be read.
    #[error(transparent)]
    File(#[from] io::Error),
    /// It is damaged, or no picture at all.
    #[error("the picture cannot be read: {0}")]
    Damaged(String),
    /// It would take too much memory.
    #[error("the picture is too large")]
    TooLarge,
}

/// A picture that is ready for a screen.
#[derive(Clone, PartialEq, Eq)]
pub struct Picture {
    /// Pixels from left to right.
    pub width: u32,
    /// Pixels from top to bottom.
    pub height: u32,
    /// Red, green, blue and how opaque it is, for every pixel. The colours have been
    /// multiplied with that already.
    pub pixels: Vec<u8>,
}

impl std::fmt::Debug for Picture {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "Picture({} × {})", self.width, self.height)
    }
}

/// The largest size of the same shape that fits into `room` and is not larger than before.
#[must_use]
pub fn fit((width, height): (u32, u32), room: (u32, u32)) -> (u32, u32) {
    let scale = |own: u32, room: u32| f64::from(room.max(1)) / f64::from(own.max(1));
    let scale = scale(width, room.0).min(scale(height, room.1)).min(1.0);
    let side = |own: u32| ((f64::from(own) * scale).round() as u32).max(1);
    (side(width), side(height))
}
