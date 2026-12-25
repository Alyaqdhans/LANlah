//! Turns pictures of screens into what the AV1 encoder wants, with the processor.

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
    /// Which columns of the source belong to a column of the result.
    columns: Vec<(usize, usize)>,
}

/// The parts of a length that belong to each step of a smaller one.
fn parts(from: u32, to: u32) -> impl Iterator<Item = (usize, usize)> {
    let edge = move |step: u32| (u64::from(step) * u64::from(from) / u64::from(to.max(1))) as usize;
    (0..to).map(move |step| (edge(step), edge(step + 1).max(edge(step) + 1)))
}

/// Makes a picture smaller.
pub(crate) fn shrunk(pixels: &Pixels<'_>, size: Size) -> Vec<u8> {
    let mut converter = Converter::default();
    converter.shrink(pixels, size);
    converter.small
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
        self.shrink(pixels, size);
        let small = Pixels {
            size,
            stride: size.width as usize * 4,
            data: &self.small,
        };
        separate(&small, tables)
    }

    /// Every pixel becomes the average of those it stands for.
    fn shrink(&mut self, pixels: &Pixels<'_>, size: Size) {
        self.columns.clear();
        self.columns.extend(parts(pixels.size.width, size.width));
        let stride = size.width as usize * 4;
        self.small.resize(stride * size.height as usize, 0);
        let mut sums = vec![[0_u32; 3]; size.width as usize];
        let rows = parts(pixels.size.height, size.height);
        for ((top, bottom), target) in rows.zip(self.small.chunks_exact_mut(stride)) {
            sums.fill([0; 3]);
            for row in top..bottom {
                let (row, _) = pixels.row(row).as_chunks::<4>();
                for (sum, (left, right)) in sums.iter_mut().zip(&self.columns) {
                    for pixel in &row[*left..*right] {
                        for (sum, value) in sum.iter_mut().zip(pixel) {
                            *sum += u32::from(*value);
                        }
                    }
                }
            }
            let (target, _) = target.as_chunks_mut::<4>();
            for ((sum, pixel), (left, right)) in sums.iter().zip(target).zip(&self.columns) {
                let count = ((right - left) * (bottom - top)) as u32;
                *pixel = [
                    (sum[0] / count) as u8,
                    (sum[1] / count) as u8,
                    (sum[2] / count) as u8,
                    255,
                ];
            }
        }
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
        let size = Size::new(12, 6);
        let mut data = filled(size, [0, 0, 0, 0]);
        for (position, pixel) in data.as_chunks_mut::<4>().0.iter_mut().enumerate() {
            // A board of black and white squares, and a white right half.
            let (column, row) = (position % 12, position / 12);
            if column >= 6 || (column + row) % 2 == 0 {
                pixel.fill(255);
            }
        }
        let tables = converted(size, &data, Size::new(4, 2), Colours::Shared);
        // Five of the nine squares are white.
        let brightness = tables.brightness;
        assert!((136..=138).contains(&brightness[0]), "{}", brightness[0]);
        assert_eq!(brightness[3], 235);
    }

    #[test]
    fn every_part_of_the_source_is_used() {
        for (from, to) in [(1920, 1280), (1080, 720), (7, 4), (100, 99)] {
            let parts: Vec<_> = parts(from, to).collect();
            assert_eq!(parts[0].0, 0);
            assert_eq!(parts.last().unwrap().1, from as usize);
            assert!(parts.windows(2).all(|w| w[0].1 == w[1].0), "{from} {to}");
        }
    }
}
