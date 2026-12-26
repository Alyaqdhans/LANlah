//! Windows says it about every key at any time.

use windows_sys::Win32::UI::Input::KeyboardAndMouse::{
    GetAsyncKeyState, MAPVK_VSC_TO_VK_EX, MapVirtualKeyW, VK_CONTROL, VK_LWIN, VK_MENU, VK_RWIN,
    VK_SHIFT,
};

use crate::key::VIRTUAL;
use crate::{Key, Modifiers, Reach};

pub(crate) const fn reach() -> Reach {
    Reach::Everywhere
}

fn is_virtual_key_down(key: u32) -> bool {
    // SAFETY: Only reads the state of a key.
    let state = unsafe { GetAsyncKeyState(key as i32) };
    state < 0
}

pub(crate) fn is_down(key: Key) -> bool {
    let code = key.windows();
    is_virtual_key_down(if code >= VIRTUAL {
        code - VIRTUAL
    } else {
        // SAFETY: Only looks something up.
        unsafe { MapVirtualKeyW(code, MAPVK_VSC_TO_VK_EX) }
    })
}

pub(crate) fn is_modifier_down(modifier: Modifiers) -> bool {
    let keys: &[u16] = match modifier {
        Modifiers::CONTROL => &[VK_CONTROL],
        Modifiers::ALT => &[VK_MENU],
        Modifiers::SHIFT => &[VK_SHIFT],
        _ => &[VK_LWIN, VK_RWIN],
    };
    keys.iter().any(|key| is_virtual_key_down((*key).into()))
}
