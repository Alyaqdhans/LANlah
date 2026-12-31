//! What a desktop offers besides a window.
//!
//! Every system has its own way for each of these things. What they have in common is
//! here, and nothing of it depends on how the window is drawn.

mod activation;
mod autostart;
mod badge;
mod carrying;
mod curfew;
#[cfg(target_os = "linux")]
mod daylight;
#[cfg(target_os = "macos")]
mod dock;
mod door;
#[cfg(windows)]
mod float;
mod installed;
mod load;
mod notices;
mod placement;
#[cfg(windows)]
mod registry;
mod reveal;
mod shade;
mod sight;
#[cfg(windows)]
mod traces;
mod tray;

pub use crate::activation::{activate, token};
pub use crate::autostart::Autostart;
pub use crate::badge::wear;
pub use crate::carrying::{Carrying, Watch, path_of};
pub use crate::curfew::{Curfew, come_back};
#[cfg(target_os = "linux")]
pub use crate::daylight::daylight;
#[cfg(target_os = "macos")]
pub use crate::dock::watch_dock;
pub use crate::door::{Door, Hatch, Knock, Line, ask_to_quit, come_in, hand_over, knock};
#[cfg(windows)]
pub use crate::float::{Area, Float, Screen, Veil, is_dark, starts_small};
pub use crate::installed::{Installed, bundle, image, installed, tool};
pub use crate::load::Load;
pub use crate::notices::{Answer, Button, Herald, Notice, Reply, Urgency};
pub use crate::placement::{Placement, put_away};
pub use crate::reveal::reveal;
pub use crate::shade::Shade;
pub use crate::sight::is_hidden;
pub use crate::tray::{Face, Item, Picture, Touch, Tray};

/// What a desktop gives to whoever may bring a window to the front. Only some of them do, and
/// the others do not need it.
pub type Token = Option<String>;

/// Takes back what this program has told the system: that it starts together with the computer,
/// and, on Windows, whose notifications these are. Windows also forgets what it has written down
/// about it by itself. That is for whoever removes it.
///
/// # Errors
///
/// Fails when the system does not allow it.
pub fn unregister() -> std::io::Result<()> {
    let withdrawn = Autostart::new([""; 0]).and_then(|autostart| autostart.withdraw());
    notices::forget().and(withdrawn)
}

/// Removes what the system has written down when this program crashed.
///
/// # Errors
///
/// Fails when the system does not allow it.
pub fn forget_crashes() -> std::io::Result<()> {
    #[cfg(windows)]
    if let Some(local) = std::env::var_os("LOCALAPPDATA") {
        traces::remove_reports(&std::env::current_exe()?, local.as_ref())?;
    }
    Ok(())
}

/// Text inside of XML. Whatever cannot be there is left out.
#[cfg_attr(
    target_os = "macos",
    expect(dead_code, reason = "nothing wants XML there")
)]
fn escaped(text: &str) -> String {
    let mut escaped = String::with_capacity(text.len());
    for letter in text.chars() {
        match letter {
            '&' => escaped.push_str("&amp;"),
            '<' => escaped.push_str("&lt;"),
            '>' => escaped.push_str("&gt;"),
            '"' => escaped.push_str("&quot;"),
            '\n' => escaped.push('\n'),
            letter if letter.is_control() || matches!(letter, '\u{fffe}' | '\u{ffff}') => {}
            letter => escaped.push(letter),
        }
    }
    escaped
}
