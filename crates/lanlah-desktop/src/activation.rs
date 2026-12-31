//! Bringing a window to the front where nobody may simply do that.
//!
//! On Wayland, a window only gets the attention of the user if they have just done something
//! that leads there. Whatever they have pressed or started gets a token as proof, and with
//! that, the desktop lets a window come to the front.
//!
//! Desktops on Linux also give one to every program that they start. As long as nobody has shown
//! it, the pointer says that something is on its way. That goes for X11 as well, where nobody
//! needs it for anything else.

use raw_window_handle::{HasDisplayHandle, HasWindowHandle};

/// What the desktop has given to this program when it was started.
#[must_use]
pub fn token() -> crate::Token {
    let token = |name| std::env::var(name).ok().filter(|token| !token.is_empty());
    token("XDG_ACTIVATION_TOKEN").or_else(|| token("DESKTOP_STARTUP_ID"))
}

/// Shows a token to the desktop, so that it lets a window come to the front. Has to be called on
/// the thread of the window.
pub fn activate(window: &(impl HasWindowHandle + HasDisplayHandle + ?Sized), token: &str) {
    let (Ok(surface), Ok(display)) = (window.window_handle(), window.display_handle()) else {
        return;
    };
    system::activate(display.as_raw(), surface.as_raw(), token);
}

#[cfg(target_os = "linux")]
mod system {
    use raw_window_handle::{RawDisplayHandle, RawWindowHandle};
    use wayland_backend::client::{Backend, ObjectId};
    use wayland_client::globals::{GlobalListContents, registry_queue_init};
    use wayland_client::protocol::wl_registry::{self, WlRegistry};
    use wayland_client::protocol::wl_surface::WlSurface;
    use wayland_client::{Connection, Dispatch, Proxy, QueueHandle};
    use wayland_protocols::xdg::activation::v1::client::xdg_activation_v1::{
        self, XdgActivationV1,
    };
    use x11rb::connection::Connection as _;
    use x11rb::protocol::xproto::{
        ClientMessageEvent, ConnectionExt as _, CreateWindowAux, EventMask, WindowClass,
    };
    use x11rb::wrapper::ConnectionExt as _;

    /// How many bytes go into one message on X11.
    const PART: usize = 20;

    /// Hears what the desktop says, which is nothing.
    struct Nobody;

    impl Dispatch<WlRegistry, GlobalListContents> for Nobody {
        fn event(
            _state: &mut Self,
            _proxy: &WlRegistry,
            _event: wl_registry::Event,
            _data: &GlobalListContents,
            _conn: &Connection,
            _qhandle: &QueueHandle<Self>,
        ) {
        }
    }

    impl Dispatch<XdgActivationV1, ()> for Nobody {
        fn event(
            _state: &mut Self,
            _proxy: &XdgActivationV1,
            _event: xdg_activation_v1::Event,
            _data: &(),
            _conn: &Connection,
            _qhandle: &QueueHandle<Self>,
        ) {
        }
    }

    pub(super) fn activate(display: RawDisplayHandle, window: RawWindowHandle, token: &str) {
        let shown = match (display, window) {
            (RawDisplayHandle::Wayland(display), RawWindowHandle::Wayland(window)) => {
                show(display.display.as_ptr(), window.surface.as_ptr(), token)
            }
            (_, RawWindowHandle::Xlib(_) | RawWindowHandle::Xcb(_)) => arrive(token),
            _ => return,
        };
        if let Err(error) = shown {
            tracing::debug!(%error, "the desktop does not want to see a token");
        }
    }

    /// Tells everybody on X11 that whatever was started with this token is there now, in the words
    /// of the startup notification protocol of freedesktop.org.
    fn arrive(token: &str) -> Result<(), Box<dyn std::error::Error>> {
        let (connection, screen) = x11rb::connect(None)?;
        let root = connection.setup().roots[screen].root;
        let atom = |name: &[u8]| connection.intern_atom(false, name);
        let (first, next) = (
            atom(b"_NET_STARTUP_INFO_BEGIN")?,
            atom(b"_NET_STARTUP_INFO")?,
        );
        let (first, next) = (first.reply()?.atom, next.reply()?.atom);
        // It only says who is talking, and nobody ever sees it.
        let own = connection.generate_id()?;
        connection.create_window(
            x11rb::COPY_DEPTH_FROM_PARENT,
            own,
            root,
            -100,
            -100,
            1,
            1,
            0,
            WindowClass::INPUT_OUTPUT,
            x11rb::COPY_FROM_PARENT,
            &CreateWindowAux::new().override_redirect(1),
        )?;
        for (index, part) in farewell(token).chunks(PART).enumerate() {
            let mut data = [0; PART];
            data[..part.len()].copy_from_slice(part);
            let kind = if index == 0 { first } else { next };
            let event = ClientMessageEvent::new(8, own, kind, data);
            connection.send_event(false, root, EventMask::PROPERTY_CHANGE, event)?;
        }
        connection.destroy_window(own)?;
        connection.sync()?;
        Ok(())
    }

    /// Says that a token is not needed any more. It ends with a zero.
    pub(super) fn farewell(token: &str) -> Vec<u8> {
        let mut text = String::from("remove: ID=\"");
        for letter in token.chars() {
            if matches!(letter, '"' | '\\') {
                text.push('\\');
            }
            text.push(letter);
        }
        text.push_str("\"\0");
        text.into_bytes()
    }

    fn show(
        display: *mut std::ffi::c_void,
        surface: *mut std::ffi::c_void,
        token: &str,
    ) -> Result<(), Box<dyn std::error::Error>> {
        // SAFETY: The window is open, so its connection exists, and this does not close it.
        let backend = unsafe { Backend::from_foreign_display(display.cast()) };
        let connection = Connection::from_backend(backend);
        // SAFETY: The window is open, and this is its surface.
        let surface = unsafe { ObjectId::from_ptr(WlSurface::interface(), surface.cast()) }?;
        let surface = WlSurface::from_id(&connection, surface)?;
        let (globals, queue) = registry_queue_init::<Nobody>(&connection)?;
        let activation: XdgActivationV1 = globals.bind(&queue.handle(), 1..=1, ())?;
        activation.activate(token.to_owned(), &surface);
        activation.destroy();
        connection.flush()?;
        Ok(())
    }
}

#[cfg(not(target_os = "linux"))]
mod system {
    use raw_window_handle::{RawDisplayHandle, RawWindowHandle};

    pub(super) const fn activate(
        _display: RawDisplayHandle,
        _window: RawWindowHandle,
        _token: &str,
    ) {
    }
}

#[cfg(all(test, target_os = "linux"))]
mod tests {
    use super::system::farewell;

    #[test]
    fn a_token_is_given_back_in_the_words_that_desktops_know() {
        assert_eq!(farewell("a_TIME12"), b"remove: ID=\"a_TIME12\"\0");
        assert_eq!(farewell(r#"x"y\z"#), b"remove: ID=\"x\\\"y\\\\z\"\0");
    }
}
