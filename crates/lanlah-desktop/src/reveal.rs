//! Shows where a file lies, in the application that the system has for looking at files.

use std::io;
use std::path::Path;

/// Opens the folder that something is in, and selects it there.
///
/// This may take a moment. On Linux it needs a thread of Tokio that is allowed to wait.
///
/// # Errors
///
/// Fails if it is not there, or if nothing on this system can show it.
pub fn reveal(path: &Path) -> io::Result<()> {
    // Nobody else knows which folder this program works in.
    let path = std::path::absolute(path)?;
    path.symlink_metadata()?;
    system::reveal(&path)
}

#[cfg(windows)]
mod system {
    use std::io;
    use std::os::windows::ffi::OsStrExt;
    use std::path::Path;
    use std::ptr::null;

    use windows_sys::Win32::System::Com::{
        COINIT_APARTMENTTHREADED, COINIT_DISABLE_OLE1DDE, CoInitializeEx, CoUninitialize,
    };
    use windows_sys::Win32::UI::Shell::{ILCreateFromPathW, ILFree, SHOpenFolderAndSelectItems};

    pub(super) fn reveal(path: &Path) -> io::Result<()> {
        // A new thread, because every thread can only be prepared in one way.
        let asked = std::thread::scope(|scope| scope.spawn(|| ask(path)).join());
        asked.unwrap_or_else(|_panic| Err(io::Error::other("the system was not asked")))
    }

    fn check(code: i32) -> io::Result<()> {
        if code < 0 {
            Err(io::Error::from_raw_os_error(code))
        } else {
            Ok(())
        }
    }

    fn ask(path: &Path) -> io::Result<()> {
        let path: Vec<u16> = path.as_os_str().encode_wide().chain([0]).collect();
        let how = COINIT_APARTMENTTHREADED | COINIT_DISABLE_OLE1DDE;
        // SAFETY: This is a new thread, and whatever is opened here is closed again.
        check(unsafe { CoInitializeEx(null(), how as u32) })?;
        // SAFETY: It is a path with a zero at its end.
        let item = unsafe { ILCreateFromPathW(path.as_ptr()) };
        let shown = if item.is_null() {
            Err(io::ErrorKind::NotFound.into())
        } else {
            // SAFETY: The item is a real one. Without a list of others, it is selected itself.
            check(unsafe { SHOpenFolderAndSelectItems(item, 0, null(), 0) })
        };
        // SAFETY: Nobody uses the item any more, and nothing is a fine item as well.
        unsafe { ILFree(item) };
        // SAFETY: It belongs to the call above.
        unsafe { CoUninitialize() };
        shown
    }
}

#[cfg(target_os = "macos")]
mod system {
    use std::io;
    use std::path::Path;
    use std::process::{Command, Stdio};

    pub(super) fn reveal(path: &Path) -> io::Result<()> {
        let mut open = Command::new("/usr/bin/open");
        let open = open.arg("-R").arg(path).stdin(Stdio::null());
        let told = open.output()?;
        if told.status.success() {
            return Ok(());
        }
        let trouble = String::from_utf8_lossy(&told.stderr);
        Err(io::Error::other(trouble.trim().to_owned()))
    }
}

#[cfg(target_os = "linux")]
mod system {
    use std::fmt::Write as _;
    use std::io;
    use std::os::unix::ffi::OsStrExt;
    use std::path::Path;
    use std::time::Duration;

    use tokio::runtime::Handle;
    use tokio::time::timeout;
    use zbus::{Connection, Proxy};

    const NAME: &str = "org.freedesktop.FileManager1";
    const PLACE: &str = "/org/freedesktop/FileManager1";
    /// Whoever shows files may have to start first.
    const PATIENCE: Duration = Duration::from_secs(15);

    pub(super) fn reveal(path: &Path) -> io::Result<()> {
        let runtime = Handle::try_current().map_err(io::Error::other)?;
        let asked = runtime.block_on(async { timeout(PATIENCE, ask(path)).await });
        asked?.map_err(io::Error::other)
    }

    async fn ask(path: &Path) -> zbus::Result<()> {
        let connection = Connection::session().await?;
        let files = Proxy::new(&connection, NAME, PLACE, NAME).await?;
        files.call("ShowItems", &(vec![address(path)], "")).await
    }

    /// The address of a file. Whatever could mean something else in there is written as numbers.
    pub(super) fn address(path: &Path) -> String {
        let path = path.as_os_str().as_bytes();
        let mut address = String::with_capacity(path.len() + 7);
        address.push_str("file://");
        for byte in path {
            if byte.is_ascii_alphanumeric() || b"/-_.~".contains(byte) {
                address.push((*byte).into());
            } else {
                // Writing to a string never fails.
                let _ = write!(address, "%{byte:02X}");
            }
        }
        address
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_is_not_there_cannot_be_shown() {
        let folder = tempfile::tempdir().unwrap();
        let error = reveal(&folder.path().join("nothing")).unwrap_err();
        assert_eq!(error.kind(), io::ErrorKind::NotFound);
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn every_name_becomes_an_address() {
        let address = system::address(Path::new("/home/rayan/قهوة #1 100%.txt"));
        let expected = "file:///home/rayan/%D9%82%D9%87%D9%88%D8%A9%20%231%20100%25.txt";
        assert_eq!(address, expected);
    }
}
