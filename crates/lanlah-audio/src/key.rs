//! The key that is held to talk.
//!
//! It has to work while a game is in front, and the game has to notice the key
//! as well. So instead of waiting for messages about pressed keys, the thread
//! that works on voices asks the system whether this one key is down. No other
//! key is ever looked at.

use serde::{Deserialize, Serialize};

/// Marks codes of Windows that are virtual keys instead of positions.
#[cfg(any(windows, test))]
const VIRTUAL: u32 = 0x1_0000;

macro_rules! keys {
    ($($name:ident $label:literal $windows:literal $macos:literal,)*) => {
        /// A key of the keyboard or the mouse, named after its place on a
        /// keyboard for English.
        #[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
        #[expect(missing_docs, reason = "the names say everything")]
        pub enum Key {
            $($name,)*
        }

        impl Key {
            /// All keys.
            pub const ALL: &[Self] = &[$(Self::$name,)*];

            /// What is printed on the key.
            #[must_use]
            pub const fn label(self) -> &'static str {
                match self {
                    $(Self::$name => $label,)*
                }
            }

            /// The key with a name as in the standard for web pages.
            #[must_use]
            pub fn from_name(name: &str) -> Option<Self> {
                match name {
                    $(stringify!($name) => Some(Self::$name),)*
                    _ => None,
                }
            }

            /// Where Windows finds it: its position, or a virtual key.
            #[cfg(any(windows, test))]
            const fn windows(self) -> u32 {
                match self {
                    $(Self::$name => $windows,)*
                }
            }

            /// Where macOS finds it. Buttons of the mouse start at 1000.
            #[cfg(any(target_os = "macos", test))]
            const fn macos(self) -> u16 {
                match self {
                    $(Self::$name => $macos,)*
                }
            }
        }
    };
}

keys! {
    ControlLeft "Ctrl" 0x1d 0x3b,
    ControlRight "Right Ctrl" 0xe01d 0x3e,
    ShiftLeft "Shift" 0x2a 0x38,
    ShiftRight "Right Shift" 0x36 0x3c,
    AltLeft "Alt" 0x38 0x3a,
    AltRight "Right Alt" 0xe038 0x3d,
    CapsLock "Caps Lock" 0x3a 0x39,
    Tab "Tab" 0x0f 0x30,
    Space "Space" 0x39 0x31,
    Backquote "`" 0x29 0x32,
    IntlBackslash "<" 0x56 0x0a,
    KeyA "A" 0x1e 0x00,
    KeyB "B" 0x30 0x0b,
    KeyC "C" 0x2e 0x08,
    KeyD "D" 0x20 0x02,
    KeyE "E" 0x12 0x0e,
    KeyF "F" 0x21 0x03,
    KeyG "G" 0x22 0x05,
    KeyH "H" 0x23 0x04,
    KeyI "I" 0x17 0x22,
    KeyJ "J" 0x24 0x26,
    KeyK "K" 0x25 0x28,
    KeyL "L" 0x26 0x25,
    KeyM "M" 0x32 0x2e,
    KeyN "N" 0x31 0x2d,
    KeyO "O" 0x18 0x1f,
    KeyP "P" 0x19 0x23,
    KeyQ "Q" 0x10 0x0c,
    KeyR "R" 0x13 0x0f,
    KeyS "S" 0x1f 0x01,
    KeyT "T" 0x14 0x11,
    KeyU "U" 0x16 0x20,
    KeyV "V" 0x2f 0x09,
    KeyW "W" 0x11 0x0d,
    KeyX "X" 0x2d 0x07,
    KeyY "Y" 0x15 0x10,
    KeyZ "Z" 0x2c 0x06,
    Digit1 "1" 0x02 0x12,
    Digit2 "2" 0x03 0x13,
    Digit3 "3" 0x04 0x14,
    Digit4 "4" 0x05 0x15,
    Digit5 "5" 0x06 0x17,
    Digit6 "6" 0x07 0x16,
    Digit7 "7" 0x08 0x1a,
    Digit8 "8" 0x09 0x1c,
    Digit9 "9" 0x0a 0x19,
    Digit0 "0" 0x0b 0x1d,
    Minus "-" 0x0c 0x1b,
    Equal "=" 0x0d 0x18,
    BracketLeft "[" 0x1a 0x21,
    BracketRight "]" 0x1b 0x1e,
    Backslash "\\" 0x2b 0x2a,
    Semicolon ";" 0x27 0x29,
    Quote "'" 0x28 0x27,
    Comma "," 0x33 0x2b,
    Period "." 0x34 0x2f,
    Slash "/" 0x35 0x2c,
    F1 "F1" 0x3b 0x7a,
    F2 "F2" 0x3c 0x78,
    F3 "F3" 0x3d 0x63,
    F4 "F4" 0x3e 0x76,
    F5 "F5" 0x3f 0x60,
    F6 "F6" 0x40 0x61,
    F7 "F7" 0x41 0x62,
    F8 "F8" 0x42 0x64,
    F9 "F9" 0x43 0x65,
    F10 "F10" 0x44 0x6d,
    F11 "F11" 0x57 0x67,
    F12 "F12" 0x58 0x6f,
    F13 "F13" 0x64 0x69,
    F14 "F14" 0x65 0x6b,
    F15 "F15" 0x66 0x71,
    F16 "F16" 0x67 0x6a,
    F17 "F17" 0x68 0x40,
    F18 "F18" 0x69 0x4f,
    F19 "F19" 0x6a 0x50,
    F20 "F20" 0x6b 0x5a,
    Insert "Insert" 0xe052 0x72,
    Delete "Delete" 0xe053 0x75,
    Home "Home" 0xe047 0x73,
    End "End" 0xe04f 0x77,
    PageUp "Page Up" 0xe049 0x74,
    PageDown "Page Down" 0xe051 0x79,
    ArrowUp "↑" 0xe048 0x7e,
    ArrowDown "↓" 0xe050 0x7d,
    ArrowLeft "←" 0xe04b 0x7b,
    ArrowRight "→" 0xe04d 0x7c,
    Numpad0 "Num 0" 0x1_0060 0x52,
    Numpad1 "Num 1" 0x1_0061 0x53,
    Numpad2 "Num 2" 0x1_0062 0x54,
    Numpad3 "Num 3" 0x1_0063 0x55,
    Numpad4 "Num 4" 0x1_0064 0x56,
    Numpad5 "Num 5" 0x1_0065 0x57,
    Numpad6 "Num 6" 0x1_0066 0x58,
    Numpad7 "Num 7" 0x1_0067 0x59,
    Numpad8 "Num 8" 0x1_0068 0x5b,
    Numpad9 "Num 9" 0x1_0069 0x5c,
    NumpadMultiply "Num *" 0x1_006a 0x43,
    NumpadAdd "Num +" 0x1_006b 0x45,
    NumpadSubtract "Num -" 0x1_006d 0x4e,
    NumpadDecimal "Num ." 0x1_006e 0x41,
    NumpadDivide "Num /" 0x1_006f 0x4b,
    MouseMiddle "Mouse 3" 0x1_0004 1002,
    MouseBack "Mouse 4" 0x1_0005 1003,
    MouseForward "Mouse 5" 0x1_0006 1004,
}

impl Default for Key {
    /// Does nothing by itself, and is far away from the keys to play with.
    fn default() -> Self {
        Self::ControlRight
    }
}

/// Whether the system says which keys are down while another window is in front.
pub(crate) const IS_KNOWN: bool = cfg!(any(windows, target_os = "macos"));

/// Whether a key is down right now, no matter which window is in front.
#[cfg(windows)]
pub(crate) fn is_down(key: Key) -> bool {
    use windows_sys::Win32::UI::Input::KeyboardAndMouse::{
        GetAsyncKeyState, MAPVK_VSC_TO_VK_EX, MapVirtualKeyW,
    };
    let code = key.windows();
    let virtual_key = if code >= VIRTUAL {
        code - VIRTUAL
    } else {
        // SAFETY: only looks something up.
        unsafe { MapVirtualKeyW(code, MAPVK_VSC_TO_VK_EX) }
    };
    // SAFETY: only reads the state of a key.
    let state = unsafe { GetAsyncKeyState(virtual_key as i32) };
    state < 0
}

/// Whether a key is down right now, no matter which window is in front.
#[cfg(target_os = "macos")]
pub(crate) fn is_down(key: Key) -> bool {
    #[link(name = "CoreGraphics", kind = "framework")]
    unsafe extern "C" {
        fn CGEventSourceKeyState(state: i32, key: u16) -> bool;
        fn CGEventSourceButtonState(state: i32, button: u32) -> bool;
    }
    /// What the hardware says.
    const HARDWARE: i32 = 1;
    match key.macos().checked_sub(1000) {
        // SAFETY: only reads the state of a button.
        Some(button) => unsafe { CGEventSourceButtonState(HARDWARE, button.into()) },
        // SAFETY: only reads the state of a key.
        None => unsafe { CGEventSourceKeyState(HARDWARE, key.macos()) },
    }
}

/// Nobody knows here.
#[cfg(not(any(windows, target_os = "macos")))]
pub(crate) fn is_down(_key: Key) -> bool {
    false
}

#[cfg(test)]
mod tests {
    use std::collections::HashSet;

    use super::*;

    #[test]
    fn every_key_is_somewhere_else() {
        let count = |codes: HashSet<u32>| assert_eq!(codes.len(), Key::ALL.len());
        count(Key::ALL.iter().map(|key| key.windows()).collect());
        count(Key::ALL.iter().map(|key| key.macos().into()).collect());
        let labels: HashSet<_> = Key::ALL.iter().map(|key| key.label()).collect();
        assert_eq!(labels.len(), Key::ALL.len());
        assert!(Key::ALL.iter().all(|key| key.windows() < VIRTUAL + 256));
    }

    #[test]
    fn keys_are_found_by_their_name() {
        for key in Key::ALL {
            assert_eq!(Key::from_name(&format!("{key:?}")), Some(*key));
        }
        assert_eq!(Key::from_name("Escape"), None);
    }

    #[cfg(windows)]
    #[test]
    fn nobody_holds_the_last_function_key() {
        assert!(!is_down(Key::F20));
    }
}
