//! Knows whether somebody can see a window.

use std::cell::Cell;
use std::time::{Duration, Instant};

use iced::window::raw_window_handle::RawWindowHandle;

/// How long an answer counts. Whoever comes back should not have to wait for a picture.
const FRESH: Duration = Duration::from_millis(200);

/// A window, as far as that matters.
#[derive(Default)]
pub(super) struct Sight {
    window: Option<RawWindowHandle>,
    /// When the system was asked last, and what it has said.
    answer: Cell<Option<(Instant, bool)>>,
}

impl Sight {
    pub(super) const fn of(window: Option<RawWindowHandle>) -> Self {
        Self {
            window,
            answer: Cell::new(None),
        }
    }

    /// Whether nobody can see the window. Do not ask any more once it is closed.
    pub(super) fn is_hidden(&self) -> bool {
        let now = Instant::now();
        if let Some((asked, is_hidden)) = self.answer.get()
            && now.saturating_duration_since(asked) < FRESH
        {
            return is_hidden;
        }
        let is_hidden = self.window.is_some_and(ask);
        self.answer.set(Some((now, is_hidden)));
        is_hidden
    }
}

#[cfg(not(feature = "remote"))]
fn ask(window: RawWindowHandle) -> bool {
    use iced::window::raw_window_handle::WindowHandle;

    // SAFETY: Only whoever draws a window asks about it, so it exists.
    let window = unsafe { WindowHandle::borrow_raw(window) };
    lanlah_desktop::is_hidden(&window)
}

/// The windows of tests are where nobody sees them. They say so when that should matter.
#[cfg(feature = "remote")]
fn ask(_window: RawWindowHandle) -> bool {
    crate::remote::is_covered()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_window_that_nobody_knows_can_be_seen() {
        let sight = Sight::default();
        assert!(!sight.is_hidden());
        // Nobody is asked again right away.
        sight.answer.set(Some((Instant::now(), true)));
        assert!(sight.is_hidden());
        let before = Instant::now().checked_sub(2 * FRESH);
        sight.answer.set(before.map(|before| (before, true)));
        assert!(!sight.is_hidden());
    }
}
