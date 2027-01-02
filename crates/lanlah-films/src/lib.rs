//! Films of all kinds.
//!
//! - A [`Film`] is one that somebody watches, also while it is still arriving.
//! - [`look`] finds out what others should know about a film before they have it: what it is, and
//!   what it looks like at many places.
//! - [`cut`] takes a part out of one, without encoding anything again.
//!
//! Films come from other people, in more formats than anybody can know, and the code that reads
//! them is large, old and written in C. So nothing of that happens here. It happens in a process of
//! its own, the [projector](project): it has no files and no network, only asks for the bytes of
//! one film, and answers with pictures and sound. If a film breaks it, that film is over, and
//! nothing else is. If somebody breaks into it, there are walls.

mod booth;
mod canvas;
mod clock;
mod contents;
mod errand;
mod film;
mod native;
mod projector;
mod script;
mod walls;

pub use crate::booth::Booth;
pub use crate::canvas::Canvas;
pub use crate::contents::{Contents, Key, Kind, Look, Ring, Track};
pub use crate::errand::{Outline, Tile, cut, look};
pub use crate::film::{Ear, Film, FilmEvent, State, Way};
pub use crate::native::Wish;
pub use crate::projector::project;

use std::io;
use std::ops::Range;

use serde::{Deserialize, Serialize};

/// Why a film cannot be watched, or not any more.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, thiserror::Error)]
#[non_exhaustive]
pub enum Trouble {
    /// Nobody knows what kind of file it is.
    #[error("nobody here knows this kind of film")]
    Unknown,
    /// Nobody can decode what is in it. This is what FFmpeg calls it.
    #[error("nobody here can decode {0}")]
    Codec(String),
    /// What is in it makes no sense.
    #[error("the film is damaged")]
    Damaged,
    /// It would take too much memory.
    #[error("the film is too large")]
    TooLarge,
    /// Its bytes cannot be read.
    #[error("the film cannot be read")]
    Gone,
    /// It has broken the projector.
    #[error("the projector has broken")]
    Crashed,
}

impl From<io::Error> for Trouble {
    fn from(error: io::Error) -> Self {
        match error.kind() {
            io::ErrorKind::BrokenPipe | io::ErrorKind::UnexpectedEof => Self::Crashed,
            _ => Self::Gone,
        }
    }
}

/// Where the bytes of a film are. Not all of them have to be there already.
pub trait Source: Send + Sync {
    /// How many there are going to be.
    fn size(&self) -> u64;

    /// Reads some of them, and waits until they are there. Returns fewer only at the end.
    ///
    /// # Errors
    ///
    /// Fails when they never come, or with [`io::ErrorKind::Interrupted`] as soon as `is_wanted`
    /// says that nobody needs them any more.
    fn read(&self, offset: u64, into: &mut [u8], is_wanted: &dyn Fn() -> bool)
    -> io::Result<usize>;

    /// So many bytes are needed for a second of the film. Whoever fetches them should be some
    /// seconds ahead.
    fn pace(&self, _bytes: u64) {}

    /// What is there already.
    fn here(&self) -> Vec<Range<u64>> {
        std::iter::once(0..self.size()).collect()
    }
}

/// Everything in a file on this computer.
#[derive(Debug)]
pub struct LocalFile {
    file: std::fs::File,
    size: u64,
}

impl LocalFile {
    /// Opens it.
    ///
    /// # Errors
    ///
    /// Fails when it is not there, or may not be read.
    pub fn open(path: &std::path::Path) -> io::Result<Self> {
        let file = std::fs::File::open(path)?;
        let size = file.metadata()?.len();
        Ok(Self { file, size })
    }
}

impl Source for LocalFile {
    fn size(&self) -> u64 {
        self.size
    }

    fn read(
        &self,
        offset: u64,
        into: &mut [u8],
        _is_wanted: &dyn Fn() -> bool,
    ) -> io::Result<usize> {
        let mut done = 0;
        while done < into.len() {
            let place = offset + done as u64;
            #[cfg(windows)]
            let count =
                std::os::windows::fs::FileExt::seek_read(&self.file, &mut into[done..], place);
            #[cfg(unix)]
            let count = std::os::unix::fs::FileExt::read_at(&self.file, &mut into[done..], place);
            match count {
                Ok(0) => break,
                Ok(count) => done += count,
                Err(error) if error.kind() == io::ErrorKind::Interrupted => {}
                Err(error) => return Err(error),
            }
        }
        Ok(done)
    }
}

#[cfg(test)]
mod tests;
