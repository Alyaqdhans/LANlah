//! What there is to see until there is a window.
//!
//! A graphics card can take a second to wake up, and without it nothing can draw the window. So
//! the logo comes first. The processor paints it, in a thread of its own, and it is on the screen
//! before anything else has begun. [`run`] says what it does, and [`paint`] how it is painted.
//!
//! Meanwhile, the window gets ready under a veil. With its first picture, the logo opens into it
//! and brings along the dot from which the entrance goes on, see [`opening`](crate::ui::opening).
//!
//! This is only for Windows. On macOS, the icon in the Dock jumps until there is a window, and on
//! Linux, the desktop shows with the pointer that something is on its way, until the first window
//! [says that it is there](lanlah_desktop::token).

#[cfg(any(windows, test))]
mod paint;
#[cfg(any(windows, test))]
mod run;
#[cfg(windows)]
mod show;

use std::time::Duration;

use iced::{Color, Rectangle};

#[cfg(windows)]
pub(crate) use self::show::{begin, end, flight, is_there, veil};

/// What the logo looks like, and where it is.
#[derive(Clone, Copy, Debug)]
#[cfg_attr(
    not(windows),
    expect(dead_code, reason = "other systems have something of their own")
)]
pub(crate) struct Look {
    pub(crate) sheet: Color,
    pub(crate) ink: Color,
    pub(crate) line: Color,
    pub(crate) faint: Color,
    /// Whether it is mirrored.
    pub(crate) rtl: bool,
    /// Whether it may move.
    pub(crate) moves: bool,
    /// How large everything in the window is, compared with what is usual on its screen.
    pub(crate) scale: f32,
    /// Where the window will be, if anybody knows, and whether it takes the whole screen.
    pub(crate) place: Option<Rectangle>,
    pub(crate) is_maximized: bool,
    /// How long the window has to be there without it.
    pub(crate) patience: Duration,
}

/// How far the ball of the logo is on its way into the window.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[cfg_attr(
    not(windows),
    expect(dead_code, reason = "other systems have something of their own")
)]
pub(crate) enum Flight {
    /// There is none.
    None,
    /// It has not set off yet.
    Waits,
    /// It lands after this time.
    Lands(Duration),
}

#[cfg(not(windows))]
mod nothing {
    use iced::Point;
    use iced::window::raw_window_handle::HasWindowHandle;

    use super::{Flight, Look};

    pub(crate) const fn begin(_look: Look) {}

    pub(crate) const fn end() {}

    pub(crate) const fn flight(_to: Point) -> Flight {
        Flight::None
    }

    pub(crate) const fn is_there(_has_entrance: bool) {}

    pub(crate) const fn veil(_window: &impl HasWindowHandle) {}
}

#[cfg(not(windows))]
pub(crate) use self::nothing::{begin, end, flight, is_there, veil};
