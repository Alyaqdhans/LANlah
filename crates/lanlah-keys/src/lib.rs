//! Which keys are held, whatever is in front.
//!
//! A key has to work while a game is in front, and the game has to notice it as well. So
//! instead of asking for messages about pressed keys, LANlah asks the system again and again
//! whether the keys that the user has chosen are down. No other key is ever looked at.
//!
//! On Wayland, nobody may ask that. The desktop itself listens to the keys there, after the
//! user has agreed to it, see [`Portal`].

mod chord;
mod key;
#[cfg(target_os = "linux")]
mod portal;
mod watch;

#[cfg_attr(windows, path = "system/windows.rs")]
#[cfg_attr(target_os = "macos", path = "system/macos.rs")]
#[cfg_attr(target_os = "linux", path = "system/linux.rs")]
mod system;

pub use crate::chord::{Chord, Modifiers, NotAChord};
pub use crate::key::Key;
#[cfg(target_os = "linux")]
pub use crate::portal::{News, Portal, Wish};
pub use crate::watch::Watch;

/// From where keys can be heard.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Reach {
    /// Whatever is in front.
    Everywhere,
    /// Whatever is in front, if the desktop and the user agree to it.
    Asking,
    /// Only while the own window is in front.
    Here,
}

/// From where keys can be heard on this system.
#[must_use]
pub fn reach() -> Reach {
    system::reach()
}

/// Whether some keys are held together right now. Always `false` where nobody can say that.
#[must_use]
pub fn is_held(chord: Chord) -> bool {
    let mut modifiers = chord.modifiers.iter();
    modifiers.all(system::is_modifier_down) && system::is_down(chord.key)
}
