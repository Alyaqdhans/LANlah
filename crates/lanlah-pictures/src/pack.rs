//! Writes pictures that were copied from somewhere.
//!
//! They travel as lossless JPEG XL, which is smaller than PNG and faster to write. Whoever
//! wants to give one to a program that does not know it yet gets a PNG.

use std::io::Cursor;
use std::path::Path;

use image::ImageFormat;
use zune_core::bit_depth::BitDepth;
use zune_core::colorspace::ColorSpace;
use zune_core::options::EncoderOptions;
use zune_jpegxl::JxlSimpleEncoder;

use crate::PictureError;
use crate::open::{is_possible, read, shrink};

/// All of a picture, the way other programs want it: red, green, blue and how opaque it is,
/// for every pixel.
#[derive(Clone, PartialEq, Eq)]
pub struct Raw {
    /// Pixels from left to right.
    pub width: u32,
    /// Pixels from top to bottom.
    pub height: u32,
    /// Four bytes for every pixel.
    pub pixels: Vec<u8>,
}

impl std::fmt::Debug for Raw {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "Raw({} × {})", self.width, self.height)
    }
}

/// Writes a picture as JPEG XL, without losing anything.
///
/// # Errors
///
/// Fails when there are not as many pixels as there should be.
pub fn pack(raw: &Raw) -> Result<Vec<u8>, PictureError> {
    let (width, height) = (raw.width as usize, raw.height as usize);
    if !is_possible((raw.width, raw.height)) || raw.pixels.len() != width * height * 4 {
        return Err(PictureError::TooLarge);
    }
    let (pixels, _) = raw.pixels.as_chunks::<4>();
    let is_opaque = pixels.iter().all(|[.., alpha]| *alpha == 255);
    let without_alpha: Vec<u8>;
    let (data, space) = if is_opaque {
        let colours = pixels.iter().flat_map(|[r, g, b, _]| [*r, *g, *b]);
        without_alpha = colours.collect();
        (&without_alpha, ColorSpace::RGB)
    } else {
        (&raw.pixels, ColorSpace::RGBA)
    };
    let options = EncoderOptions::new(width, height, space, BitDepth::Eight);
    let mut packed = Vec::new();
    JxlSimpleEncoder::new(data, options)
        .encode(&mut packed)
        .map_err(|error| PictureError::Damaged(format!("{error:?}")))?;
    Ok(packed)
}

/// Reads all of a picture, the right side up and in the usual colours.
///
/// # Errors
///
/// Fails when it is not a picture that can be shown.
pub fn unpack(path: &Path) -> Result<Raw, PictureError> {
    let whole = read(path)?;
    let own = (whole.image.width(), whole.image.height());
    let image = shrink(whole, own);
    let (width, height) = image.dimensions();
    let pixels = image.into_raw();
    Ok(Raw {
        width,
        height,
        pixels,
    })
}

/// Turns a picture into a PNG.
///
/// # Errors
///
/// Fails when it is not a picture that can be shown.
pub fn to_png(path: &Path) -> Result<Vec<u8>, PictureError> {
    let raw = unpack(path)?;
    let image = image::RgbaImage::from_raw(raw.width, raw.height, raw.pixels);
    let mut png = Vec::new();
    let image = image::DynamicImage::ImageRgba8(image.unwrap_or_default());
    let is_opaque = image
        .as_rgba8()
        .is_some_and(|image| image.pixels().all(|dot| dot.0[3] == 255));
    let image = if is_opaque {
        image.into_rgb8().into()
    } else {
        image
    };
    image.write_to(&mut Cursor::new(&mut png), ImageFormat::Png)?;
    Ok(png)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Like a screenshot: areas, thin lines and a gradient.
    fn screenshot(width: u32, height: u32, alpha: u8) -> Raw {
        let dot = |x: u32, y: u32| {
            if y < 30 {
                [40, 44, 52, 255]
            } else if (x / 3 + y / 7).is_multiple_of(9) {
                [200, 205, 210, 255]
            } else if x > width / 2 {
                [(x / 5) as u8, (y / 3) as u8, 120, alpha]
            } else {
                [24, 33, 32, 255]
            }
        };
        let rows = (0..height).flat_map(|y| (0..width).flat_map(move |x| dot(x, y)));
        Raw {
            width,
            height,
            pixels: rows.collect(),
        }
    }

    #[test]
    fn nothing_is_lost_on_the_way() {
        let folder = tempfile::tempdir().unwrap();
        let path = folder.path().join("copied");
        for (width, height, alpha) in [(640, 360, 255), (301, 97, 120), (2, 2, 255), (7, 300, 0)] {
            let raw = screenshot(width, height, alpha);
            std::fs::write(&path, pack(&raw).unwrap()).unwrap();
            let again = unpack(&path).unwrap();
            assert_eq!((again.width, again.height), (width, height));
            assert!(again == raw, "{width} × {height}");
            std::fs::write(&path, to_png(&path).unwrap()).unwrap();
            assert!(unpack(&path).unwrap() == raw, "as PNG");
        }
        let mut raw = screenshot(9, 9, 255);
        raw.pixels.pop();
        pack(&raw).unwrap_err();
    }

    /// `cargo test --profile fast -p lanlah-pictures speed -- --ignored --show-output`
    #[test]
    #[ignore = "says how fast this computer is"]
    fn speed_of_packing() {
        let raw = screenshot(3840, 2160, 255);
        let start = std::time::Instant::now();
        let packed = pack(&raw).unwrap();
        println!(
            "packed in {:?}: {} KB",
            start.elapsed(),
            packed.len() / 1000
        );
        let folder = tempfile::tempdir().unwrap();
        let path = folder.path().join("copied");
        std::fs::write(&path, &packed).unwrap();
        for room in [(8000, 8000), (640, 480)] {
            let start = std::time::Instant::now();
            let picture = crate::open(&path, room).unwrap().picture;
            println!("{picture:?} opened in {:?}", start.elapsed());
        }
        let start = std::time::Instant::now();
        let png = to_png(&path).unwrap();
        println!("as PNG in {:?}: {} KB", start.elapsed(), png.len() / 1000);
        std::fs::write(&path, png).unwrap();
        let start = std::time::Instant::now();
        crate::open(&path, (640, 480)).unwrap();
        println!("opened in {:?}", start.elapsed());
    }
}
