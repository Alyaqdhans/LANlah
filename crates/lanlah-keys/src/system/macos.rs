//! macOS says it about every key at any time.

use crate::{Key, Modifiers, Reach};

#[link(name = "CoreGraphics", kind = "framework")]
unsafe extern "C" {
    fn CGEventSourceKeyState(state: i32, key: u16) -> bool;
    fn CGEventSourceButtonState(state: i32, button: u32) -> bool;
    fn CGEventSourceFlagsState(state: i32) -> u64;
}

/// What the hardware says.
const HARDWARE: i32 = 1;

pub(crate) const fn reach() -> Reach {
    Reach::Everywhere
}

/// The mark of a key that changes others, see `IOLLEvent.h`. Whoever asks for the key itself
/// hears about the one on the left, whichever side it is on.
const fn mark(key: Key) -> Option<u64> {
    match key {
        Key::ControlLeft => Some(0x1),
        Key::ShiftLeft => Some(0x2),
        Key::ShiftRight => Some(0x4),
        Key::AltLeft => Some(0x20),
        Key::AltRight => Some(0x40),
        Key::ControlRight => Some(0x2000),
        _ => None,
    }
}

fn is_marked(mark: u64) -> bool {
    // SAFETY: Only reads which keys that change others are held.
    let marks = unsafe { CGEventSourceFlagsState(HARDWARE) };
    marks & mark != 0
}

pub(crate) fn is_down(key: Key) -> bool {
    if let Some(mark) = mark(key) {
        return is_marked(mark);
    }
    let code = key.macos();
    match code.checked_sub(1000) {
        // SAFETY: Only reads the state of a button.
        Some(button) => unsafe { CGEventSourceButtonState(HARDWARE, button.into()) },
        // SAFETY: Only reads the state of a key.
        None => unsafe { CGEventSourceKeyState(HARDWARE, code) },
    }
}

pub(crate) fn is_modifier_down(modifier: Modifiers) -> bool {
    is_marked(match modifier {
        Modifiers::SHIFT => 0x2_0000,
        Modifiers::CONTROL => 0x4_0000,
        Modifiers::ALT => 0x8_0000,
        _ => 0x10_0000,
    })
}
