//! Pictures in memory.

use std::fmt;

/// A picture as television in high definition has it: the brightness of every pixel, from 16 to
/// 235, and after that how blue and how red every square of four pixels is.
#[derive(Clone, PartialEq, Eq)]
pub struct Canvas {
    pub(crate) width: u32,
    pub(crate) height: u32,
    data: Vec<u8>,
}

impl fmt::Debug for Canvas {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "Canvas({} × {})", self.width, self.height)
    }
}

/// How many pixels are turned at once, so that everything stays close to each other.
const BLOCK: usize = 16;

/// Turns something by quarters of a circle to the right.
fn turn<T: Copy>(from: &[T], (width, height): (usize, usize), quarters: u8, to: &mut [T]) {
    match quarters % 4 {
        0 => to.copy_from_slice(from),
        2 => {
            for (to, from) in to.iter_mut().zip(from.iter().rev()) {
                *to = *from;
            }
        }
        quarter => {
            // Every row becomes a column: from right to left, or from left to right.
            for top in (0..height).step_by(BLOCK) {
                for left in (0..width).step_by(BLOCK) {
                    for y in top..height.min(top + BLOCK) {
                        let right = width.min(left + BLOCK);
                        let row = &from[y * width + left..y * width + right];
                        for (x, value) in (left..).zip(row) {
                            let (column, line) = if quarter == 1 {
                                (height - 1 - y, x)
                            } else {
                                (y, width - 1 - x)
                            };
                            to[line * height + column] = *value;
                        }
                    }
                }
            }
        }
    }
}

impl Canvas {
    /// A black one. Its sides are made even, because colours belong to squares of four pixels.
    #[must_use]
    pub fn new(width: u32, height: u32) -> Self {
        let (width, height) = (width.max(2) & !1, height.max(2) & !1);
        let pixels = width as usize * height as usize;
        let mut data = vec![16; pixels];
        data.resize(pixels + pixels / 2, 128);
        Self {
            width,
            height,
            data,
        }
    }

    /// One with these values. Returns nothing if there are not as many as there should be.
    #[must_use]
    pub fn of(width: u32, height: u32, data: Vec<u8>) -> Option<Self> {
        let pixels = width as usize * height as usize;
        let is_right = width.is_multiple_of(2) && height.is_multiple_of(2) && pixels > 0;
        (is_right && data.len() == pixels + pixels / 2).then_some(Self {
            width,
            height,
            data,
        })
    }

    /// Width and height in pixels.
    #[must_use]
    pub const fn size(&self) -> (u32, u32) {
        (self.width, self.height)
    }

    /// The brightness of every pixel, row by row.
    #[must_use]
    pub fn light(&self) -> &[u8] {
        &self.data[..self.width as usize * self.height as usize]
    }

    /// How blue and how red every square is, row by row.
    #[must_use]
    pub fn colour(&self) -> &[u8] {
        &self.data[self.width as usize * self.height as usize..]
    }

    /// All values: the brightness first, and then the colours.
    #[must_use]
    pub fn into_data(self) -> Vec<u8> {
        self.data
    }

    /// Red, green, blue and how opaque it is, for every pixel.
    #[must_use]
    pub fn to_rgba(&self) -> Vec<u8> {
        let width = self.width as usize;
        let (pairs, _) = self.colour().as_chunks::<2>();
        let rows = self.light().chunks_exact(width).enumerate();
        let pixels = rows.flat_map(|(y, row)| {
            let colours = &pairs[y / 2 * (width / 2)..];
            row.iter().enumerate().flat_map(move |(x, light)| {
                let [blue, red] = colours[x / 2].map(|value| f32::from(value) - 128.0);
                let light = (f32::from(*light) - 16.0) * 1.164;
                let (r, g, b) = (
                    light + 1.793 * red,
                    light - 0.213 * blue - 0.533 * red,
                    light + 2.112 * blue,
                );
                [r as u8, g as u8, b as u8, 255]
            })
        });
        pixels.collect()
    }

    pub(crate) fn data(&self) -> &[u8] {
        &self.data
    }

    pub(crate) fn split_mut(&mut self) -> (&mut [u8], &mut [u8]) {
        self.data
            .split_at_mut(self.width as usize * self.height as usize)
    }

    /// The same, turned by quarters of a circle to the right.
    pub(crate) fn turned(&self, quarters: u8) -> Self {
        let (width, height) = (self.width as usize, self.height as usize);
        let mut turned = if quarters % 2 == 1 {
            Self::new(self.height, self.width)
        } else {
            Self::new(self.width, self.height)
        };
        let (light, colour) = turned.split_mut();
        turn(self.light(), (width, height), quarters, light);
        // Both values of a colour stay together.
        let (pairs, _) = self.colour().as_chunks::<2>();
        let (targets, _) = colour.as_chunks_mut::<2>();
        turn(pairs, (width / 2, height / 2), quarters, targets);
        turned
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A picture in which every pixel and every colour says where it is.
    fn marked(width: u32, height: u32) -> Canvas {
        let mut canvas = Canvas::new(width, height);
        let (light, colour) = canvas.split_mut();
        for (place, value) in light.iter_mut().enumerate() {
            *value = (place % 251) as u8;
        }
        for (place, pair) in colour.as_chunks_mut::<2>().0.iter_mut().enumerate() {
            *pair = [(place % 241) as u8, (place % 239) as u8];
        }
        canvas
    }

    #[test]
    fn four_quarters_are_a_whole() {
        for (width, height) in [(64, 36), (2, 2), (34, 18), (100, 6)] {
            let canvas = marked(width, height);
            let once = canvas.turned(1);
            assert_eq!(once.size(), (height, width));
            // The corner at the top left goes to the top right.
            assert_eq!(once.light()[height as usize - 1], canvas.light()[0]);
            assert_eq!(once.turned(1), canvas.turned(2));
            assert_eq!(once.turned(3), canvas);
            assert_eq!(canvas.turned(2).turned(2), canvas);
            assert_eq!(canvas.turned(4), canvas);
        }
    }

    #[test]
    fn colours_come_out_as_they_went_in() {
        let data = [[80; 4].as_slice(), &[112, 198]].concat();
        let canvas = Canvas::of(2, 2, data).unwrap();
        let pixels = canvas.to_rgba();
        assert_eq!(pixels.len(), 16);
        for (value, wanted) in pixels.iter().zip([200, 40, 40, 255]) {
            assert!(value.abs_diff(wanted) < 3, "{pixels:?}");
        }
        assert_eq!(Canvas::new(2, 2).to_rgba()[..4], [0, 0, 0, 255]);
    }

    #[test]
    fn nobody_can_hand_over_half_a_picture() {
        assert!(Canvas::of(4, 2, vec![0; 12]).is_some());
        assert!(Canvas::of(4, 2, vec![0; 11]).is_none());
        assert!(Canvas::of(3, 2, vec![0; 9]).is_none());
        assert!(Canvas::of(0, 0, Vec::new()).is_none());
    }
}
