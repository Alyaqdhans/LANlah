//! The keys of a keyboard, and the buttons of a mouse.

use serde::{Deserialize, Serialize};

use crate::Modifiers;

/// Marks codes of Windows that are virtual keys instead of positions.
#[cfg(any(windows, test))]
pub(crate) const VIRTUAL: u32 = 0x1_0000;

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
                    Self::AltLeft if cfg!(target_os = "macos") => "Option",
                    Self::AltRight if cfg!(target_os = "macos") => "Right Option",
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
            #[cfg(any(windows, target_os = "linux", test))]
            pub(crate) const fn windows(self) -> u32 {
                match self {
                    $(Self::$name => $windows,)*
                }
            }

            /// Where macOS finds it. Buttons of the mouse start at 1000.
            #[cfg(any(target_os = "macos", test))]
            pub(crate) const fn macos(self) -> u16 {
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

impl Key {
    /// What it changes about others while it is held, if that is all it does.
    #[must_use]
    pub const fn modifier(self) -> Option<Modifiers> {
        match self {
            Self::ControlLeft | Self::ControlRight => Some(Modifiers::CONTROL),
            Self::AltLeft | Self::AltRight => Some(Modifiers::ALT),
            Self::ShiftLeft | Self::ShiftRight => Some(Modifiers::SHIFT),
            _ => None,
        }
    }
}

impl Default for Key {
    /// Does nothing by itself, and is far away from the keys to play with. Many Macs have no
    /// Ctrl on that side.
    fn default() -> Self {
        if cfg!(target_os = "macos") {
            Self::AltRight
        } else {
            Self::ControlRight
        }
    }
}

#[cfg(any(target_os = "linux", test))]
impl Key {
    /// Its code in the kernel of Linux, see `input-event-codes.h`. Buttons of the mouse have
    /// none here.
    pub(crate) const fn kernel(self) -> u16 {
        match self {
            Self::ControlRight => 97,
            Self::AltRight => 100,
            Self::Home => 102,
            Self::ArrowUp => 103,
            Self::PageUp => 104,
            Self::ArrowLeft => 105,
            Self::ArrowRight => 106,
            Self::End => 107,
            Self::ArrowDown => 108,
            Self::PageDown => 109,
            Self::Insert => 110,
            Self::Delete => 111,
            Self::F13 => 183,
            Self::F14 => 184,
            Self::F15 => 185,
            Self::F16 => 186,
            Self::F17 => 187,
            Self::F18 => 188,
            Self::F19 => 189,
            Self::F20 => 190,
            Self::Numpad0 => 82,
            Self::Numpad1 => 79,
            Self::Numpad2 => 80,
            Self::Numpad3 => 81,
            Self::Numpad4 => 75,
            Self::Numpad5 => 76,
            Self::Numpad6 => 77,
            Self::Numpad7 => 71,
            Self::Numpad8 => 72,
            Self::Numpad9 => 73,
            Self::NumpadMultiply => 55,
            Self::NumpadAdd => 78,
            Self::NumpadSubtract => 74,
            Self::NumpadDecimal => 83,
            Self::NumpadDivide => 98,
            Self::MouseMiddle | Self::MouseBack | Self::MouseForward => 0,
            // All others have the numbers they had on the first computers with Windows.
            other => other.windows() as u16,
        }
    }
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
        let codes: HashSet<_> = Key::ALL.iter().map(|key| key.kernel()).collect();
        // The buttons of the mouse are not among them.
        assert_eq!(codes.len(), Key::ALL.len() - 2);
        assert!(codes.iter().all(|code| *code < 256));
        assert_eq!((Key::KeyA.kernel(), Key::F12.kernel()), (30, 88));
    }

    #[test]
    fn keys_are_found_by_their_name() {
        for key in Key::ALL {
            assert_eq!(Key::from_name(&format!("{key:?}")), Some(*key));
        }
        assert_eq!(Key::from_name("Escape"), None);
    }

    #[test]
    fn nobody_holds_the_last_function_key() {
        assert!(!crate::is_held(Key::F20.into()));
    }
}
