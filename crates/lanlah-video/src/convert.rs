//! Turns pictures of screens into what the AV1 encoder wants, with the processor.

use fast_image_resize::images::{CroppedImage, Image as Canvas, ImageRef};
use fast_image_resize::{FilterType, PixelType, ResizeAlg, ResizeOptions, Resizer};
use yuv::{BufferStoreMut, YuvConversionMode, YuvPlanarImageMut, YuvRange, YuvStandardMatrix};

use crate::codec::{Image, VideoError};
use crate::picture::{Colours, Pixels, Size};

/// Brightness and both values of the colours, each in a table of its own.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct Tables {
    pub(crate) size: Size,
    pub(crate) colours: Colours,
    pub(crate) brightness: Vec<u8>,
    pub(crate) blue: Vec<u8>,
    pub(crate) red: Vec<u8>,
}

impl Tables {
    /// Room for a picture with even sides.
    pub(crate) fn new(size: Size, colours: Colours) -> Self {
        let count = colours.count(size).pixels() as usize;
        Self {
            size,
            colours,
            brightness: vec![16; size.pixels() as usize],
            blue: vec![128; count],
            red: vec![128; count],
        }
    }
}

/// Shrinks pictures and changes their colours.
#[derive(Default)]
pub(crate) struct Converter {
    /// Fetches pictures from the graphics adapter.
    #[cfg(windows)]
    press: Option<crate::windows::Press>,
    /// The picture in its new size.
    small: Vec<u8>,
    resizer: Resizer,
}

/// Makes a picture smaller.
pub(crate) fn shrunk(pixels: &Pixels<'_>, size: Size) -> Result<Vec<u8>, VideoError> {
    let mut converter = Converter::default();
    converter.shrink(pixels, size)?;
    Ok(converter.small)
}

impl Converter {
    /// Fills `tables` with a picture, wherever it is.
    pub(crate) fn take(&mut self, image: Image<'_>, tables: &mut Tables) -> Result<(), VideoError> {
        match image {
            Image::Memory(pixels) => self.run(&pixels, tables)?,
            #[cfg(windows)]
            Image::Texture(texture) => {
                let press = match self.press.take() {
                    Some(press) if press.fits(texture, tables.size) => press,
                    _ => crate::windows::Press::new(texture, tables.size)?,
                };
                let result = press.run(texture, |pixels| self.run(pixels, tables));
                self.press = Some(press);
                result??;
            }
            #[cfg(target_os = "macos")]
            Image::Surface(surface) => surface.read(|pixels| self.run(pixels, tables))??,
        }
        Ok(())
    }

    /// Fills `tables` with the picture, however large it is.
    fn run(&mut self, pixels: &Pixels<'_>, tables: &mut Tables) -> Result<(), VideoError> {
        let size = tables.size;
        if pixels.size == size {
            return separate(pixels, tables);
        }
        self.shrink(pixels, size)?;
        let small = Pixels {
            size,
            stride: size.width as usize * 4,
            data: &self.small,
        };
        separate(&small, tables)
    }

    /// Every pixel becomes the average of those it stands for, and of its neighbours only as much
    /// as belongs to it. Whoever takes whole pixels instead moves everything a little, and
    /// differently for every size.
    fn shrink(&mut self, pixels: &Pixels<'_>, size: Size) -> Result<(), VideoError> {
        let broken = |error: &dyn std::fmt::Display| VideoError::Broken(error.to_string());
        let (own, kind) = (pixels.size, PixelType::U8x4);
        let rows = own.height as usize;
        let copy;
        // Rows may go on behind what can be seen of them, but the last one can end there.
        let is_whole = pixels.stride % 4 == 0 && pixels.data.len() >= pixels.stride * rows;
        let (data, across) = if is_whole {
            (pixels.data, (pixels.stride / 4) as u32)
        } else {
            let rows: Vec<&[u8]> = (0..rows).map(|row| pixels.row(row)).collect();
            copy = rows.concat();
            (&copy[..], own.width)
        };
        let whole = ImageRef::new(across, own.height, data, kind);
        let whole = whole.map_err(|error| broken(&error))?;
        let seen = CroppedImage::new(&whole, 0, 0, own.width, own.height);
        let seen = seen.map_err(|error| broken(&error))?;
        self.small.resize(size.pixels() as usize * 4, 0);
        let small = Canvas::from_slice_u8(size.width, size.height, &mut self.small, kind);
        let mut small = small.map_err(|error| broken(&error))?;
        // Nobody looks at the fourth value.
        let options = ResizeOptions::new()
            .resize_alg(ResizeAlg::Convolution(FilterType::Hamming))
            .use_alpha(false);
        let result = self.resizer.resize(&seen, &mut small, &options);
        result.map_err(|error| broken(&error))
    }
}

/// Changes the colours of a picture that has the right size already.
fn separate(pixels: &Pixels<'_>, tables: &mut Tables) -> Result<(), VideoError> {
    let half = tables.colours.count(tables.size).width;
    let mut target = YuvPlanarImageMut {
        y_plane: BufferStoreMut::Borrowed(&mut tables.brightness),
        y_stride: tables.size.width,
        u_plane: BufferStoreMut::Borrowed(&mut tables.blue),
        u_stride: half,
        v_plane: BufferStoreMut::Borrowed(&mut tables.red),
        v_stride: half,
        width: tables.size.width,
        height: tables.size.height,
    };
    let convert = match tables.colours {
        Colours::Shared => yuv::bgra_to_yuv420,
        Colours::Full => yuv::bgra_to_yuv444,
    };
    convert(
        &mut target,
        pixels.data,
        pixels.stride as u32,
        YuvRange::Limited,
        YuvStandardMatrix::Bt709,
        YuvConversionMode::Balanced,
    )
    .map_err(|error| VideoError::Broken(error.to_string()))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn filled(size: Size, pixel: [u8; 4]) -> Vec<u8> {
        pixel.repeat(size.pixels() as usize)
    }

    fn converted(size: Size, data: &[u8], to: Size, colours: Colours) -> Tables {
        let mut tables = Tables::new(to, colours);
        let pixels = Pixels {
            size,
            stride: size.width as usize * 4,
            data,
        };
        Converter::default().run(&pixels, &mut tables).unwrap();
        tables
    }

    #[test]
    fn colours_are_those_of_television() {
        let size = Size::new(8, 4);
        // Blue, green and red come first in memory.
        for (pixel, expected) in [
            ([0, 0, 0, 0], [16, 128, 128]),
            ([255, 255, 255, 0], [235, 128, 128]),
            ([0, 0, 255, 0], [63, 103, 240]),
            ([0, 255, 0, 0], [172, 41, 26]),
            ([255, 0, 0, 0], [32, 240, 118]),
        ] {
            for colours in [Colours::Shared, Colours::Full] {
                let tables = converted(size, &filled(size, pixel), size, colours);
                let found = [tables.brightness[5], tables.blue[3], tables.red[3]];
                for (found, expected) in found.into_iter().zip(expected) {
                    assert!(i32::abs(i32::from(found) - expected) <= 1, "{pixel:?}");
                }
            }
        }
    }

    #[test]
    fn small_letters_keep_their_colour_only_when_every_pixel_has_one() {
        let size = Size::new(4, 2);
        let mut data = filled(size, [0, 0, 0, 0]);
        // One red pixel on black.
        data[4..8].copy_from_slice(&[0, 0, 255, 0]);
        let full = converted(size, &data, size, Colours::Full);
        assert_eq!(full.red, [128, 240, 128, 128, 128, 128, 128, 128]);
        let shared = converted(size, &data, size, Colours::Shared);
        assert_eq!(shared.red, [156, 128]);
    }

    #[test]
    fn shrinking_averages() {
        let size = Size::new(24, 12);
        // There is more behind every row, which nobody may see.
        let stride = 30 * 4;
        let mut data = vec![0; stride * 12];
        for (row, pixels) in data.chunks_exact_mut(stride).enumerate() {
            let (pixels, _) = pixels.as_chunks_mut::<4>();
            for (column, pixel) in pixels.iter_mut().enumerate() {
                // A board of black and white squares, and a white right half.
                let is_white = (12..24).contains(&column) || (column + row) % 2 == 0;
                pixel.fill(if is_white && column < 24 { 255 } else { 0 });
            }
        }
        let small = Size::new(8, 4);
        let mut tables = Tables::new(small, Colours::Shared);
        let pixels = Pixels {
            size,
            stride,
            data: &data,
        };
        Converter::default().run(&pixels, &mut tables).unwrap();
        let grey = tables.brightness[9];
        assert!((119..=133).contains(&grey), "{grey}");
        assert_eq!(tables.brightness[7], 235);
    }

    /// Where the thin white lines of a black picture are, in shares of its width.
    fn lines(tables: &Tables, count: usize) -> Vec<f64> {
        let row = &tables.brightness[..tables.size.width as usize];
        let part = row.len() / count;
        let light = |value: &u8| f64::from(value.saturating_sub(16));
        let middle = |(number, values): (usize, &[u8])| {
            let sum: f64 = values.iter().map(light).sum();
            let places = (0_u32..).map(|place| f64::from(place) + 0.5);
            let all: f64 = values
                .iter()
                .map(light)
                .zip(places)
                .map(|(l, p)| l * p)
                .sum();
            ((number * part) as f64 + all / sum) / row.len() as f64
        };
        row.chunks_exact(part)
            .take(count)
            .enumerate()
            .map(middle)
            .collect()
    }

    #[test]
    fn nothing_moves_when_a_picture_gets_another_size() {
        // The lines are never closer to each other than eight pixels of the smallest size.
        const LINES: usize = 40;
        for width in [1920_u32, 2560, 1720] {
            let size = Size::new(width, 4);
            let apart = width as usize / LINES;
            // Every line is somewhere else within its part.
            let at = |line: usize| line * apart + apart / 4 + line * 7 % (apart / 2);
            let mut data = filled(size, [0, 0, 0, 255]);
            let (pixels, _) = data.as_chunks_mut::<4>();
            for (position, pixel) in pixels.iter_mut().enumerate() {
                if (0..LINES).any(|line| at(line) == position % width as usize) {
                    *pixel = [255; 4];
                }
            }
            for share in [0.75, 0.6, 0.5, 0.375, 0.25] {
                // All parts have the same width in every size.
                let across = (f64::from(width) * share / LINES as f64).round() as u32;
                let small = Size::new(across * LINES as u32, 4);
                let tables = converted(size, &data, small, Colours::Shared);
                let lines = lines(&tables, LINES);
                let away = lines.into_iter().enumerate().map(|(line, found)| {
                    let wanted = (at(line) as f64 + 0.5) / f64::from(width);
                    (found - wanted) * f64::from(small.width)
                });
                let away: Vec<f64> = away.collect();
                let all = away.iter().sum::<f64>() / LINES as f64;
                let worst = away.iter().map(|away| away.abs()).fold(0.0, f64::max);
                println!("{width} to {}: all {all:+.3}, one {worst:.3}", small.width);
                assert!(all.abs() < 0.06, "everything has moved: {all}");
                assert!(worst < 0.25, "a line has moved: {worst}");
            }
        }
    }
}
