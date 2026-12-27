//! KDE paints the frames of all windows, and looks into a file for their colours. Everywhere
//! else, whoever opens a window also draws its frame, and knows how it should look.

use std::error::Error;
use std::ffi::{OsString, c_void};
use std::path::{Path, PathBuf};

use raw_window_handle::{RawDisplayHandle, RawWindowHandle};
use wayland_backend::client::{Backend, ObjectId};
use wayland_client::globals::{GlobalListContents, registry_queue_init};
use wayland_client::protocol::wl_registry::{self, WlRegistry};
use wayland_client::protocol::wl_surface::WlSurface;
use wayland_client::{Connection, Dispatch, Proxy, QueueHandle, delegate_noop};
use wayland_protocols_plasma::server_decoration_palette::client as palette;
use x11rb::protocol::xproto::{AtomEnum, ConnectionExt as _, PropMode};
use x11rb::wrapper::ConnectionExt as _;

use super::Shade;

/// Where KDE looks for the colours of a window on X11.
const PROPERTY: &[u8] = b"_KDE_NET_WM_COLOR_SCHEME";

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

type Manager = palette::org_kde_kwin_server_decoration_palette_manager::OrgKdeKwinServerDecorationPaletteManager;
type Palette = palette::org_kde_kwin_server_decoration_palette::OrgKdeKwinServerDecorationPalette;

delegate_noop!(Nobody: Manager);
delegate_noop!(Nobody: Palette);

/// The file with the colours of KDE's own theme, or nothing for those that the user has chosen.
fn file(shade: Shade, places: &[PathBuf]) -> Option<String> {
    if shade.is_usual {
        return Some(String::new());
    }
    let name = if shade.is_dark {
        "color-schemes/BreezeDark.colors"
    } else {
        "color-schemes/BreezeLight.colors"
    };
    let mut files = places.iter().map(|place| place.join(name));
    let file = files.find(|file| file.is_file())?;
    file.into_os_string().into_string().ok()
}

/// Where desktops keep such things.
fn places() -> Vec<PathBuf> {
    let own = std::env::var_os("XDG_DATA_HOME").map(PathBuf::from);
    let own = own.or_else(|| Some(Path::new(&std::env::var_os("HOME")?).join(".local/share")));
    let all = std::env::var_os("XDG_DATA_DIRS").filter(|all| !all.is_empty());
    let all = all.unwrap_or_else(|| OsString::from("/usr/local/share:/usr/share"));
    own.into_iter().chain(std::env::split_paths(&all)).collect()
}

pub(super) fn dye(shade: Shade, display: RawDisplayHandle, window: RawWindowHandle) {
    let Some(file) = file(shade, &places()) else {
        return;
    };
    let done = match (display, window) {
        (RawDisplayHandle::Wayland(display), RawWindowHandle::Wayland(window)) => {
            ask(display.display.as_ptr(), window.surface.as_ptr(), file)
        }
        (_, RawWindowHandle::Xlib(window)) => mark(window.window as u32, &file),
        (_, RawWindowHandle::Xcb(window)) => mark(window.window.get(), &file),
        _ => return,
    };
    if let Err(error) = done {
        tracing::debug!(%error, "the desktop does not choose the colours of frames");
    }
}

/// Asks on Wayland.
fn ask(display: *mut c_void, surface: *mut c_void, file: String) -> Result<(), Box<dyn Error>> {
    // SAFETY: The window is open, so its connection exists, and this does not close it.
    let backend = unsafe { Backend::from_foreign_display(display.cast()) };
    let connection = Connection::from_backend(backend);
    // SAFETY: The window is open, and this is its surface.
    let surface = unsafe { ObjectId::from_ptr(WlSurface::interface(), surface.cast()) }?;
    let surface = WlSurface::from_id(&connection, surface)?;
    let (globals, queue) = registry_queue_init::<Nobody>(&connection)?;
    let manager: Manager = globals.bind(&queue.handle(), 1..=1, ())?;
    // The colours stay as long as nobody releases this.
    let palette = manager.create(&surface, &queue.handle(), ());
    palette.set_palette(file);
    connection.flush()?;
    Ok(())
}

/// Leaves a note at the window on X11.
fn mark(window: u32, file: &str) -> Result<(), Box<dyn Error>> {
    let (connection, _) = x11rb::connect(None)?;
    let property = connection.intern_atom(false, PROPERTY)?.reply()?.atom;
    if file.is_empty() {
        connection.delete_property(window, property)?.check()?;
    } else {
        let text = AtomEnum::STRING;
        let file = file.as_bytes();
        let change = connection.change_property8(PropMode::REPLACE, window, property, text, file);
        change?.check()?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_colours_are_where_kde_keeps_them() {
        let empty = tempfile::tempdir().unwrap();
        let full = tempfile::tempdir().unwrap();
        let schemes = full.path().join("color-schemes");
        std::fs::create_dir(&schemes).unwrap();
        std::fs::write(schemes.join("BreezeDark.colors"), "").unwrap();
        let places = [empty.path().to_owned(), full.path().to_owned()];
        let look = |is_dark, is_usual| file(Shade { is_dark, is_usual }, &places);
        let dark = schemes.join("BreezeDark.colors");
        assert_eq!(look(true, false).as_deref(), dark.to_str());
        // There is none for the day here, so everything stays as it is.
        assert_eq!(look(false, false), None);
        // The user has chosen, and KDE knows what.
        assert_eq!(look(true, true).as_deref(), Some(""));
    }
}
