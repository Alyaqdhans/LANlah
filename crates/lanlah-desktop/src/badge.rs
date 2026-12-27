//! The picture that stands for a window: in its title bar, in the taskbar, and wherever else
//! the system shows which window it is. On macOS, the whole application has one in the Dock.

use raw_window_handle::HasWindowHandle;

use crate::tray::Picture;

#[cfg_attr(windows, path = "badge/windows.rs")]
#[cfg_attr(target_os = "macos", path = "badge/macos.rs")]
#[cfg(any(windows, target_os = "macos"))]
pub(crate) mod system;

#[cfg(not(any(windows, target_os = "macos")))]
mod system {
    use raw_window_handle::RawWindowHandle;

    use super::Picture;

    pub(super) const fn wear(_window: RawWindowHandle, _pictures: &[Picture]) {}
}

/// Gives a window another picture, which has to be there in several sizes, the smallest one
/// first. Has to be called on the thread of the window.
///
/// Nothing happens on Linux, where whoever opens a window can do that as well.
pub fn wear(window: &(impl HasWindowHandle + ?Sized), pictures: &[Picture]) {
    if let Ok(window) = window.window_handle() {
        system::wear(window.as_raw(), pictures);
    }
}

/// The picture for a place of this size, or the largest one.
#[cfg_attr(
    not(any(windows, test)),
    expect(dead_code, reason = "the system picks one there")
)]
pub(crate) fn fitting(pictures: &[Picture], side: u32) -> Option<&Picture> {
    let mut larger = pictures.iter().filter(|picture| picture.side >= side);
    larger.next().or_else(|| pictures.last())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pictures_are_made_smaller_and_not_larger() {
        let picture = |side| Picture {
            side,
            pixels: Vec::new(),
        };
        let pictures = [16, 24, 48].map(picture);
        let side = |wanted| fitting(&pictures, wanted).map(|picture| picture.side);
        assert_eq!(side(16), Some(16));
        assert_eq!(side(20), Some(24));
        assert_eq!(side(64), Some(48));
        assert_eq!(fitting(&[], 16), None);
    }
}
