//! Whether somebody can see a window.
//!
//! What a window shows is made for nobody while it is minimised, on another desktop or behind
//! a game. Wayland does not say so. It just does not let anybody draw such a window.

use raw_window_handle::HasWindowHandle;

/// Whether nothing of a window can be seen. Has to be called on its thread.
///
/// Whoever is not sure says that it can be: to draw something in vain is better than to leave
/// somebody in front of a picture that does not move.
#[must_use]
pub fn is_hidden(window: &(impl HasWindowHandle + ?Sized)) -> bool {
    let window = window.window_handle();
    window.is_ok_and(|window| system::is_hidden(window.as_raw()))
}

#[cfg(windows)]
mod system {
    use raw_window_handle::RawWindowHandle;
    use windows_sys::Win32::Foundation::{HWND, RECT};
    use windows_sys::Win32::Graphics::Dwm::{
        DWMWA_CLOAKED, DWMWA_EXTENDED_FRAME_BOUNDS, DwmGetWindowAttribute,
    };
    use windows_sys::Win32::Graphics::Gdi::GetWindowRgnBox;
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        GW_HWNDPREV, GWL_EXSTYLE, GetLayeredWindowAttributes, GetSystemMetrics, GetWindow,
        GetWindowLongPtrW, IsIconic, IsWindowVisible, LWA_ALPHA, LWA_COLORKEY, SM_CXVIRTUALSCREEN,
        SM_CYVIRTUALSCREEN, SM_XVIRTUALSCREEN, SM_YVIRTUALSCREEN, WS_EX_LAYERED,
        WS_EX_NOREDIRECTIONBITMAP, WS_EX_TOOLWINDOW, WS_EX_TRANSPARENT,
    };

    /// Windows change places at any time. Nobody should go in circles because of that.
    const MOST: usize = 4096;

    pub(super) fn is_hidden(handle: RawWindowHandle) -> bool {
        let RawWindowHandle::Win32(handle) = handle else {
            return false;
        };
        let window = handle.hwnd.get() as HWND;
        if !is_shown(window) {
            return true;
        }
        let Some(frame) = frame(window) else {
            return false;
        };
        let Some(seen) = overlap(&frame, &screens()) else {
            return true;
        };
        in_front_of(window)
            .filter(|front| is_shown(*front) && is_solid(*front))
            .filter_map(self::frame)
            .any(|front| covers(&front, &seen))
    }

    /// All windows in front of another one, the closest first.
    fn in_front_of(window: HWND) -> impl Iterator<Item = HWND> {
        // SAFETY: Windows that do not exist any more have nothing in front of them.
        let next = |window: &HWND| unsafe { GetWindow(*window, GW_HWNDPREV) };
        let is_window = |window: &HWND| !window.is_null();
        std::iter::successors(Some(next(&window)).filter(is_window), move |window| {
            Some(next(window)).filter(is_window)
        })
        .take(MOST)
    }

    /// Whether a window is somewhere on the desktop that the user looks at.
    fn is_shown(window: HWND) -> bool {
        // SAFETY: Windows that do not exist any more are not shown.
        let is_open = unsafe { IsWindowVisible(window) != 0 && IsIconic(window) == 0 };
        // The system hides a window like this when it is on another desktop.
        is_open && attribute(window, DWMWA_CLOAKED as u32).unwrap_or(0_u32) == 0
    }

    /// Whether nobody can see through a window. Overlays of games and the like are in front of
    /// everything without hiding it.
    fn is_solid(window: HWND) -> bool {
        const OPEN: u32 = WS_EX_TRANSPARENT | WS_EX_TOOLWINDOW | WS_EX_NOREDIRECTIONBITMAP;

        // SAFETY: Windows that do not exist any more have no style.
        let style = unsafe { GetWindowLongPtrW(window, GWL_EXSTYLE) } as u32;
        if style & OPEN != 0 || (style & WS_EX_LAYERED != 0 && !is_opaque(window)) {
            return false;
        }
        let mut shape = RECT::default();
        // SAFETY: There is room for the answer. It is 0 for whoever has all of its corners.
        unsafe { GetWindowRgnBox(window, &raw mut shape) == 0 }
    }

    /// Whether somebody has only said that they could make a window transparent.
    fn is_opaque(window: HWND) -> bool {
        let (mut key, mut alpha, mut flags) = (0, 0, 0);
        // SAFETY: There is room for all answers. Whoever paints every single dot gets none.
        let is_plain = unsafe {
            GetLayeredWindowAttributes(window, &raw mut key, &raw mut alpha, &raw mut flags) != 0
        };
        is_plain && flags & LWA_COLORKEY == 0 && (flags & LWA_ALPHA == 0 || alpha == u8::MAX)
    }

    /// What the desktop knows about a window.
    fn attribute<T: Default>(window: HWND, name: u32) -> Option<T> {
        let mut value = T::default();
        let size = size_of::<T>() as u32;
        // SAFETY: The value has the size it says.
        let result = unsafe { DwmGetWindowAttribute(window, name, (&raw mut value).cast(), size) };
        (result >= 0).then_some(value)
    }

    /// Where a window is, without its shadow.
    fn frame(window: HWND) -> Option<RECT> {
        attribute(window, DWMWA_EXTENDED_FRAME_BOUNDS as u32)
    }

    /// Where the screens are, together.
    fn screens() -> RECT {
        // SAFETY: Has no preconditions.
        let measure = |name| unsafe { GetSystemMetrics(name) };
        let (left, top) = (measure(SM_XVIRTUALSCREEN), measure(SM_YVIRTUALSCREEN));
        RECT {
            left,
            top,
            right: left + measure(SM_CXVIRTUALSCREEN),
            bottom: top + measure(SM_CYVIRTUALSCREEN),
        }
    }

    pub(super) fn overlap(a: &RECT, b: &RECT) -> Option<RECT> {
        let both = RECT {
            left: a.left.max(b.left),
            top: a.top.max(b.top),
            right: a.right.min(b.right),
            bottom: a.bottom.min(b.bottom),
        };
        (both.left < both.right && both.top < both.bottom).then_some(both)
    }

    pub(super) const fn covers(front: &RECT, back: &RECT) -> bool {
        front.left <= back.left
            && front.top <= back.top
            && front.right >= back.right
            && front.bottom >= back.bottom
    }
}

#[cfg(target_os = "macos")]
mod system {
    use objc2_app_kit::NSWindowOcclusionState;
    use raw_window_handle::RawWindowHandle;

    use crate::placement::system::window;

    /// macOS knows it by itself, also about other windows, other desktops and dark screens.
    pub(super) fn is_hidden(handle: RawWindowHandle) -> bool {
        let is_visible = |window: objc2::rc::Retained<objc2_app_kit::NSWindow>| {
            let state = window.occlusionState();
            state.contains(NSWindowOcclusionState::Visible)
        };
        window(handle).is_some_and(|window| !is_visible(window))
    }
}

#[cfg(not(any(windows, target_os = "macos")))]
mod system {
    use std::sync::OnceLock;

    use raw_window_handle::RawWindowHandle;
    use x11rb::protocol::xproto::{Atom, AtomEnum, ConnectionExt as _, MapState, Window};
    use x11rb::rust_connection::RustConnection;

    /// How many words about the state of a window are read. There are about a dozen.
    const WORDS: u32 = 64;

    /// Somebody to ask on X11, and what the state of a window and a hidden one are called there.
    struct Desk {
        connection: RustConnection,
        state: Atom,
        hidden: Atom,
    }

    impl Desk {
        fn open() -> Option<Self> {
            let (connection, _) = x11rb::connect(None).ok()?;
            let atom = |name: &[u8]| {
                let known = connection.intern_atom(false, name).ok()?;
                Some(known.reply().ok()?.atom)
            };
            let (state, hidden) = (atom(b"_NET_WM_STATE")?, atom(b"_NET_WM_STATE_HIDDEN")?);
            Some(Self {
                connection,
                state,
                hidden,
            })
        }

        fn is_hidden(&self, window: Window) -> Option<bool> {
            // Both are asked at once.
            let place = self.connection.get_window_attributes(window).ok()?;
            let kind = AtomEnum::ATOM;
            let state = self
                .connection
                .get_property(false, window, self.state, kind, 0, WORDS)
                .ok()?;
            if place.reply().ok()?.map_state != MapState::VIEWABLE {
                return Some(true);
            }
            Some(
                state
                    .reply()
                    .ok()?
                    .value32()?
                    .any(|word| word == self.hidden),
            )
        }
    }

    pub(super) fn is_hidden(handle: RawWindowHandle) -> bool {
        static DESK: OnceLock<Option<Desk>> = OnceLock::new();

        let window = match handle {
            RawWindowHandle::Xlib(handle) => handle.window as Window,
            RawWindowHandle::Xcb(handle) => handle.window.get(),
            _ => return false,
        };
        let desk = DESK.get_or_init(Desk::open).as_ref();
        desk.and_then(|desk| desk.is_hidden(window))
            .unwrap_or(false)
    }
}

#[cfg(all(test, windows))]
mod tests {
    use std::num::NonZeroIsize;
    use std::ptr::{null, null_mut};

    use raw_window_handle::{HandleError, RawWindowHandle, Win32WindowHandle, WindowHandle};
    use windows_sys::Win32::Foundation::{HWND, RECT};
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        CreateWindowExW, DestroyWindow, HWND_TOPMOST, LWA_ALPHA, SW_HIDE, SW_SHOWNOACTIVATE,
        SWP_NOACTIVATE, SetLayeredWindowAttributes, SetWindowPos, ShowWindow, WS_EX_LAYERED,
        WS_EX_NOACTIVATE, WS_POPUP,
    };

    use super::*;

    /// A few dots in a corner of the screen that are there for a moment. They belong to another
    /// window, so that they do not show up anywhere else.
    struct Speck(HWND);

    impl Speck {
        fn new(owner: Option<&Self>, style: u32) -> Self {
            let class: Vec<u16> = "STATIC\0".encode_utf16().collect();
            let owner = owner.map_or_else(null_mut, |owner| owner.0);
            // SAFETY: The class belongs to the system, and the name lives long enough.
            let window = unsafe {
                CreateWindowExW(
                    style | WS_EX_NOACTIVATE,
                    class.as_ptr(),
                    null(),
                    WS_POPUP,
                    0,
                    0,
                    0,
                    0,
                    owner,
                    null_mut(),
                    null_mut(),
                    null(),
                )
            };
            assert!(!window.is_null());
            Self(window)
        }

        /// Shows it in front of everything.
        fn put(&self, x: i32, y: i32, size: i32) {
            // SAFETY: It was made by this thread.
            unsafe {
                SetWindowPos(self.0, HWND_TOPMOST, x, y, size, size, SWP_NOACTIVATE);
                ShowWindow(self.0, SW_SHOWNOACTIVATE);
            }
        }

        fn fade(&self, alpha: u8) {
            // SAFETY: It was made by this thread.
            unsafe { SetLayeredWindowAttributes(self.0, 0, alpha, LWA_ALPHA) };
        }
    }

    impl Drop for Speck {
        fn drop(&mut self) {
            // SAFETY: It was made by this thread.
            unsafe { DestroyWindow(self.0) };
        }
    }

    impl HasWindowHandle for Speck {
        fn window_handle(&self) -> Result<WindowHandle<'_>, HandleError> {
            let window = NonZeroIsize::new(self.0 as isize).ok_or(HandleError::Unavailable)?;
            let handle = RawWindowHandle::Win32(Win32WindowHandle::new(window));
            // SAFETY: The window exists as long as this does.
            Ok(unsafe { WindowHandle::borrow_raw(handle) })
        }
    }

    #[test]
    fn nobody_sees_what_is_behind_something_else() {
        let owner = Speck::new(None, 0);
        assert!(is_hidden(&owner), "it was never shown");
        let (back, front) = (
            Speck::new(Some(&owner), 0),
            Speck::new(Some(&owner), WS_EX_LAYERED),
        );
        front.fade(255);
        back.put(2, 2, 6);
        assert!(!is_hidden(&back));
        front.put(0, 0, 10);
        assert!(is_hidden(&back));
        assert!(!is_hidden(&front));
        // Somebody looks out at the side, or through it.
        front.put(4, 0, 10);
        assert!(!is_hidden(&back));
        front.put(0, 0, 10);
        assert!(is_hidden(&back));
        front.fade(200);
        assert!(!is_hidden(&back));
        // SAFETY: It was made by this thread.
        unsafe { ShowWindow(back.0, SW_HIDE) };
        assert!(is_hidden(&back));
    }

    #[test]
    fn nobody_sees_what_is_beside_the_screens() {
        let area = |left, top, right, bottom| RECT {
            left,
            top,
            right,
            bottom,
        };
        let overlap = |a, b| {
            let both = system::overlap(&a, &b)?;
            Some((both.left, both.top, both.right, both.bottom))
        };
        let screen = area(0, 0, 1920, 1080);
        let window = area(-300, 200, 500, 900);
        assert_eq!(overlap(window, screen), Some((0, 200, 500, 900)));
        assert_eq!(overlap(area(-5000, 0, -4000, 700), screen), None);
        assert!(system::covers(&screen, &area(0, 200, 500, 900)));
        assert!(!system::covers(&screen, &window));
    }
}
