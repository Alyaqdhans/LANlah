//! Reads pictures of all kinds.

use std::fs::File;
use std::io::{BufReader, Read, Seek};
use std::path::Path;

use fast_image_resize::images::Image as Canvas;
use fast_image_resize::{FilterType, PixelType, ResizeAlg, ResizeOptions, Resizer};
use image::metadata::Orientation;
use image::{DynamicImage, ImageDecoder, ImageError, ImageReader, Limits, RgbaImage};
use jxl_image_rs_integration::JxlDecoder;
use lanlah_shield::shielded;
use moxcms::{ColorProfile, Layout, TransformOptions};

use crate::{Picture, PictureError, avif, fit, moving};

/// More pixels than any camera has that somebody carries around.
const MOST_PIXELS: u64 = 210_000_000;
/// The longest side.
const LONGEST: u32 = 60_000;
/// Bytes that reading one may take.
const MEMORY: u64 = 1 << 30;

/// A picture that was opened.
#[derive(Clone, Debug)]
pub struct Opened {
    /// What it looks like, or the beginning of it.
    pub picture: Picture,
    /// Its full size.
    pub size: (u32, u32),
    /// Whether it moves, see [`Movie`](crate::Movie).
    pub is_moving: bool,
}

/// Everything that a file says about a picture.
pub(crate) struct Whole {
    pub(crate) image: DynamicImage,
    /// Which side is up.
    pub(crate) orientation: Orientation,
    /// What its colours mean, if they are not the usual ones.
    pub(crate) profile: Option<ColorProfile>,
}

impl From<ImageError> for PictureError {
    fn from(error: ImageError) -> Self {
        match error {
            ImageError::IoError(error) => Self::File(error),
            ImageError::Limits(_) => Self::TooLarge,
            error => Self::Damaged(error.to_string()),
        }
    }
}

/// How much memory a picture may take.
pub(crate) fn limits() -> Limits {
    let mut limits = Limits::default();
    limits.max_image_width = Some(LONGEST);
    limits.max_image_height = Some(LONGEST);
    limits.max_alloc = Some(MEMORY);
    limits
}

/// Whether there can be a picture of this size.
pub(crate) fn is_possible((width, height): (u32, u32)) -> bool {
    width.min(height) > 0
        && width.max(height) <= LONGEST
        && u64::from(width) * u64::from(height) <= MOST_PIXELS
}

/// Reads a picture, no larger than `room`.
///
/// # Errors
///
/// Fails when it is not a picture that can be shown.
pub fn open(path: &Path, room: (u32, u32)) -> Result<Opened, PictureError> {
    let whole = read(path)?;
    let (width, height) = (whole.image.width(), whole.image.height());
    let size = if is_turned(whole.orientation) {
        (height, width)
    } else {
        (width, height)
    };
    let picture = finish(shrink(whole, fit(size, room)));
    Ok(Opened {
        picture,
        size,
        is_moving: moving::is_moving(path),
    })
}

/// Whether width and height change places.
const fn is_turned(orientation: Orientation) -> bool {
    matches!(
        orientation,
        Orientation::Rotate90
            | Orientation::Rotate270
            | Orientation::Rotate90FlipH
            | Orientation::Rotate270FlipH
    )
}

/// Reads all of a picture, whatever kind it is.
pub(crate) fn read(path: &Path) -> Result<Whole, PictureError> {
    let whole = shielded(|| read_any(path));
    whole.unwrap_or_else(|| Err(PictureError::Damaged("the decoder has failed".to_owned())))
}

fn read_any(path: &Path) -> Result<Whole, PictureError> {
    let mut file = File::open(path)?;
    let mut start = Vec::new();
    file.by_ref().take(32).read_to_end(&mut start)?;
    file.rewind()?;
    let is_jxl = start.starts_with(&[0xff, 0x0a]) || start.starts_with(b"\0\0\0\x0cJXL \r\n\x87\n");
    if is_jxl {
        return take(JxlDecoder::new(file)?);
    }
    if start.get(4..8) == Some(b"ftyp") && start.windows(4).any(|name| name == b"avif") {
        return avif::read(&mut BufReader::new(file));
    }
    let mut reader = ImageReader::new(BufReader::new(file)).with_guessed_format()?;
    reader.limits(limits());
    take(reader.into_decoder()?)
}

fn take(mut decoder: impl ImageDecoder) -> Result<Whole, PictureError> {
    decoder.set_limits(limits())?;
    if !is_possible(decoder.dimensions()) {
        return Err(PictureError::TooLarge);
    }
    // Neither of them is worth giving up for.
    let orientation = decoder.orientation().unwrap_or(Orientation::NoTransforms);
    let profile = decoder.icc_profile().ok().flatten();
    let profile = profile.and_then(|profile| ColorProfile::new_from_slice(&profile).ok());
    Ok(Whole {
        image: DynamicImage::from_decoder(decoder)?,
        orientation,
        profile,
    })
}

/// Brings a picture to a size, with the right side up and in the usual colours.
pub(crate) fn shrink(whole: Whole, size: (u32, u32)) -> RgbaImage {
    let Whole {
        image,
        orientation,
        profile,
    } = whole;
    // It is turned when it is small.
    let size = if is_turned(orientation) {
        (size.1, size.0)
    } else {
        size
    };
    let mut image = DynamicImage::ImageRgba8(resize(image, size));
    image.apply_orientation(orientation);
    let mut image = image.into_rgba8();
    if let Some(profile) = profile {
        translate(&mut image, &profile);
    }
    image
}

/// Makes a picture smaller. Every pixel of it counts for the result.
pub(crate) fn resize(image: DynamicImage, (width, height): (u32, u32)) -> RgbaImage {
    let own = (image.width(), image.height());
    if own == (width, height) {
        return image.into_rgba8();
    }
    let (data, kind, has_alpha) = match image {
        DynamicImage::ImageRgb8(image) => (image.into_raw(), PixelType::U8x3, false),
        image => {
            let has_alpha = image.color().has_alpha();
            (image.into_rgba8().into_raw(), PixelType::U8x4, has_alpha)
        }
    };
    let mut target = Canvas::new(width, height, kind);
    let options = ResizeOptions::new()
        .resize_alg(ResizeAlg::Convolution(FilterType::Lanczos3))
        .use_alpha(has_alpha);
    let source = Canvas::from_vec_u8(own.0, own.1, data, kind);
    let resized = source
        .map_err(|error| error.to_string())
        .and_then(|source| {
            let resized = Resizer::new().resize(&source, &mut target, &options);
            resized.map_err(|error| error.to_string())
        });
    if let Err(error) = resized {
        // All sizes and kinds fit together, so this never happens.
        tracing::error!(error, "a picture could not be made smaller");
    }
    let data = target.into_vec();
    let data = if kind == PixelType::U8x3 {
        let (pixels, _) = data.as_chunks::<3>();
        pixels
            .iter()
            .flat_map(|[r, g, b]| [*r, *g, *b, 255])
            .collect()
    } else {
        data
    };
    RgbaImage::from_raw(width, height, data).unwrap_or_default()
}

/// Turns the colours of a camera or a program into those of an ordinary screen.
fn translate(image: &mut RgbaImage, profile: &ColorProfile) {
    let usual = ColorProfile::new_srgb();
    let options = TransformOptions::default();
    // Profiles for one colour or for printing do not fit, and are left out.
    let transform = profile.create_transform_8bit(Layout::Rgba, &usual, Layout::Rgba, options);
    let Ok(transform) = transform else {
        return;
    };
    let mut target = vec![0; image.as_raw().len()];
    if transform.transform(image.as_raw(), &mut target).is_ok() {
        image.copy_from_slice(&target);
    }
}

/// Gets a picture ready for a screen.
pub(crate) fn finish(image: RgbaImage) -> Picture {
    let (width, height) = image.dimensions();
    let mut pixels = image.into_raw();
    let (dots, _) = pixels.as_chunks_mut::<4>();
    for [red, green, blue, alpha] in dots {
        if *alpha < 255 {
            for part in [red, green, blue] {
                *part = ((u16::from(*part) * u16::from(*alpha) + 127) / 255) as u8;
            }
        }
    }
    Picture {
        width,
        height,
        pixels,
    }
}

#[cfg(test)]
mod tests {
    use image::{ImageFormat, Rgba};

    use super::*;

    /// Red at the top left, green at the top right, blue below, and nothing in the last
    /// corner.
    fn sample(width: u32, height: u32) -> RgbaImage {
        RgbaImage::from_fn(width, height, |x, y| {
            match (x < width / 2, y < height / 2) {
                (true, true) => Rgba([230, 30, 20, 255]),
                (false, true) => Rgba([20, 200, 40, 255]),
                (true, false) => Rgba([30, 40, 220, 255]),
                (false, false) => Rgba([200, 200, 200, 0]),
            }
        })
    }

    fn at(picture: &Picture, x: f64, y: f64) -> [u8; 4] {
        let column = (f64::from(picture.width) * x) as usize;
        let row = (f64::from(picture.height) * y) as usize;
        let (pixels, _) = picture.pixels.as_chunks::<4>();
        pixels[row * picture.width as usize + column]
    }

    fn is_close(a: [u8; 4], b: [u8; 4], most: u8) -> bool {
        a.into_iter().zip(b).all(|(a, b)| a.abs_diff(b) <= most)
    }

    #[test]
    fn usual_kinds_keep_their_colours() {
        let folder = tempfile::tempdir().unwrap();
        for (format, has_alpha) in [
            (ImageFormat::Png, true),
            (ImageFormat::Jpeg, false),
            (ImageFormat::WebP, true),
            (ImageFormat::Gif, true),
            (ImageFormat::Bmp, false),
            (ImageFormat::Tiff, true),
            (ImageFormat::Qoi, true),
        ] {
            // The name says nothing.
            let path = folder.path().join("picture");
            let image = DynamicImage::ImageRgba8(sample(400, 300));
            let image = if has_alpha {
                image
            } else {
                image.into_rgb8().into()
            };
            image.save_with_format(&path, format).unwrap();
            let opened = open(&path, (100, 1000)).unwrap();
            assert_eq!(opened.size, (400, 300), "{format:?}");
            let picture = opened.picture;
            assert_eq!((picture.width, picture.height), (100, 75));
            assert!(!opened.is_moving);
            for (x, y, colour) in [
                (0.2, 0.2, [230, 30, 20, 255]),
                (0.8, 0.2, [20, 200, 40, 255]),
                (0.2, 0.8, [30, 40, 220, 255]),
            ] {
                let shown = at(&picture, x, y);
                assert!(
                    is_close(shown, colour, 12),
                    "{format:?}: {shown:?} {colour:?}"
                );
            }
            if has_alpha {
                assert_eq!(at(&picture, 0.8, 0.8), [0; 4], "{format:?}");
            }
        }
    }

    #[test]
    fn whatever_is_no_picture_is_refused() {
        let folder = tempfile::tempdir().unwrap();
        let path = folder.path().join("picture.png");
        assert!(matches!(open(&path, (9, 9)), Err(PictureError::File(_))));
        for content in [&b""[..], b"hello", b"\x89PNG\r\n\x1a\n", b"\xff\x0a\x00"] {
            std::fs::write(&path, content).unwrap();
            assert!(open(&path, (9, 9)).is_err(), "{content:?}");
        }
        assert!(is_possible((20_000, 10_000)) && !is_possible((20_000, 11_000)));
        assert!(!is_possible((0, 5)) && !is_possible((70_000, 1)));
    }

    #[test]
    fn nothing_is_made_larger_or_disappears() {
        assert_eq!(fit((400, 300), (1000, 1000)), (400, 300));
        assert_eq!(fit((400, 300), (200, 1000)), (200, 150));
        assert_eq!(fit((4000, 3), (100, 100)), (100, 1));
        assert_eq!(fit((0, 0), (0, 0)), (1, 1));
    }
}
