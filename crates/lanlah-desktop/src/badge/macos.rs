//! macOS shows the picture of an application in the Dock and does not have any for windows.

use std::ptr::null_mut;

use objc2::rc::Retained;
use objc2::{AllocAnyThread, MainThreadMarker};
use objc2_app_kit::{NSApplication, NSBitmapImageRep, NSDeviceRGBColorSpace, NSImage};
use objc2_foundation::{NSInteger, NSSize};
use raw_window_handle::RawWindowHandle;

use super::Picture;

/// Points on each side of the largest icon in the Dock.
const SIDE: f64 = 128.0;

/// A picture for the system. Its colours have to be multiplied by the opacity.
pub(crate) fn bitmap(side: u32, pixels: &[u8]) -> Option<Retained<NSBitmapImageRep>> {
    let count = side as NSInteger;
    // SAFETY: The system makes room for all pixels by itself.
    let made = unsafe {
        NSBitmapImageRep::initWithBitmapDataPlanes_pixelsWide_pixelsHigh_bitsPerSample_samplesPerPixel_hasAlpha_isPlanar_colorSpaceName_bytesPerRow_bitsPerPixel(
            NSBitmapImageRep::alloc(),
            null_mut(),
            count,
            count,
            8,
            4,
            true,
            false,
            NSDeviceRGBColorSpace,
            count * 4,
            32,
        )
    }?;
    let room = made.bitmapData();
    if room.is_null() || pixels.len() != side as usize * side as usize * 4 {
        return None;
    }
    // SAFETY: There is room for so many rows of so many bytes, see above.
    unsafe { room.copy_from_nonoverlapping(pixels.as_ptr(), pixels.len()) };
    Some(made)
}

pub(super) fn wear(_window: RawWindowHandle, pictures: &[Picture]) {
    let Some((main, picture)) = MainThreadMarker::new().zip(pictures.last()) else {
        return;
    };
    let pixels = picture.pixels.as_chunks::<4>().0.iter();
    let faded = |[red, green, blue, opacity]: [u8; 4]| {
        let fade = |value: u8| (u16::from(value) * u16::from(opacity) / 255) as u8;
        [fade(red), fade(green), fade(blue), opacity]
    };
    let pixels: Vec<u8> = pixels.flat_map(|pixel| faded(*pixel)).collect();
    let Some(bitmap) = bitmap(picture.side, &pixels) else {
        return;
    };
    let size = NSSize::new(SIDE, SIDE);
    bitmap.setSize(size);
    let image = NSImage::initWithSize(NSImage::alloc(), size);
    image.addRepresentation(&bitmap);
    // SAFETY: It is an image, and that is all it has to be.
    unsafe { NSApplication::sharedApplication(main).setApplicationIconImage(Some(&image)) };
}
