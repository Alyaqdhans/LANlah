//! Windows gives a dark frame to a window that asks for it, but takes it back whenever anything
//! in its settings changes. So the window has to insist.

use std::ptr::null_mut;
use std::sync::OnceLock;

use raw_window_handle::{RawDisplayHandle, RawWindowHandle};
use windows_sys::Win32::Foundation::{HMODULE, HWND, LPARAM, LRESULT, WPARAM};
use windows_sys::Win32::Graphics::Dwm::{DWMWA_USE_IMMERSIVE_DARK_MODE, DwmSetWindowAttribute};
use windows_sys::Win32::System::LibraryLoader::{
    GetProcAddress, LOAD_LIBRARY_SEARCH_SYSTEM32, LoadLibraryExW,
};
use windows_sys::Win32::UI::Shell::{DefSubclassProc, RemoveWindowSubclass, SetWindowSubclass};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    DefWindowProcW, GetForegroundWindow, WM_ENTERMENULOOP, WM_EXITMENULOOP, WM_NCACTIVATE,
    WM_NCDESTROY, WM_SETTINGCHANGE,
};
use windows_sys::core::BOOL;

use super::Shade;
use crate::badge;
use crate::registry::wide;

/// The number that versions before Windows 10 2004 have for the colours of the frame.
const OLD_DARK_MODE: u32 = 19;
/// The number of the listener. There is only one for every window.
const LISTENER: usize = 1;

/// What chooses the colours of menus. It has no name, only places in `uxtheme.dll`, but
/// everybody who has dark menus uses it.
struct Menus {
    /// Takes one of the numbers below. Before Windows 10 1903, there was another function in its
    /// place, for which everything but zero means that menus may be dark.
    prefer: unsafe extern "system" fn(i32) -> i32,
    /// Forgets the colours of the menus before.
    flush: unsafe extern "system" fn(),
}

impl Menus {
    const PREFER: usize = 135;
    const FLUSH: usize = 136;
    const LIKE_THE_SYSTEM: i32 = 1;
    const DARK: i32 = 2;
    const LIGHT: i32 = 3;

    fn find() -> Option<Self> {
        let name = wide("uxtheme.dll");
        // SAFETY: The name is complete, and the library belongs to the system.
        let library =
            unsafe { LoadLibraryExW(name.as_ptr(), null_mut(), LOAD_LIBRARY_SEARCH_SYSTEM32) };
        if library.is_null() {
            return None;
        }
        // SAFETY: That is what everybody else calls at these places as well.
        unsafe {
            Some(Self {
                prefer: std::mem::transmute::<
                    unsafe extern "system" fn() -> isize,
                    unsafe extern "system" fn(i32) -> i32,
                >(function(library, Self::PREFER)?),
                flush: std::mem::transmute::<
                    unsafe extern "system" fn() -> isize,
                    unsafe extern "system" fn(),
                >(function(library, Self::FLUSH)?),
            })
        }
    }
}

fn function(library: HMODULE, place: usize) -> Option<unsafe extern "system" fn() -> isize> {
    // SAFETY: The library is loaded. Small numbers are places instead of names.
    unsafe { GetProcAddress(library, place as *const u8) }
}

/// Lets all menus that open from now on look like this. As soon as they are closed, that should
/// be the usual again, because the whole application looks different to the system meanwhile.
pub(crate) fn dye_menus(shade: Shade) {
    static MENUS: OnceLock<Option<Menus>> = OnceLock::new();

    let Some(menus) = MENUS.get_or_init(Menus::find) else {
        return;
    };
    let mode = match shade {
        Shade { is_usual: true, .. } => Menus::LIKE_THE_SYSTEM,
        Shade { is_dark: true, .. } => Menus::DARK,
        _ => Menus::LIGHT,
    };
    // SAFETY: Both only change what the library knows about this application.
    unsafe {
        (menus.prefer)(mode);
        (menus.flush)();
    }
}

fn paint(window: HWND, is_dark: bool) {
    let value = BOOL::from(is_dark);
    // SAFETY: The value lives long enough and has the size it says. The rest is what Windows
    // does by itself when a window is activated or not any more, which is the only time at
    // which Windows 10 paints a frame again.
    unsafe {
        for attribute in [DWMWA_USE_IMMERSIVE_DARK_MODE as u32, OLD_DARK_MODE] {
            let size = size_of::<BOOL>() as u32;
            if DwmSetWindowAttribute(window, attribute, (&raw const value).cast(), size) >= 0 {
                break;
            }
        }
        let is_active = GetForegroundWindow() == window;
        for state in [!is_active, is_active] {
            DefWindowProcW(window, WM_NCACTIVATE, WPARAM::from(state), 0);
        }
    }
}

const fn pack(shade: Shade) -> usize {
    shade.is_dark as usize | (shade.is_usual as usize) << 1
}

const fn unpack(number: usize) -> Shade {
    Shade {
        is_dark: number & 1 != 0,
        is_usual: number & 2 != 0,
    }
}

/// Hears everything that happens to a window with a frame of its own colours.
unsafe extern "system" fn listen(
    window: HWND,
    message: u32,
    wide_parameter: WPARAM,
    parameter: LPARAM,
    _listener: usize,
    shade: usize,
) -> LRESULT {
    let shade = unpack(shade);
    match message {
        // The menu of the frame belongs to it.
        WM_ENTERMENULOOP => dye_menus(shade),
        WM_EXITMENULOOP => dye_menus(Shade::default()),
        WM_NCDESTROY => {
            badge::system::drop_all(window);
            // SAFETY: That is how it was added.
            unsafe { RemoveWindowSubclass(window, Some(listen), LISTENER) };
        }
        _ => {}
    }
    // SAFETY: Everybody else has to hear it as well.
    let result = unsafe { DefSubclassProc(window, message, wide_parameter, parameter) };
    if message == WM_SETTINGCHANGE {
        // Whoever was asked before has just made the frame look like the system.
        paint(window, shade.is_dark);
    }
    result
}

pub(super) fn dye(shade: Shade, _display: RawDisplayHandle, window: RawWindowHandle) {
    let RawWindowHandle::Win32(window) = window else {
        return;
    };
    let window = window.hwnd.get() as HWND;
    dye_menus(Shade::default());
    // SAFETY: The window belongs to this thread. Whoever is there already is told the new
    // shade.
    unsafe { SetWindowSubclass(window, Some(listen), LISTENER, pack(shade)) };
    paint(window, shade.is_dark);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn everything_about_a_shade_fits_into_a_number() {
        for is_dark in [false, true] {
            for is_usual in [false, true] {
                let shade = Shade { is_dark, is_usual };
                assert_eq!(unpack(pack(shade)), shade);
            }
        }
    }

    #[test]
    fn menus_have_colours_here() {
        assert!(Menus::find().is_some());
    }
}
