//! Where the pictures of a show come from.

use std::thread;
use std::time::{Duration, Instant};

use crate::codec::{Image, VideoError};
use crate::picture::{Pixels, Size};
use crate::scenery::Scenery;

/// Something that can be shown.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum Target {
    /// A landscape that does not exist, for tests and for clients without
    /// anybody in front of them.
    Scenery {
        /// Which one.
        seed: u32,
        /// Whether a number says which picture it is.
        has_number: bool,
    },
    /// Everything on a screen, by the name that the system has for it.
    Screen(String),
    /// A window, by the number that the system has for it.
    Window(u64),
}

impl Target {
    /// The number of the process that a window belongs to. Its sounds come from
    /// there.
    #[must_use]
    pub fn process(&self) -> Option<u32> {
        match self {
            #[cfg(windows)]
            Self::Window(window) => crate::windows::process(*window),
            _ => None,
        }
    }
}

/// Takes pictures of a target.
pub(crate) trait Capture {
    /// Waits until something has changed, but not longer than `patience`.
    /// Returns whether it has.
    fn next(&mut self, patience: Duration) -> Result<bool, VideoError>;

    /// Shows or hides the mouse pointer, where there is one.
    fn show_pointer(&mut self, _is_shown: bool) {}

    /// The newest picture, if there has been any.
    fn image(&self) -> Option<Image<'_>>;

    /// How large it is.
    fn size(&self) -> Size;
}

/// Starts to take pictures of a target.
pub(crate) fn open(target: &Target) -> Result<Box<dyn Capture>, VideoError> {
    match target {
        Target::Scenery { seed, has_number } => Ok(Box::new(Imagined {
            scenery: Scenery::new(*seed, *has_number),
            start: Instant::now(),
            number: 0,
            pixels: None,
        })),
        #[cfg(windows)]
        Target::Screen(_) | Target::Window(_) => crate::windows::open(target),
        #[cfg(not(windows))]
        Target::Screen(_) | Target::Window(_) => {
            let reason = "screens cannot be captured on this system yet".to_owned();
            Err(VideoError::Unsupported(reason))
        }
    }
}

/// How often the landscape changes.
const RATE: u32 = 30;

struct Imagined {
    scenery: Scenery,
    start: Instant,
    number: u32,
    pixels: Option<Vec<u8>>,
}

impl Capture for Imagined {
    fn next(&mut self, patience: Duration) -> Result<bool, VideoError> {
        let due = self.start + Duration::from_secs(1) / RATE * self.number;
        let wait = due.saturating_duration_since(Instant::now());
        thread::sleep(wait.min(patience));
        if wait > patience {
            return Ok(false);
        }
        let elapsed = self.start.elapsed().as_secs_f32();
        self.number = (elapsed * RATE as f32) as u32 + 1;
        let picture = self.scenery.paint(self.number - 1, elapsed);
        match &mut self.pixels {
            Some(pixels) => pixels.copy_from_slice(picture),
            None => self.pixels = Some(picture.to_vec()),
        }
        Ok(true)
    }

    fn image(&self) -> Option<Image<'_>> {
        Some(Image::Memory(Pixels {
            size: self.size(),
            stride: self.size().width as usize * 4,
            data: self.pixels.as_deref()?,
        }))
    }

    fn size(&self) -> Size {
        Scenery::size()
    }
}
