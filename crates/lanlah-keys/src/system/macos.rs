//! macOS says it about every key at any time.

use crate::{Key, Modifiers, Reach};

#[link(name = "CoreGraphics", kind = "framework")]
unsafe extern "C" {
    fn CGEventSourceKeyState(state: i32, key: u16) -> bool;
    fn CGEventSourceButtonState(state: i32, button: u32) -> bool;
}

/// What the hardware says.
const HARDWARE: i32 = 1;

pub(crate) const fn reach() -> Reach {
    Reach::Everywhere
}

fn is_code_down(code: u16) -> bool {
    // SAFETY: Only reads the state of a key.
    unsafe { CGEventSourceKeyState(HARDWARE, code) }
}

pub(crate) fn is_down(key: Key) -> bool {
    match key.macos().checked_sub(1000) {
        // SAFETY: Only reads the state of a button.
        Some(button) => unsafe { CGEventSourceButtonState(HARDWARE, button.into()) },
        None => is_code_down(key.macos()),
    }
}

pub(crate) fn is_modifier_down(modifier: Modifiers) -> bool {
    let codes = match modifier {
        Modifiers::CONTROL => [0x3b, 0x3e],
        Modifiers::ALT => [0x3a, 0x3d],
        Modifiers::SHIFT => [0x38, 0x3c],
        _ => [0x37, 0x36],
    };
    codes.into_iter().any(is_code_down)
}
