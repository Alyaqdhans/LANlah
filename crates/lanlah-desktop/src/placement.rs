//! Where a window was, so that it can open there again.
//!
//! Windows and macOS leave that to every application, and only they know how large the screens
//! are and which of them are still there. On Linux, the desktop itself decides where windows
//! open, and only the size is left to the application.

use raw_window_handle::HasWindowHandle;

/// Where a window is, in the units of the system.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Placement {
    /// From the left.
    pub x: f64,
    /// From the top, or from the bottom on macOS.
    pub y: f64,
    /// Including everything around its content.
    pub width: f64,
    /// Including everything around its content.
    pub height: f64,
    /// Whether it takes the whole screen at the moment. Then, the rest says where it goes
    /// when it does not any more.
    pub is_maximized: bool,
}

impl Placement {
    /// Finds out where a window is. Has to be called on its thread.
    #[must_use]
    pub fn of(window: &(impl HasWindowHandle + ?Sized)) -> Option<Self> {
        system::find(window.window_handle().ok()?.as_raw())
    }

    /// Puts a window there, or as close as the screens allow. Has to be called on its thread
    /// before it is shown.
    pub fn restore(&self, window: &(impl HasWindowHandle + ?Sized)) {
        if let Ok(handle) = window.window_handle() {
            system::put(handle.as_raw(), self);
        }
    }
}

/// Takes a window off the screen before it is closed. What belongs to it can take a while to
/// clean up, and nobody has to watch that. Has to be called on its thread.
///
/// On Linux, only the desktop can do that, so there it is gone when it is closed.
pub fn put_away(window: &(impl HasWindowHandle + ?Sized)) {
    let Ok(handle) = window.window_handle() else {
        return;
    };
    #[cfg(windows)]
    crate::float::put_away(handle.as_raw());
    #[cfg(target_os = "macos")]
    if let Some(window) = system::window(handle.as_raw()) {
        window.orderOut(None);
    }
    #[cfg(not(any(windows, target_os = "macos")))]
    let _ = handle;
}

#[cfg(windows)]
mod system {
    use raw_window_handle::RawWindowHandle;
    use windows_sys::Win32::Foundation::{HWND, RECT};
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        GetWindowPlacement, SW_HIDE, SW_SHOWMAXIMIZED, SetWindowPlacement, WINDOWPLACEMENT,
        WPF_RESTORETOMAXIMIZED,
    };

    use super::Placement;

    fn window(handle: RawWindowHandle) -> Option<HWND> {
        match handle {
            RawWindowHandle::Win32(handle) => Some(handle.hwnd.get() as HWND),
            _ => None,
        }
    }

    fn placement() -> WINDOWPLACEMENT {
        WINDOWPLACEMENT {
            length: size_of::<WINDOWPLACEMENT>() as u32,
            ..WINDOWPLACEMENT::default()
        }
    }

    pub(super) fn find(handle: RawWindowHandle) -> Option<Placement> {
        let window = window(handle)?;
        let mut found = placement();
        // SAFETY: The window exists, and the structure says how large it is.
        if unsafe { GetWindowPlacement(window, &raw mut found) } == 0 {
            return None;
        }
        let place = found.rcNormalPosition;
        // Whoever was maximised before they were minimised will be again.
        let is_maximized =
            found.showCmd == SW_SHOWMAXIMIZED as u32 || found.flags & WPF_RESTORETOMAXIMIZED != 0;
        Some(Placement {
            x: place.left.into(),
            y: place.top.into(),
            width: (place.right - place.left).into(),
            height: (place.bottom - place.top).into(),
            is_maximized,
        })
    }

    pub(super) fn put(handle: RawWindowHandle, place: &Placement) {
        let Some(window) = window(handle) else {
            return;
        };
        let (left, top) = (place.x as i32, place.y as i32);
        let wanted = WINDOWPLACEMENT {
            // It is shown later, by whoever has opened it.
            showCmd: SW_HIDE as u32,
            rcNormalPosition: RECT {
                left,
                top,
                right: left.saturating_add(place.width as i32),
                bottom: top.saturating_add(place.height as i32),
            },
            ..placement()
        };
        // On a screen with another resolution, the window gets another size as soon as it
        // arrives there, so it is told a second time how large it should be.
        for _ in 0..2 {
            // SAFETY: The window exists, and the structure says how large it is. The system
            // moves windows that would be on no screen at all.
            unsafe { SetWindowPlacement(window, &raw const wanted) };
        }
    }
}

#[cfg(target_os = "macos")]
pub(crate) mod system {
    use objc2::MainThreadMarker;
    use objc2_app_kit::{NSScreen, NSView, NSWindow};
    use objc2_foundation::{NSPoint, NSRect, NSSize};
    use raw_window_handle::RawWindowHandle;

    use super::Placement;

    /// How much of a window has to be on a screen so that somebody finds it.
    const HANDLE: f64 = 80.0;

    pub(crate) fn window(handle: RawWindowHandle) -> Option<objc2::rc::Retained<NSWindow>> {
        let RawWindowHandle::AppKit(handle) = handle else {
            return None;
        };
        MainThreadMarker::new()?;
        // SAFETY: The view exists as long as its window does, and this is its thread.
        let view: &NSView = unsafe { handle.ns_view.cast().as_ref() };
        view.window()
    }

    pub(super) fn find(handle: RawWindowHandle) -> Option<Placement> {
        let window = window(handle)?;
        let frame = window.frame();
        Some(Placement {
            x: frame.origin.x,
            y: frame.origin.y,
            width: frame.size.width,
            height: frame.size.height,
            is_maximized: window.isZoomed(),
        })
    }

    pub(super) fn put(handle: RawWindowHandle, place: &Placement) {
        let (Some(window), Some(main)) = (window(handle), MainThreadMarker::new()) else {
            return;
        };
        let frame = NSRect::new(
            NSPoint::new(place.x, place.y),
            NSSize::new(place.width, place.height),
        );
        // The upper edge is what a window is moved with.
        let is_within_reach = |screen: &NSScreen| {
            let area = screen.visibleFrame();
            let (right, top) = (
                area.origin.x + area.size.width,
                area.origin.y + area.size.height,
            );
            let edge = place.y + place.height;
            place.x + HANDLE < right
                && place.x + place.width > area.origin.x + HANDLE
                && edge > area.origin.y + HANDLE
                && edge <= top + 1.0
        };
        if NSScreen::screens(main)
            .iter()
            .any(|screen| is_within_reach(&screen))
        {
            window.setFrame_display(frame, false);
        } else {
            window.setContentSize(window.contentRectForFrameRect(frame).size);
            window.center();
        }
    }
}

#[cfg(not(any(windows, target_os = "macos")))]
mod system {
    use raw_window_handle::RawWindowHandle;

    use super::Placement;

    pub(super) const fn find(_handle: RawWindowHandle) -> Option<Placement> {
        None
    }

    pub(super) const fn put(_handle: RawWindowHandle, _place: &Placement) {}
}

#[cfg(all(test, windows))]
mod tests {
    use std::num::NonZeroIsize;
    use std::ptr::{null, null_mut};

    use raw_window_handle::{HandleError, RawWindowHandle, Win32WindowHandle, WindowHandle};
    use windows_sys::Win32::Foundation::HWND;
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        CreateWindowExW, DestroyWindow, WS_OVERLAPPEDWINDOW,
    };

    use super::*;

    /// A window that is never shown.
    struct Hidden(HWND);

    impl Hidden {
        fn new() -> Self {
            let class: Vec<u16> = "STATIC\0".encode_utf16().collect();
            // SAFETY: The class belongs to the system, and the name lives long enough.
            let window = unsafe {
                CreateWindowExW(
                    0,
                    class.as_ptr(),
                    null(),
                    WS_OVERLAPPEDWINDOW,
                    10,
                    10,
                    300,
                    200,
                    null_mut(),
                    null_mut(),
                    null_mut(),
                    null(),
                )
            };
            assert!(!window.is_null());
            Self(window)
        }
    }

    impl Drop for Hidden {
        fn drop(&mut self) {
            // SAFETY: It was made by this thread.
            unsafe { DestroyWindow(self.0) };
        }
    }

    impl HasWindowHandle for Hidden {
        fn window_handle(&self) -> Result<WindowHandle<'_>, HandleError> {
            let window = NonZeroIsize::new(self.0 as isize).ok_or(HandleError::Unavailable)?;
            let handle = RawWindowHandle::Win32(Win32WindowHandle::new(window));
            // SAFETY: The window exists as long as this does.
            Ok(unsafe { WindowHandle::borrow_raw(handle) })
        }
    }

    #[test]
    fn a_window_goes_back_to_where_it_was() {
        let first = Hidden::new();
        let place = Placement {
            x: 60.0,
            y: 80.0,
            width: 640.0,
            height: 480.0,
            is_maximized: false,
        };
        place.restore(&first);
        assert_eq!(Placement::of(&first), Some(place));
    }

    #[test]
    fn no_window_is_out_of_reach() {
        let window = Hidden::new();
        let lost = Placement {
            x: 90_000.0,
            y: 90_000.0,
            width: 640.0,
            height: 480.0,
            is_maximized: false,
        };
        lost.restore(&window);
        let found = Placement::of(&window).unwrap();
        assert!(found.x < 80_000.0, "{found:?}");
        assert_eq!((found.width, found.height), (640.0, 480.0));
    }
}
