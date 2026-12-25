//! Memory that is shared with another process.

use std::io;
use std::os::fd::{AsRawFd, FromRawFd, OwnedFd};
use std::ptr::NonNull;

/// Memory that another process writes to, whenever it is asked to.
pub(super) struct Memory {
    data: NonNull<u8>,
    length: usize,
    file: OwnedFd,
}

impl Memory {
    pub(super) fn new(length: usize) -> io::Result<Self> {
        let length = length.max(1);
        // SAFETY: Plain calls. The file is new and belongs to nobody else, and it
        // is as long as the memory that stands for it.
        unsafe {
            let file = libc::memfd_create(c"lanlah".as_ptr(), libc::MFD_CLOEXEC);
            if file < 0 {
                return Err(io::Error::last_os_error());
            }
            let file = OwnedFd::from_raw_fd(file);
            if libc::ftruncate(file.as_raw_fd(), length as libc::off_t) < 0 {
                return Err(io::Error::last_os_error());
            }
            let data = libc::mmap(
                std::ptr::null_mut(),
                length,
                libc::PROT_READ | libc::PROT_WRITE,
                libc::MAP_SHARED,
                file.as_raw_fd(),
                0,
            );
            if data == libc::MAP_FAILED {
                return Err(io::Error::last_os_error());
            }
            let data = NonNull::new(data.cast()).ok_or_else(io::Error::last_os_error)?;
            Ok(Self { data, length, file })
        }
    }

    /// Where the other process finds it.
    pub(super) fn place(&self) -> io::Result<OwnedFd> {
        self.file.try_clone()
    }

    pub(super) const fn bytes(&self) -> &[u8] {
        // SAFETY: The memory exists as long as this, and all bytes are valid. The
        // other process only writes while we wait for it.
        unsafe { std::slice::from_raw_parts(self.data.as_ptr(), self.length) }
    }

    pub(super) const fn bytes_mut(&mut self) -> &mut [u8] {
        // SAFETY: As above.
        unsafe { std::slice::from_raw_parts_mut(self.data.as_ptr(), self.length) }
    }
}

impl Drop for Memory {
    fn drop(&mut self) {
        // SAFETY: It was made exactly like this, and nobody looks at it any more.
        unsafe { libc::munmap(self.data.as_ptr().cast(), self.length) };
    }
}
