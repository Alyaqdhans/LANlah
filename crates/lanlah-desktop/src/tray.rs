//! The icon next to the clock.
//!
//! It says whether there is something new, brings the window back, and offers what is needed
//! without one. On macOS it is in the menu bar, and some desktops on Linux have no place for
//! it at all.

use std::fmt;
use std::io;
use std::path::PathBuf;
use std::sync::Arc;

use crate::{Shade, Token};

#[cfg_attr(windows, path = "tray/windows.rs")]
#[cfg_attr(target_os = "macos", path = "tray/macos.rs")]
#[cfg_attr(target_os = "linux", path = "tray/linux.rs")]
mod system;

/// A square picture.
#[derive(Clone, PartialEq, Eq)]
pub struct Picture {
    /// Pixels on each side.
    pub side: u32,
    /// Red, green, blue and opacity of every pixel, row by row.
    pub pixels: Vec<u8>,
}

impl fmt::Debug for Picture {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Picture")
            .field("side", &self.side)
            .finish_non_exhaustive()
    }
}

/// Something in the menu of the icon.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Item {
    /// Divides what is above from what is below.
    Line,
    /// Something that can be chosen.
    Choice {
        /// What to tell when it was.
        id: u32,
        /// What it says.
        text: String,
        /// Whether it has a mark, or `None` if it never has one.
        is_on: Option<bool>,
        /// Whether it can be chosen at the moment.
        is_usable: bool,
    },
    /// A menu of its own.
    Menu {
        /// What it says.
        text: String,
        /// What is in it.
        items: Vec<Self>,
    },
}

/// What the icon looks like and offers.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Face {
    /// The same picture in several sizes, the smallest one first.
    pub pictures: Vec<Picture>,
    /// What it says when the pointer rests on it.
    pub tip: String,
    /// The menu.
    pub menu: Vec<Item>,
    /// Whether the menu is read from right to left.
    pub is_rtl: bool,
    /// What the menu looks like, unless the desktop shows it by itself.
    pub shade: Shade,
}

/// What somebody has done with the icon.
#[derive(Clone, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum Touch {
    /// They have pressed it.
    Icon(Token),
    /// They have chosen something from its menu.
    Choice(u32, Token),
    /// There is a place for it, or not any more. That is only told on Linux.
    Place(bool),
    /// They want to quit. The icon itself never says that, but the one in the Dock of macOS does.
    Quit,
    /// They have opened a file that belongs to LANlah, or a link to it. Only macOS says that here,
    /// everywhere else somebody [knocks](crate::Knock::Open).
    Open(PathBuf),
}

type Touched = Arc<dyn Fn(Touch) + Send + Sync>;

/// The icon next to the clock. It is there for as long as this exists.
pub struct Tray(system::Tray);

impl fmt::Debug for Tray {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Tray").finish_non_exhaustive()
    }
}

impl Tray {
    /// Shows the icon. `touched` is called from any thread. On macOS, this only works on the
    /// main thread, and on Linux only within a Tokio runtime.
    ///
    /// # Errors
    ///
    /// Fails when the system does not want it.
    pub fn show(face: Face, touched: impl Fn(Touch) + Send + Sync + 'static) -> io::Result<Self> {
        system::Tray::show(face, Arc::new(touched)).map(Self)
    }

    /// Changes how it looks and what it offers.
    pub fn change(&mut self, face: Face) {
        self.0.change(face);
    }
}
