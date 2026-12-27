//! Bringing a window to the front where nobody may simply do that.
//!
//! On Wayland, a window only gets the attention of the user if they have just done something
//! that leads there. Whatever they have pressed or started gets a token as proof, and with
//! that, the desktop lets a window come to the front. Everywhere else, there is no need for it.

use raw_window_handle::{HasDisplayHandle, HasWindowHandle};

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
        if let (RawDisplayHandle::Wayland(display), RawWindowHandle::Wayland(window)) =
            (display, window)
            && let Err(error) = show(display.display.as_ptr(), window.surface.as_ptr(), token)
        {
            tracing::debug!(%error, "the desktop does not want to see a token");
        }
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
