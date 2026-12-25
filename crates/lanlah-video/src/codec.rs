//! What encoders and decoders have in common.

use std::sync::Arc;

use bytes::Bytes;

use crate::picture::{Pixels, Planes, Size};

/// Why a picture cannot be captured, encoded or decoded.
#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
#[non_exhaustive]
pub enum VideoError {
    /// The system does not allow it.
    #[error("the system does not allow it")]
    Forbidden,
    /// What was shown does not exist any more.
    #[error("it does not exist any more")]
    Gone,
    /// This computer cannot do it.
    #[error("this computer cannot do it: {0}")]
    Unsupported(String),
    /// It worked until something happened.
    #[error("it broke: {0}")]
    Broken(String),
}

/// How an encoder should work.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Recipe {
    pub(crate) size: Size,
    /// Pictures per second.
    pub(crate) rate: u32,
    /// Bits per second.
    pub(crate) bits: u32,
}

/// An encoded picture.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Encoded {
    pub(crate) data: Bytes,
    /// Whether it does not build on any other.
    pub(crate) is_start: bool,
    /// The time that was given with the picture.
    pub(crate) time: u64,
}

/// Where encoded pictures go. They can come a little later than they were given.
pub(crate) type Outlet = Box<dyn FnMut(Encoded) + Send>;

/// A picture wherever it is.
#[derive(Clone, Copy, Debug)]
pub(crate) enum Image<'a> {
    /// In memory.
    Memory(Pixels<'a>),
}

/// Encodes pictures. When it is dropped, it hands over everything it still has.
pub(crate) trait Encode {
    /// Takes a picture. Shrinks it if necessary.
    fn encode(&mut self, image: Image<'_>, time: u64, is_start: bool) -> Result<(), VideoError>;

    /// Changes how many bits per second there are.
    fn set_bits(&mut self, bits: u32) -> Result<(), VideoError>;
}

/// Decodes pictures.
pub(crate) trait Decode {
    /// Takes the next encoded picture. Returns it unless `is_shown` says that
    /// nobody will look at it.
    fn decode(&mut self, data: &[u8], is_shown: bool) -> Result<Option<Arc<Planes>>, VideoError>;
}

/// Makes the best decoder there is.
pub(crate) fn decoder() -> Result<Box<dyn Decode>, VideoError> {
    #[cfg(any(feature = "software", not(any(windows, target_os = "macos"))))]
    return Ok(Box::new(crate::software::Decoder::new()?));
    #[cfg(not(any(feature = "software", not(any(windows, target_os = "macos")))))]
    Err(VideoError::Unsupported("there is no decoder".to_owned()))
}

/// Makes the best encoder there is.
#[cfg_attr(
    not(any(feature = "software", not(any(windows, target_os = "macos")))),
    expect(clippy::needless_pass_by_value, reason = "encoders keep the outlet")
)]
pub(crate) fn encoder(recipe: Recipe, outlet: Outlet) -> Result<Box<dyn Encode>, VideoError> {
    #[cfg(any(feature = "software", not(any(windows, target_os = "macos"))))]
    return Ok(Box::new(crate::software::Encoder::new(recipe, outlet)?));
    #[cfg(not(any(feature = "software", not(any(windows, target_os = "macos")))))]
    {
        let _ = (recipe, outlet);
        Err(VideoError::Unsupported("there is no encoder".to_owned()))
    }
}
