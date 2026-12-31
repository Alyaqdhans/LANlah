//! Capturing on Linux.
//!
//! There are two kinds of desktops. The old one, X11, lets every program see
//! everything, so there is a list to choose from like on Windows. The new one,
//! Wayland, has a dialog of its own for that and passes pictures on through
//! `PipeWire`.

mod memory;
mod pipewire;
mod pods;
mod portal;
mod x11;

use std::os::fd::RawFd;
use std::time::Duration;

pub(crate) use portal::{Choice, choose, is_there as has_dialog};
pub(crate) use x11::{list, process};

use crate::capture::{Capture, Target};
use crate::catalogue::planes;
use crate::codec::{Image, VideoError};
use crate::fidelity::Fidelity;
use crate::picture::{Pixels, Planes, Size};

/// Starts to take pictures of a screen or a window.
pub(crate) fn open(target: &Target) -> Result<Box<dyn Capture>, VideoError> {
    Ok(Box::new(x11::Feed::open(target)?))
}

/// Starts to receive pictures of something that was chosen in the dialog.
pub(crate) fn open_choice(
    choice: &Choice,
    fidelity: &Fidelity,
) -> Result<Box<dyn Capture>, VideoError> {
    Ok(Box::new(choice.open(fidelity.rate)?))
}

/// Takes a small picture of something.
pub(crate) fn preview(target: &Target, room: Size) -> Result<Planes, VideoError> {
    let mut capture = x11::Feed::open(target)?;
    capture.show_pointer(false);
    capture.next(Duration::from_millis(200))?;
    let Some(Image::Memory(pixels)) = capture.image() else {
        return Err(VideoError::Gone);
    };
    let small = crate::convert::shrunk(&pixels, room)?;
    planes(&Pixels {
        size: room,
        stride: room.width as usize * 4,
        data: &small,
    })
}

/// Waits until there is something to read.
fn wait(place: RawFd, patience: Duration) {
    let mut entry = libc::pollfd {
        fd: place,
        events: libc::POLLIN,
        revents: 0,
    };
    let patience = patience.as_micros().div_ceil(1000) as libc::c_int;
    // SAFETY: There is exactly one entry, and it outlives the call. Whatever comes of
    // it, whoever waits looks for themselves afterwards.
    unsafe { libc::poll(&raw mut entry, 1, patience) };
}

/// A mouse pointer.
#[derive(Clone, Debug, PartialEq, Eq)]
struct Pointer {
    /// The corner on the top left, counted from the one of the picture.
    place: (i32, i32),
    size: Size,
    /// Blue, green, red, and how much covers what is below. The colours are
    /// multiplied with that already.
    pixels: Vec<u8>,
}

impl Pointer {
    /// Whether any part of it is in a picture of this size.
    fn touches(&self, size: Size) -> bool {
        let is_in = |place: i32, own: u32, room: u32| {
            i64::from(place) < i64::from(room) && i64::from(place) + i64::from(own) > 0
        };
        is_in(self.place.0, self.size.width, size.width)
            && is_in(self.place.1, self.size.height, size.height)
    }

    /// Paints it into a picture without anything between its rows.
    fn paint(&self, picture: &mut [u8], size: Size) {
        let (left, top) = self.place;
        let rows = self
            .pixels
            .chunks_exact(self.size.width.max(1) as usize * 4)
            .zip(i64::from(top)..);
        for (row, y) in rows {
            let Some(y) = usize::try_from(y)
                .ok()
                .filter(|y| *y < size.height as usize)
            else {
                continue;
            };
            let start = y * size.width as usize * 4;
            let (target, _) = picture[start..][..size.width as usize * 4].as_chunks_mut::<4>();
            for (pixel, x) in row.as_chunks::<4>().0.iter().zip(i64::from(left)..) {
                let Some(target) = usize::try_from(x).ok().and_then(|x| target.get_mut(x)) else {
                    continue;
                };
                let rest = 255 - u32::from(pixel[3]);
                for (below, above) in target.iter_mut().zip(&pixel[..3]) {
                    let sum = u32::from(*above) + (u32::from(*below) * rest + 127) / 255;
                    *below = sum.min(255) as u8;
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pointers_cover_what_is_below_and_nothing_else() {
        let size = Size::new(4, 3);
        let pointer = |place| Pointer {
            place,
            size: Size::new(2, 2),
            // Solid white, half red, and nothing twice.
            pixels: [[255; 4], [0, 0, 128, 128], [0; 4], [0; 4]].concat(),
        };
        let painted = |place| {
            let mut picture = vec![100; 4 * 3 * 4];
            pointer(place).paint(&mut picture, size);
            let (pixels, _) = picture.as_chunks::<4>();
            let colours = pixels
                .iter()
                .map(|[blue, green, red, _]| [*blue, *green, *red]);
            colours.collect::<Vec<_>>()
        };
        let mut expected = vec![[100; 3]; 12];
        expected[5] = [255; 3];
        expected[6] = [50, 50, 178];
        assert_eq!(painted((1, 1)), expected);
        // Half of it is outside.
        let mut expected = vec![[100; 3]; 12];
        expected[0] = [50, 50, 178];
        assert_eq!(painted((-1, 0)), expected);
        assert!(pointer((-1, -1)).touches(size));
        for place in [(-2, 0), (4, 0), (0, -2), (0, 3)] {
            assert!(!pointer(place).touches(size), "{place:?}");
            assert_eq!(painted(place), vec![[100; 3]; 12]);
        }
    }
}
