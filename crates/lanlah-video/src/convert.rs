//! Turns pictures of screens into pictures for codecs, with the processor.
//!
//! This is only used where the graphics adapter does not do it.

use crate::picture::{Pixels, Planes, Size};

/// Shrinks pictures and changes their colours.
#[derive(Debug, Default)]
pub(crate) struct Converter {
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

impl Converter {
    /// Fills `planes` with the picture, however large it is.
    pub(crate) fn run(&mut self, pixels: &Pixels<'_>, planes: &mut Planes) {
        let size = planes.size();
        if pixels.size == size {
            colour(pixels, planes);
            return;
        }
        self.shrink(pixels, size);
        let small = Pixels {
            size,
            stride: size.width as usize * 4,
            data: &self.small,
        };
        colour(&small, planes);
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

/// Weights of blue, green and red, in 256ths (BT.709).
const BRIGHTNESS: [i32; 3] = [16, 157, 47];
const BLUE: [i32; 3] = [112, -87, -25];
const RED: [i32; 3] = [-10, -102, 112];

fn weigh(pixel: [i32; 3], weights: [i32; 3]) -> i32 {
    pixel[0] * weights[0] + pixel[1] * weights[1] + pixel[2] * weights[2]
}

/// Changes the colours of a picture that has the right size already.
fn colour(pixels: &Pixels<'_>, planes: &mut Planes) {
    let size = planes.size();
    let width = size.width as usize;
    let (brightness, colours) = planes.split_mut();
    for (row, target) in brightness.chunks_exact_mut(width).enumerate() {
        let (source, _) = pixels.row(row).as_chunks::<4>();
        for (target, pixel) in target.iter_mut().zip(source) {
            let pixel = [pixel[0].into(), pixel[1].into(), pixel[2].into()];
            *target = (16 + ((weigh(pixel, BRIGHTNESS) + 128) >> 8)) as u8;
        }
    }
    for (row, target) in colours.chunks_exact_mut(width).enumerate() {
        let (upper, _) = pixels.row(2 * row).as_chunks::<8>();
        let (lower, _) = pixels.row(2 * row + 1).as_chunks::<8>();
        let (target, _) = target.as_chunks_mut::<2>();
        for ((target, a), b) in target.iter_mut().zip(upper).zip(lower) {
            let sum = |channel: usize| {
                i32::from(a[channel])
                    + i32::from(a[channel + 4])
                    + i32::from(b[channel])
                    + i32::from(b[channel + 4])
            };
            let pixel = [sum(0), sum(1), sum(2)];
            *target = [
                (128 + ((weigh(pixel, BLUE) + 512) >> 10)) as u8,
                (128 + ((weigh(pixel, RED) + 512) >> 10)) as u8,
            ];
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn filled(size: Size, pixel: [u8; 4]) -> Vec<u8> {
        pixel.repeat(size.pixels() as usize)
    }

    fn converted(size: Size, data: &[u8], to: Size) -> Planes {
        let mut planes = Planes::new(to);
        let pixels = Pixels {
            size,
            stride: size.width as usize * 4,
            data,
        };
        Converter::default().run(&pixels, &mut planes);
        planes
    }

    #[test]
    fn colours_are_those_of_television() {
        let size = Size::new(8, 4);
        // Blue, green and red come first in memory.
        for (pixel, expected) in [
            ([0, 0, 0, 0], (16, 128, 128)),
            ([255, 255, 255, 0], (235, 128, 128)),
            ([0, 0, 255, 0], (63, 103, 240)),
            ([0, 255, 0, 0], (172, 41, 26)),
            ([255, 0, 0, 0], (32, 240, 118)),
        ] {
            let planes = converted(size, &filled(size, pixel), size);
            let found = (
                planes.brightness()[5],
                planes.colour()[2],
                planes.colour()[3],
            );
            for (found, expected) in [
                (found.0, expected.0),
                (found.1, expected.1),
                (found.2, expected.2),
            ] {
                assert!(i32::abs(i32::from(found) - expected) <= 1, "{pixel:?}");
            }
        }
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
        let planes = converted(size, &data, Size::new(4, 2));
        let brightness = planes.brightness();
        // Five of the nine squares are white.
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
