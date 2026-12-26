//! Pictures that are a single frame of AV1 video.

use std::io::Read;

use image::metadata::Orientation;
use image::{DynamicImage, RgbaImage};
use moxcms::TransferCharacteristics;
use moxcms::{CicpColorPrimaries, CicpProfile, ColorProfile, MatrixCoefficients};
use rav1d::pixel::{self, YUVRange};
use rav1d::{Decoder, PixelLayout, PlanarImageComponent, Rav1dError, Settings};

use crate::PictureError;
use crate::open::{Whole, is_possible};

/// Threads that decode one.
const THREADS: u32 = 4;
/// How often the rest of a picture is offered to the decoder.
const TRIES: usize = 8;

fn damaged(error: impl std::fmt::Display) -> PictureError {
    PictureError::Damaged(format!("AVIF: {error}"))
}

/// Reads a picture.
pub(crate) fn read(file: &mut impl Read) -> Result<Whole, PictureError> {
    let data = avif_parse::read_avif(file).map_err(damaged)?;
    let size = data.primary_item_metadata().map_err(damaged)?;
    let size = (size.max_frame_width.get(), size.max_frame_height.get());
    if !is_possible(size) {
        return Err(PictureError::TooLarge);
    }
    let picture = decode(&data.primary_item)?;
    let mut image = colours(&picture)?;
    if let Some(alpha) = data.alpha_item.as_deref() {
        let alpha = decode(alpha)?;
        if (alpha.width(), alpha.height()) == image.dimensions() {
            let light = Light::of(&alpha);
            for (y, row) in image.rows_mut().enumerate() {
                for (x, dot) in row.enumerate() {
                    let opaque = light.at(&alpha, x, y);
                    let opaque = (opaque * 255.0).round().clamp(0.0, 255.0);
                    if data.premultiplied_alpha && opaque > 0.0 {
                        for part in &mut dot.0[..3] {
                            *part = (f32::from(*part) * 255.0 / opaque).min(255.0) as u8;
                        }
                    }
                    dot.0[3] = opaque as u8;
                }
            }
        }
    }
    Ok(Whole {
        image: DynamicImage::ImageRgba8(image),
        orientation: Orientation::NoTransforms,
        profile: profile(&picture),
    })
}

fn decode(data: &[u8]) -> Result<rav1d::Picture, PictureError> {
    let mut settings = Settings::new();
    settings.set_n_threads(THREADS);
    settings.set_max_frame_delay(1);
    let mut decoder = Decoder::with_settings(&settings).map_err(damaged)?;
    if data.is_empty() {
        return Err(damaged("nothing in it"));
    }
    let mut sent = decoder.send_data(data.into(), None, None, None);
    for _ in 0..TRIES {
        let is_done = match sent {
            Ok(()) => true,
            Err(Rav1dError::TryAgain) => false,
            Err(error) => return Err(damaged(error)),
        };
        match decoder.get_picture() {
            Ok(picture) => return Ok(picture),
            Err(Rav1dError::TryAgain) if !is_done => {}
            Err(error) => return Err(damaged(error)),
        }
        sent = decoder.send_pending_data();
    }
    Err(damaged("there is no picture"))
}

/// What its colours mean, if they are not the usual ones.
fn profile(picture: &rav1d::Picture) -> Option<ColorProfile> {
    let color_primaries = match picture.color_primaries() {
        pixel::ColorPrimaries::P3Display => CicpColorPrimaries::Smpte432,
        pixel::ColorPrimaries::BT2020 => CicpColorPrimaries::Bt2020,
        _ => return None,
    };
    let transfer_characteristics = match picture.transfer_characteristic() {
        pixel::TransferCharacteristic::PerceptualQuantizer => TransferCharacteristics::Smpte2084,
        pixel::TransferCharacteristic::HybridLogGamma => TransferCharacteristics::Hlg,
        _ => TransferCharacteristics::Srgb,
    };
    Some(ColorProfile::new_from_cicp(CicpProfile {
        color_primaries,
        transfer_characteristics,
        matrix_coefficients: MatrixCoefficients::Identity,
        full_range: true,
    }))
}

/// How the numbers of one kind become values from 0 to 1, or from -0.5 to 0.5.
struct Light {
    /// Two bytes for every value.
    is_deep: bool,
    zero: f32,
    scale: f32,
}

impl Light {
    /// For brightness.
    fn of(picture: &rav1d::Picture) -> Self {
        Self::new(picture, 16.0, 219.0, 0.0)
    }

    /// For colours.
    fn of_colour(picture: &rav1d::Picture) -> Self {
        Self::new(picture, 128.0, 224.0, 128.0)
    }

    /// Where zero is and how far it is to one, for eight bits in the range of television
    /// and for everything that there is.
    fn new(picture: &rav1d::Picture, zero: f32, range: f32, full_zero: f32) -> Self {
        let bits = picture.bit_depth();
        let step = (1_u32 << bits.saturating_sub(8)) as f32;
        let most = ((1_u32 << bits) - 1) as f32;
        let (zero, range) = match picture.color_range() {
            YUVRange::Full => (full_zero * step, most),
            YUVRange::Limited => (zero * step, range * step),
        };
        Self {
            is_deep: bits > 8,
            zero,
            scale: 1.0 / range,
        }
    }

    fn read(&self, row: &[u8], x: usize) -> f32 {
        let value = if self.is_deep {
            let (values, _) = row.as_chunks::<2>();
            values.get(x).map_or(0, |value| u16::from_le_bytes(*value))
        } else {
            row.get(x).copied().unwrap_or_default().into()
        };
        (f32::from(value) - self.zero) * self.scale
    }

    /// The brightness somewhere.
    fn at(&self, picture: &rav1d::Picture, x: usize, y: usize) -> f32 {
        let stride = picture.stride(PlanarImageComponent::Y) as usize;
        let plane = picture.plane(PlanarImageComponent::Y);
        self.read(plane.get(y * stride..).unwrap_or_default(), x)
    }
}

/// Turns brightness and colours into red, green and blue.
fn colours(picture: &rav1d::Picture) -> Result<RgbaImage, PictureError> {
    let (width, height) = (picture.width(), picture.height());
    // How much of the colours belongs to red and blue.
    let (red, blue) = match picture.matrix_coefficients() {
        pixel::MatrixCoefficients::Identity => (0.0, 0.0),
        pixel::MatrixCoefficients::BT709 => (0.2126, 0.0722),
        pixel::MatrixCoefficients::BT2020NonConstantLuminance => (0.2627, 0.0593),
        _ => (0.299, 0.114),
    };
    let is_identity = red == 0.0;
    let green: f32 = 1.0 - red - blue;
    let (light, colour) = (Light::of(picture), Light::of_colour(picture));
    let shared = match picture.pixel_layout() {
        PixelLayout::I400 => None,
        PixelLayout::I420 => Some((1, 1)),
        PixelLayout::I422 => Some((1, 0)),
        PixelLayout::I444 => Some((0, 0)),
    };
    let planes = [
        PlanarImageComponent::Y,
        PlanarImageComponent::U,
        PlanarImageComponent::V,
    ];
    let has = |component: PlanarImageComponent| {
        matches!(component, PlanarImageComponent::Y) || shared.is_some()
    };
    let data = planes.map(|component| has(component).then(|| picture.plane(component)));
    let strides = planes.map(|component| {
        if has(component) {
            picture.stride(component) as usize
        } else {
            0
        }
    });
    let row = |plane: usize, y: usize| -> &[u8] {
        let data = data[plane].unwrap_or_default();
        data.get(y * strides[plane]..).unwrap_or_default()
    };
    let mut pixels = Vec::with_capacity(width as usize * height as usize * 4);
    for y in 0..height as usize {
        let own = row(0, y);
        let pair = shared.map(|(_, down)| (row(1, y >> down), row(2, y >> down)));
        for x in 0..width as usize {
            let brightness = light.read(own, x);
            let (u, v) = match (shared, pair) {
                (Some((across, _)), Some((u, v))) => {
                    (colour.read(u, x >> across), colour.read(v, x >> across))
                }
                _ => (0.0, 0.0),
            };
            let dot = if is_identity && shared.is_some() {
                // The planes are green, blue and red.
                [v + 0.5, brightness, u + 0.5]
            } else {
                let r = brightness + 2.0 * (1.0 - red) * v;
                let b = brightness + 2.0 * (1.0 - blue) * u;
                [r, (brightness - red * r - blue * b) / green, b]
            };
            pixels.extend(dot.map(|part| (part * 255.0).round().clamp(0.0, 255.0) as u8));
            pixels.push(255);
        }
    }
    RgbaImage::from_raw(width, height, pixels).ok_or(PictureError::TooLarge)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::open::{finish, shrink};

    fn dots(mut file: &[u8]) -> [[u8; 4]; 4] {
        let picture = finish(shrink(read(&mut file).unwrap(), (96, 64)));
        assert_eq!((picture.width, picture.height), (96, 64));
        let (pixels, _) = picture.pixels.as_chunks::<4>();
        [(20, 12), (76, 12), (20, 52), (76, 52)].map(|(x, y): (usize, usize)| pixels[y * 96 + x])
    }

    fn assert_close(shown: &[[u8; 4]], expected: &[[u8; 4]]) {
        let shown_ = shown.iter().flatten();
        let mut pairs = shown_.zip(expected.iter().flatten());
        assert!(pairs.all(|(a, b)| a.abs_diff(*b) < 9), "{shown:?}");
    }

    #[test]
    fn colours_survive_every_way_of_writing_them() {
        let colours = [[230, 30, 20, 255], [20, 200, 40, 255], [30, 40, 220, 255]];
        let shown = dots(include_bytes!("../samples/alpha.avif"));
        assert_close(&shown[..3], &colours);
        assert_close(&shown[3..], &[[0; 4]]);
        for file in [
            &include_bytes!("../samples/shared.avif")[..],
            include_bytes!("../samples/limited.avif"),
        ] {
            assert_close(&dots(file)[..3], &colours);
        }
        let grey = dots(include_bytes!("../samples/grey.avif"));
        assert_close(
            &grey,
            &[89, 128, 58, 200].map(|light| [light, light, light, 255]),
        );
    }

    #[test]
    fn damage_is_noticed() {
        let whole = include_bytes!("../samples/shared.avif");
        let folder = tempfile::tempdir().unwrap();
        let path = folder.path().join("half");
        for length in [20, 40, whole.len() / 2, whole.len() - 9] {
            std::fs::write(&path, &whole[..length]).unwrap();
            assert!(crate::open(&path, (99, 99)).is_err(), "{length}");
        }
    }
}
