//! Pictures the way macOS keeps them.

use std::ffi::c_void;
use std::fmt;
use std::ptr::NonNull;

use objc2_core_foundation::{CFDictionary, CFRetained, CFString, CFType};
use objc2_core_video::{
    CVPixelBuffer, CVPixelBufferCreate, CVPixelBufferGetBaseAddress,
    CVPixelBufferGetBaseAddressOfPlane, CVPixelBufferGetBytesPerRow,
    CVPixelBufferGetBytesPerRowOfPlane, CVPixelBufferGetHeight, CVPixelBufferGetHeightOfPlane,
    CVPixelBufferGetPlaneCount, CVPixelBufferGetWidth, CVPixelBufferLockBaseAddress,
    CVPixelBufferLockFlags, CVPixelBufferUnlockBaseAddress, kCVPixelBufferIOSurfacePropertiesKey,
    kCVPixelFormatType_32BGRA, kCVReturnSuccess,
};

use crate::codec::VideoError;
use crate::picture::{Pixels, Planes, Size};

/// A picture that all parts of macOS can use without copying it.
pub(crate) struct Surface(CFRetained<CVPixelBuffer>);

// SAFETY: Any thread may use it. Whoever wants to see the pixels has to lock it.
unsafe impl Send for Surface {}

impl fmt::Debug for Surface {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_tuple("Surface").field(&self.size()).finish()
    }
}

/// Gives a surface back to the graphics adapter.
struct Lock<'a>(&'a CVPixelBuffer, CVPixelBufferLockFlags);

impl<'a> Lock<'a> {
    fn new(buffer: &'a CVPixelBuffer, flags: CVPixelBufferLockFlags) -> Result<Self, VideoError> {
        // SAFETY: It is unlocked exactly once, in the same way.
        let result = unsafe { CVPixelBufferLockBaseAddress(buffer, flags) };
        if result == kCVReturnSuccess {
            Ok(Self(buffer, flags))
        } else {
            Err(VideoError::Broken(format!("a picture is locked: {result}")))
        }
    }
}

impl Drop for Lock<'_> {
    fn drop(&mut self) {
        // SAFETY: See above.
        unsafe { CVPixelBufferUnlockBaseAddress(self.0, self.1) };
    }
}

impl Surface {
    pub(crate) const fn new(buffer: CFRetained<CVPixelBuffer>) -> Self {
        Self(buffer)
    }

    /// Room for a picture from memory.
    pub(crate) fn empty(size: Size) -> Result<Self, VideoError> {
        let nothing = CFDictionary::<CFString, CFType>::empty();
        let mut buffer = std::ptr::null_mut();
        // SAFETY: Everything outlives the call, and what it makes belongs to us.
        unsafe {
            let wish = CFDictionary::<CFString, CFType>::from_slices(
                &[kCVPixelBufferIOSurfacePropertiesKey],
                &[nothing.as_opaque().as_ref()],
            );
            let result = CVPixelBufferCreate(
                None,
                size.width as usize,
                size.height as usize,
                kCVPixelFormatType_32BGRA,
                Some(wish.as_opaque()),
                NonNull::from(&mut buffer),
            );
            let buffer = NonNull::new(buffer);
            let failed = || VideoError::Broken(format!("no room for a picture: {result}"));
            Ok(Self(CFRetained::from_raw(buffer.ok_or_else(failed)?)))
        }
    }

    pub(crate) fn buffer(&self) -> &CVPixelBuffer {
        &self.0
    }

    pub(crate) fn size(&self) -> Size {
        let (width, height) = (
            CVPixelBufferGetWidth(&self.0),
            CVPixelBufferGetHeight(&self.0),
        );
        Size::new(width as u32, height as u32)
    }

    /// Lets `read` have a look at the picture.
    pub(crate) fn read<T>(&self, read: impl FnOnce(&Pixels<'_>) -> T) -> Result<T, VideoError> {
        let lock = Lock::new(&self.0, CVPixelBufferLockFlags::ReadOnly)?;
        let (size, stride) = (self.size(), CVPixelBufferGetBytesPerRow(lock.0));
        let data = CVPixelBufferGetBaseAddress(lock.0);
        // SAFETY: The memory stays where it is while it is locked, and nobody writes
        // to it.
        let data = unsafe { bytes(data, stride * size.height as usize)? };
        Ok(read(&Pixels { size, stride, data }))
    }

    /// Paints a picture of the same size over this one.
    pub(crate) fn fill(&self, pixels: &Pixels<'_>) -> Result<(), VideoError> {
        let lock = Lock::new(&self.0, CVPixelBufferLockFlags(0))?;
        let stride = CVPixelBufferGetBytesPerRow(lock.0);
        let height = self.size().height.min(pixels.size.height) as usize;
        let data = CVPixelBufferGetBaseAddress(lock.0).cast::<u8>();
        if data.is_null() {
            return Err(VideoError::Broken("a picture without pixels".to_owned()));
        }
        // SAFETY: As above, and nobody else uses it while it is locked for writing.
        let data = unsafe { std::slice::from_raw_parts_mut(data, stride * height) };
        for (number, target) in data.chunks_exact_mut(stride).enumerate() {
            let row = pixels.row(number);
            let length = row.len().min(stride);
            target[..length].copy_from_slice(&row[..length]);
        }
        Ok(())
    }

    /// Copies a picture that a decoder has made. It has brightness and colours apart.
    pub(crate) fn copy(&self, planes: &mut Planes) -> Result<(), VideoError> {
        let lock = Lock::new(&self.0, CVPixelBufferLockFlags::ReadOnly)?;
        if CVPixelBufferGetPlaneCount(lock.0) != 2 {
            return Err(VideoError::Broken("a strange picture".to_owned()));
        }
        let width = planes.size().width as usize;
        let (brightness, colour) = planes.split_mut();
        for (plane, target) in [brightness, colour].into_iter().enumerate() {
            let stride = CVPixelBufferGetBytesPerRowOfPlane(lock.0, plane);
            let height = CVPixelBufferGetHeightOfPlane(lock.0, plane);
            let data = CVPixelBufferGetBaseAddressOfPlane(lock.0, plane);
            // SAFETY: As in `read`.
            let data = unsafe { bytes(data, stride * height)? };
            for (row, target) in data.chunks(stride).zip(target.chunks_exact_mut(width)) {
                target.copy_from_slice(&row[..width]);
            }
        }
        Ok(())
    }
}

/// # Safety
///
/// The memory has to be as long as that, and nobody may write to it meanwhile.
unsafe fn bytes<'a>(data: *mut c_void, length: usize) -> Result<&'a [u8], VideoError> {
    if data.is_null() {
        return Err(VideoError::Broken("a picture without pixels".to_owned()));
    }
    // SAFETY: Whoever calls this knows.
    Ok(unsafe { std::slice::from_raw_parts(data.cast(), length) })
}
