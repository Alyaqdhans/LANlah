//! Windows shows a small picture in the title bar and a larger one everywhere else.

use std::ptr::null_mut;

use raw_window_handle::RawWindowHandle;
use windows_sys::Win32::Foundation::{HANDLE, HWND};
use windows_sys::Win32::UI::HiDpi::{GetDpiForWindow, GetSystemMetricsForDpi};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    CreateIcon, DestroyIcon, HICON, ICON_BIG, ICON_SMALL, RemovePropW, SM_CXICON, SM_CXSMICON,
    SendMessageW, SetPropW, WM_SETICON,
};

use super::{Picture, fitting};
use crate::registry::wide;

/// Both kinds, how large they are, and under which name a window keeps its own. Nobody but
/// LANlah may destroy them, and not before the window has another one.
const KINDS: [(u32, i32, &str); 2] = [
    (ICON_SMALL, SM_CXSMICON, "LANlah small icon"),
    (ICON_BIG, SM_CXICON, "LANlah large icon"),
];

/// Makes an icon that has to be destroyed later.
pub(crate) fn icon(picture: &Picture) -> HICON {
    let side = picture.side as usize;
    // One bit per pixel, in rows of whole words. The opacity of the pixels counts instead.
    let mask = vec![0_u8; side.div_ceil(16) * 2 * side];
    let mut pixels = picture.pixels.clone();
    pixels
        .as_chunks_mut::<4>()
        .0
        .iter_mut()
        .for_each(|pixel| pixel.swap(0, 2));
    let (side, colors) = (side as i32, pixels.as_ptr());
    // SAFETY: Both have as many bytes as an icon of this size needs.
    unsafe { CreateIcon(null_mut(), side, side, 1, 32, mask.as_ptr(), colors) }
}

pub(super) fn wear(window: RawWindowHandle, pictures: &[Picture]) {
    let RawWindowHandle::Win32(window) = window else {
        return;
    };
    let window = window.hwnd.get() as HWND;
    for (kind, size, name) in KINDS {
        // SAFETY: These only read numbers of the system.
        let side = unsafe { GetSystemMetricsForDpi(size, GetDpiForWindow(window)) };
        let Some(picture) = fitting(pictures, side.max(16) as u32) else {
            return;
        };
        let icon = icon(picture);
        if icon.is_null() {
            return;
        }
        let name = wide(name);
        // SAFETY: The window belongs to this thread. The icon before is only destroyed once
        // the window does not use it any more.
        unsafe {
            SendMessageW(window, WM_SETICON, kind as usize, icon as isize);
            let before = RemovePropW(window, name.as_ptr());
            SetPropW(window, name.as_ptr(), icon as HANDLE);
            if !before.is_null() {
                DestroyIcon(before as HICON);
            }
        }
    }
}

/// The window does not exist any longer, and its pictures are not needed any more.
pub(crate) fn drop_all(window: HWND) {
    for (.., name) in KINDS {
        // SAFETY: Nobody else puts anything there.
        unsafe {
            let icon = RemovePropW(window, wide(name).as_ptr());
            if !icon.is_null() {
                DestroyIcon(icon as HICON);
            }
        }
    }
}
