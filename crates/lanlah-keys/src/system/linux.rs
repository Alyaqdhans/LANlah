//! X11 says it about every key at any time. On Wayland, only the desktop knows.

use std::sync::OnceLock;

use x11rb::connection::Connection;
use x11rb::protocol::xinput::ConnectionExt as _;
use x11rb::protocol::xproto::{ConnectionExt as _, Window};
use x11rb::rust_connection::RustConnection;

use crate::{Key, Modifiers, Reach};

/// The device that moves the pointer, together with all others that do.
const POINTER: u16 = 2;
/// How far the codes of X11 are from those of the kernel.
const OFFSET: u16 = 8;

/// A connection to X11, unless this is Wayland. There, X11 only hears what is typed into the
/// windows of other programs that use it.
fn screen() -> Option<&'static (RustConnection, Window)> {
    static SCREEN: OnceLock<Option<(RustConnection, Window)>> = OnceLock::new();

    let connect = || {
        if std::env::var_os("WAYLAND_DISPLAY").is_some_and(|name| !name.is_empty()) {
            return None;
        }
        let (connection, number) = x11rb::connect(None).ok()?;
        let root = connection.setup().roots.get(number)?.root;
        // Otherwise, there are only three buttons.
        let version = connection.xinput_xi_query_version(2, 2).ok()?;
        version.reply().ok()?;
        Some((connection, root))
    };
    SCREEN.get_or_init(connect).as_ref()
}

pub(crate) fn reach() -> Reach {
    if screen().is_some() {
        Reach::Everywhere
    } else {
        Reach::Asking
    }
}

/// Whether a key of the kernel is down.
fn is_code_down(code: u16) -> bool {
    let ask = || {
        let (connection, _) = screen()?;
        let reply = connection.query_keymap().ok()?.reply().ok()?;
        let code = usize::from(code + OFFSET);
        let byte = reply.keys.get(code / 8)?;
        Some(byte & (1 << (code % 8)) != 0)
    };
    ask().unwrap_or(false)
}

/// Whether a button of the mouse is down.
fn is_button_down(button: usize) -> bool {
    let ask = || {
        let (connection, root) = screen()?;
        let pointer = connection.xinput_xi_query_pointer(*root, POINTER);
        let reply = pointer.ok()?.reply().ok()?;
        let word = reply.buttons.get(button / 32)?;
        Some(word & (1 << (button % 32)) != 0)
    };
    ask().unwrap_or(false)
}

pub(crate) fn is_down(key: Key) -> bool {
    match key {
        Key::MouseMiddle => is_button_down(2),
        // Four to seven turn the wheel.
        Key::MouseBack => is_button_down(8),
        Key::MouseForward => is_button_down(9),
        key => is_code_down(key.kernel()),
    }
}

pub(crate) fn is_modifier_down(modifier: Modifiers) -> bool {
    let codes = match modifier {
        Modifiers::CONTROL => [29, 97],
        Modifiers::ALT => [56, 100],
        Modifiers::SHIFT => [42, 54],
        _ => [125, 126],
    };
    codes.into_iter().any(is_code_down)
}
