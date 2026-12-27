//! macOS knows how windows look from whoever opens them, but nobody tells it about menus.

use objc2::rc::Retained;
use objc2_app_kit::{NSAppearance, NSAppearanceNameAqua, NSAppearanceNameDarkAqua};
use raw_window_handle::{RawDisplayHandle, RawWindowHandle};

use super::Shade;

pub(super) const fn dye(_shade: Shade, _display: RawDisplayHandle, _window: RawWindowHandle) {}

/// What something looks like if it should not simply look like the system.
pub(crate) fn appearance(shade: Shade) -> Option<Retained<NSAppearance>> {
    if shade.is_usual {
        return None;
    }
    // SAFETY: They exist since macOS 10.14, and LANlah needs a newer one.
    let name = unsafe {
        if shade.is_dark {
            NSAppearanceNameDarkAqua
        } else {
            NSAppearanceNameAqua
        }
    };
    NSAppearance::appearanceNamed(name)
}
