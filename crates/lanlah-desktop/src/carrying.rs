//! Files that somebody carries over the window, and lets go there.
//!
//! On Windows, macOS and X11, whoever has opened the window says when that happens. On Wayland,
//! winit has only learned it in versions that iced does not use yet. So this listens for itself,
//! next to it, on the same connection.

#[cfg(unix)]
use std::ffi::OsString;
use std::path::PathBuf;

use raw_window_handle::HasDisplayHandle;

/// What somebody does above the window with files that they carry.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Carrying {
    /// They are above it.
    Above,
    /// They have gone somewhere else.
    Gone,
    /// They have let go of this one.
    Dropped(PathBuf),
}

/// Listens until this is dropped, which has to happen before the connection of the window is
/// closed.
#[derive(Debug)]
pub struct Watch {
    /// It listens for as long as it is there.
    _inner: system::Watch,
}

impl Watch {
    /// Begins to listen, and says what happens until `say` returns `false`. Nothing where
    /// somebody else does that already.
    ///
    /// Some desktops only tell the last one who has begun to listen on a connection. So this has
    /// to happen again with every window, because the library for windows also listens.
    pub fn begin(
        window: &(impl HasDisplayHandle + ?Sized),
        say: impl Fn(Carrying) -> bool + Send + 'static,
    ) -> Option<Self> {
        let display = window.display_handle().ok()?;
        let inner = system::Watch::begin(display.as_raw(), Box::new(say));
        inner.map(|inner| Self { _inner: inner })
    }
}

type Say = Box<dyn Fn(Carrying) -> bool + Send>;

/// The path of a file by its address, such as `file:///home/me/my%20notes.txt`. Nothing if it is on
/// another computer.
#[must_use]
pub fn path_of(address: &str) -> Option<PathBuf> {
    let rest = address.strip_prefix("file:")?;
    let path = match rest.strip_prefix("//") {
        Some(rest) => {
            let (computer, _) = rest.split_once('/')?;
            let is_here = computer.is_empty() || computer == "localhost" || is_own_name(computer);
            is_here.then(|| &rest[computer.len()..])?
        }
        None => rest,
    };
    let mut bytes = Vec::with_capacity(path.len());
    let mut rest = path.bytes();
    while let Some(byte) = rest.next() {
        if byte == b'%' {
            let digits = [rest.next()?, rest.next()?];
            let digits = std::str::from_utf8(&digits).ok()?;
            bytes.push(u8::from_str_radix(digits, 16).ok()?);
        } else {
            bytes.push(byte);
        }
    }
    // Names do not have to be text there.
    #[cfg(unix)]
    let path = PathBuf::from(<OsString as std::os::unix::ffi::OsStringExt>::from_vec(
        bytes,
    ));
    #[cfg(not(unix))]
    let path = PathBuf::from(String::from_utf8(bytes).ok()?);
    path.has_root().then_some(path)
}

/// Whether this is what this computer calls itself. Some programs say that as well.
fn is_own_name(name: &str) -> bool {
    std::fs::read_to_string("/proc/sys/kernel/hostname").is_ok_and(|own| own.trim() == name)
}

#[cfg(target_os = "linux")]
#[path = "carrying/wayland.rs"]
mod system;

#[cfg(not(target_os = "linux"))]
mod system {
    use raw_window_handle::RawDisplayHandle;

    #[derive(Debug)]
    pub(super) struct Watch;

    impl Watch {
        pub(super) fn begin(_display: RawDisplayHandle, _say: super::Say) -> Option<Self> {
            None
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn addresses_become_paths() {
        let path =
            |address| path_of(address).and_then(|path| path.into_os_string().into_string().ok());
        for (address, wanted) in [
            ("file:///home/me/my%20notes.txt", "/home/me/my notes.txt"),
            ("file://localhost/tmp/a", "/tmp/a"),
            ("file:/tmp/a", "/tmp/a"),
            ("file:///tmp/%D9%86%D8%B1%D8%AF.lanlah", "/tmp/نرد.lanlah"),
            ("file:///tmp/100%25", "/tmp/100%"),
        ] {
            assert_eq!(path(address).as_deref(), Some(wanted), "{address}");
        }
        for odd in [
            "https://example.org/a",
            "/home/me/a",
            "file://somewhere.else/tmp/a",
            "file:///tmp/%zz",
            "file:///tmp/%4",
            "file:relative",
            "file://",
            "",
        ] {
            assert_eq!(path(odd), None, "{odd}");
        }
        assert_eq!(path_of("file:///tmp/%ff").is_some(), cfg!(unix));
    }
}
