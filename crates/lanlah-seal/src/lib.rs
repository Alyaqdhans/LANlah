//! Files that only open with a password.
//!
//! They have the format of [age](https://c2sp.org/age), so nobody depends on LANlah to open
//! them: `age --decrypt` does it as well. Of everything that format offers, only passwords
//! are here. Files that are locked with keys are told apart, but not opened.
//!
//! Trying a password takes about a second and 256 MiB of memory, for whoever guesses as
//! well. The content is encrypted in chunks, so a file can be larger than the memory. Whoever
//! changes, cuts off or swaps anything in it is noticed.

mod header;
mod stream;

use std::fmt;
use std::io;

use zeroize::Zeroizing;

pub use crate::stream::{Opener, Sealer};

/// Why a file cannot be opened.
#[derive(Debug, thiserror::Error)]
#[non_exhaustive]
pub enum SealError {
    /// This is something else, or not all of it is there.
    #[error("this is not a file that was locked with a password")]
    Unknown,
    /// It is locked with a key instead of a password, or in a way nobody here knows.
    #[error("this file does not open with a password")]
    OtherKey,
    /// It takes far too long to try a password. That is only done to harm somebody.
    #[error("it would take too long to open this file")]
    TooHard,
    /// The password is wrong.
    #[error("the password is wrong")]
    Password,
    /// Somebody has changed it, or the disk has.
    #[error("the file is damaged")]
    Damaged,
    /// The system does not give any random numbers.
    #[error("the system random number generator is unavailable")]
    Random,
    /// It cannot be read or written.
    #[error(transparent)]
    File(#[from] io::Error),
}

impl From<SealError> for io::Error {
    fn from(error: SealError) -> Self {
        match error {
            SealError::File(error) => error,
            error => Self::new(io::ErrorKind::InvalidData, error),
        }
    }
}

/// Something only the user knows. It is wiped from the memory when nobody needs it any more,
/// and never shows up in a log.
#[derive(Clone, PartialEq, Eq)]
pub struct Password(Zeroizing<String>);

impl Password {
    /// Takes whatever the user has written, with all spaces.
    #[must_use]
    pub fn new(text: impl Into<String>) -> Self {
        Self(Zeroizing::new(text.into()))
    }

    fn as_bytes(&self) -> &[u8] {
        self.0.as_bytes()
    }
}

impl fmt::Debug for Password {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("Password(..)")
    }
}

#[cfg(test)]
mod tests;
