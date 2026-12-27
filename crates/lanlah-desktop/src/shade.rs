//! The colours of what the system draws for LANlah: the frames of its windows, and menus.
//!
//! Both should look like everything that LANlah draws itself. A system only knows its own
//! theme, so somebody has to tell it when another one was chosen.

use raw_window_handle::{HasDisplayHandle, HasWindowHandle};

#[cfg_attr(windows, path = "shade/windows.rs")]
#[cfg_attr(target_os = "linux", path = "shade/linux.rs")]
#[cfg_attr(target_os = "macos", path = "shade/macos.rs")]
pub(crate) mod system;

/// How LANlah looks.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Shade {
    /// Whether it is dark.
    pub is_dark: bool,
    /// Whether that is only because everything else on the desktop is as well, or is not.
    pub is_usual: bool,
}

impl Default for Shade {
    fn default() -> Self {
        Self {
            is_dark: false,
            is_usual: true,
        }
    }
}

impl Shade {
    /// Lets the frame of a window look like this until it gets another one, whatever the system
    /// does meanwhile. Has to be called on the thread of the window.
    ///
    /// Nothing happens where whoever has opened the window takes care of that already.
    pub fn dye(self, window: &(impl HasWindowHandle + HasDisplayHandle + ?Sized)) {
        if let (Ok(display), Ok(window)) = (window.display_handle(), window.window_handle()) {
            system::dye(self, display.as_raw(), window.as_raw());
        }
    }
}
