//! What every system does in its own way.

use std::fs::File;
use std::io;
use std::path::Path;

/// Reads exactly as many bytes as fit into `buffer`, from somewhere in the middle.
pub(crate) fn read_at(file: &File, buffer: &mut [u8], offset: u64) -> io::Result<()> {
    #[cfg(unix)]
    {
        std::os::unix::fs::FileExt::read_exact_at(file, buffer, offset)
    }
    #[cfg(windows)]
    {
        use std::os::windows::fs::FileExt;

        let mut done = 0;
        while done < buffer.len() {
            match file.seek_read(&mut buffer[done..], offset + done as u64) {
                Ok(0) => return Err(io::ErrorKind::UnexpectedEof.into()),
                Ok(count) => done += count,
                Err(error) if error.kind() == io::ErrorKind::Interrupted => {}
                Err(error) => return Err(error),
            }
        }
        Ok(())
    }
}

/// Writes all of `content` somewhere into the middle.
pub(crate) fn write_at(file: &File, content: &[u8], offset: u64) -> io::Result<()> {
    #[cfg(unix)]
    {
        std::os::unix::fs::FileExt::write_all_at(file, content, offset)
    }
    #[cfg(windows)]
    {
        use std::os::windows::fs::FileExt;

        let mut done = 0;
        while done < content.len() {
            match file.seek_write(&content[done..], offset + done as u64) {
                Ok(0) => return Err(io::ErrorKind::WriteZero.into()),
                Ok(count) => done += count,
                Err(error) if error.kind() == io::ErrorKind::Interrupted => {}
                Err(error) => return Err(error),
            }
        }
        Ok(())
    }
}

/// Lets a file have holes, or fills its last ones. Without them, Windows writes zeros up to
/// wherever something is written first. The other systems do it by themselves.
pub(crate) fn allow_holes(file: &File, is_allowed: bool) {
    #[cfg(windows)]
    {
        use std::os::windows::io::AsRawHandle;

        use windows_sys::Win32::System::IO::DeviceIoControl;
        use windows_sys::Win32::System::Ioctl::{FILE_SET_SPARSE_BUFFER, FSCTL_SET_SPARSE};

        let wish = FILE_SET_SPARSE_BUFFER {
            SetSparse: is_allowed.into(),
        };
        let mut returned = 0;
        // SAFETY: the file is open, and the buffer has the size that is passed along.
        let is_done = unsafe {
            DeviceIoControl(
                file.as_raw_handle(),
                FSCTL_SET_SPARSE,
                (&raw const wish).cast(),
                size_of_val(&wish) as u32,
                std::ptr::null_mut(),
                0,
                &raw mut returned,
                std::ptr::null_mut(),
            )
        };
        if is_done == 0 {
            // Disks for cameras and the like do not have that.
            let error = io::Error::last_os_error();
            tracing::debug!(%error, is_allowed, "holes could not be allowed or filled");
        }
    }
    #[cfg(not(windows))]
    let _ = (file, is_allowed);
}

/// Tells the system that a file comes from somebody else, so that it asks before it starts
/// a program or opens a document that can do harm.
pub(crate) fn mark_as_foreign(path: &Path) {
    // On macOS, the system does that itself for everything LANlah creates, see
    // `LSFileQuarantineEnabled` in Info.plist.
    #[cfg(windows)]
    {
        // The zone of the internet.
        const MARK: &str = "[ZoneTransfer]\r\nZoneId=3\r\n";
        let mut stream = std::ffi::OsString::from(path);
        stream.push(":Zone.Identifier");
        if let Err(error) = std::fs::write(stream, MARK) {
            tracing::debug!(%error, "a file could not be marked as foreign");
        }
    }
    #[cfg(not(windows))]
    let _ = path;
}

/// Lets a file be started like a program, where that is a property of files.
pub(crate) fn make_program(file: &File) {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;

        let change = file.metadata().and_then(|metadata| {
            let mut permissions = metadata.permissions();
            // Whoever may read it may start it.
            let mode = permissions.mode();
            permissions.set_mode(mode | (mode & 0o444) >> 2);
            file.set_permissions(permissions)
        });
        if let Err(error) = change {
            tracing::debug!(%error, "a file does not become a program");
        }
    }
    #[cfg(not(unix))]
    let _ = file;
}

/// Whether a file can be started like a program, where that is a property of files.
pub(crate) fn is_program(metadata: &std::fs::Metadata) -> bool {
    #[cfg(unix)]
    {
        std::os::unix::fs::PermissionsExt::mode(&metadata.permissions()) & 0o100 != 0
    }
    #[cfg(not(unix))]
    {
        let _ = metadata;
        false
    }
}

/// How many more bytes fit on the disk that a folder is on, or `None` if nobody knows. The
/// folder does not have to exist yet.
#[must_use]
pub fn free_space(folder: &Path) -> Option<u64> {
    let folder = folder.ancestors().find(|folder| folder.is_dir())?;
    #[cfg(windows)]
    {
        use std::os::windows::ffi::OsStrExt;

        use windows_sys::Win32::Storage::FileSystem::GetDiskFreeSpaceExW;

        let mut path: Vec<u16> = folder.as_os_str().encode_wide().collect();
        path.push(0);
        let mut free = 0;
        // SAFETY: the path ends with a zero, and the other pointers may be missing.
        let is_known = unsafe {
            GetDiskFreeSpaceExW(
                path.as_ptr(),
                &raw mut free,
                std::ptr::null_mut(),
                std::ptr::null_mut(),
            )
        };
        (is_known != 0).then_some(free)
    }
    #[cfg(unix)]
    {
        use std::os::unix::ffi::OsStrExt;

        let path = std::ffi::CString::new(folder.as_os_str().as_bytes()).ok()?;
        // SAFETY: a structure of numbers may be zero.
        let mut found: libc::statvfs = unsafe { std::mem::zeroed() };
        // SAFETY: the path ends with a zero, and the structure is there for the answer.
        let result = unsafe { libc::statvfs(path.as_ptr(), &raw mut found) };
        #[expect(
            clippy::allow_attributes,
            reason = "whether this is necessary depends on the system"
        )]
        #[allow(clippy::useless_conversion, reason = "the types depend on the system")]
        let bytes = u64::from(found.f_bavail).saturating_mul(u64::from(found.f_frsize));
        (result == 0).then_some(bytes)
    }
}

/// Asks the system to let other threads go first, so that reading a large file does not
/// disturb a voice or a game.
pub fn step_back() {
    #[cfg(windows)]
    {
        use windows_sys::Win32::System::Threading::{
            GetCurrentThread, SetThreadPriority, THREAD_PRIORITY_BELOW_NORMAL,
        };
        // SAFETY: the handle of the current thread is always valid.
        let is_done =
            unsafe { SetThreadPriority(GetCurrentThread(), THREAD_PRIORITY_BELOW_NORMAL) };
        if is_done == 0 {
            tracing::debug!("a thread for files keeps its priority");
        }
    }
    #[cfg(target_os = "macos")]
    // SAFETY: only changes a property of the current thread.
    unsafe {
        libc::pthread_set_qos_class_self_np(libc::qos_class_t::QOS_CLASS_UTILITY, 0);
    }
    #[cfg(target_os = "linux")]
    // SAFETY: only changes a property of the current thread, which is what 0 stands for.
    unsafe {
        libc::setpriority(libc::PRIO_PROCESS, 0, 10);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn there_is_some_space_somewhere() {
        let folder = tempfile::tempdir().unwrap();
        let space = free_space(folder.path()).unwrap();
        assert!(space > 1_000_000, "{space}");
        assert!(free_space(&folder.path().join("not").join("there")).is_some());
    }

    /// Bytes that a file takes on the disk.
    fn weight(file: &File) -> u64 {
        #[cfg(unix)]
        {
            std::os::unix::fs::MetadataExt::blocks(&file.metadata().unwrap()) * 512
        }
        #[cfg(windows)]
        {
            use std::os::windows::io::AsRawHandle;

            use windows_sys::Win32::Storage::FileSystem::{
                FILE_STANDARD_INFO, FileStandardInfo, GetFileInformationByHandleEx,
            };

            let mut found = FILE_STANDARD_INFO::default();
            // SAFETY: the file is open, and the buffer has the size that is passed along.
            let is_known = unsafe {
                GetFileInformationByHandleEx(
                    file.as_raw_handle(),
                    FileStandardInfo,
                    (&raw mut found).cast(),
                    size_of_val(&found) as u32,
                )
            };
            assert_ne!(is_known, 0);
            found.AllocationSize as u64
        }
    }

    #[test]
    fn a_file_can_grow_from_its_end() {
        const SIZE: u64 = 100_000_000;

        let folder = tempfile::tempdir().unwrap();
        let mut options = File::options();
        options.read(true).write(true).create_new(true);
        let file = options.open(folder.path().join("large")).unwrap();
        allow_holes(&file, true);
        file.set_len(SIZE).unwrap();
        write_at(&file, b"the end", SIZE - 7).unwrap();
        let mut found = [0; 7];
        read_at(&file, &mut found, SIZE - 7).unwrap();
        assert_eq!(&found, b"the end");
        read_at(&file, &mut found, SIZE / 2).unwrap();
        assert_eq!(found, [0; 7]);
        assert!(read_at(&file, &mut found, SIZE - 6).is_err());
        let weight = weight(&file);
        assert!(weight < SIZE / 10, "{weight} bytes were written");
    }

    #[cfg(windows)]
    #[test]
    fn windows_knows_that_a_file_is_foreign() {
        let folder = tempfile::tempdir().unwrap();
        let path = folder.path().join("setup.exe");
        std::fs::write(&path, "MZ").unwrap();
        mark_as_foreign(&path);
        let mark = std::fs::read_to_string(folder.path().join("setup.exe:Zone.Identifier"));
        assert!(mark.unwrap().contains("ZoneId=3"));
        assert_eq!(std::fs::read(&path).unwrap(), b"MZ");
    }
}
