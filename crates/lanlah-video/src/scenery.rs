//! A made-up screen for tests and for the pictures of the documentation.
//!
//! Dunes drift by at dusk. In a corner there is a number that can still be read
//! after the picture has been shrunk, encoded and decoded, so a test knows which
//! picture arrived. In a storm there is sand in the air, and every picture takes as
//! many bits as that of a game.

use std::time::{SystemTime, UNIX_EPOCH};

use crate::picture::{Planes, Size};

/// Size it is painted in.
const SIZE: Size = Size::new(1280, 720);
/// Side of a square of the number.
const SQUARE: usize = 16;
/// Squares in a row.
const COLUMNS: usize = 16;
/// Bits of the number that is shown. The rest is there to notice mistakes.
const BITS: u32 = 24;
/// Dark and light for a square, for four of them that are next to each other. The differences do
/// not add up to nothing in any way: when two squares of the same kind trade their colours inside
/// of a block, encoders that are in a hurry take that for no change at all.
const INKS: [[u8; 2]; 4] = [[20, 235], [30, 220], [45, 205], [60, 190]];
/// Grains of sand in the air during a storm.
const GRAINS: u32 = 24_000;

/// What can be read in the corner of a landscape.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum Label {
    /// Nothing.
    #[default]
    Nothing,
    /// Which picture it is.
    Number,
    /// When it was painted, see [`Scenery::time`].
    Time,
}

/// Which landscape to paint.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct Scene {
    /// Everybody can have one of their own.
    pub seed: u32,
    /// What can be read in the corner.
    pub label: Label,
    /// Whether a storm makes pictures as large as those of a game.
    pub has_storm: bool,
}

/// Paints a landscape that changes from picture to picture.
#[derive(Clone, Debug)]
pub struct Scenery {
    /// Everybody has a landscape of their own.
    seed: u32,
    has_number: bool,
    has_storm: bool,
    /// The sky never changes.
    sky: Vec<u8>,
    pixels: Vec<u8>,
}

/// A colour with blue first.
type Colour = [f32; 3];

/// The sky from top to bottom, and dunes from the farthest to the nearest.
const HIGH: Colour = [66.0, 44.0, 38.0];
const LOW: Colour = [104.0, 142.0, 214.0];
const DUNES: [(Colour, f32, f32, f32); 4] = [
    ([92.0, 112.0, 168.0], 0.56, 0.035, 6.0),
    ([70.0, 86.0, 138.0], 0.64, 0.050, 14.0),
    ([50.0, 60.0, 100.0], 0.74, 0.065, 30.0),
    ([32.0, 36.0, 60.0], 0.88, 0.080, 64.0),
];

fn mix(a: Colour, b: Colour, share: f32) -> Colour {
    std::array::from_fn(|channel| a[channel] + (b[channel] - a[channel]) * share)
}

fn bytes(colour: Colour) -> [u8; 4] {
    [colour[0] as u8, colour[1] as u8, colour[2] as u8, 255]
}

/// The sky with a low sun.
fn sky() -> Vec<u8> {
    let (width, height) = (SIZE.width as f32, SIZE.height as f32);
    let (sun_x, sun_y, radius) = (width * 0.72, height * 0.46, height * 0.085);
    let mut pixels = Vec::with_capacity(SIZE.pixels() as usize * 4);
    for row in 0..SIZE.height {
        let y = row as f32;
        let share = (y / (height * 0.62)).min(1.0);
        let sky = mix(HIGH, LOW, share * share);
        for column in 0..SIZE.width {
            let distance = (column as f32 - sun_x).hypot(y - sun_y);
            let glow = (-(distance / (radius * 3.2)).powi(2)).exp() * 0.45;
            let disc = (radius - distance + 0.5).clamp(0.0, 1.0);
            let glowing = mix(sky, [150.0, 196.0, 246.0], glow);
            pixels.extend(bytes(mix(glowing, [176.0, 214.0, 250.0], disc)));
        }
    }
    pixels
}

fn check(number: u32) -> u32 {
    (number ^ (number >> 8) ^ (number >> 16) ^ 0xa5) & 0xff
}

impl Scenery {
    /// A landscape. With a number, tests can find out which picture they see.
    #[must_use]
    pub fn new(seed: u32, has_number: bool) -> Self {
        Self {
            seed,
            has_number,
            has_storm: false,
            sky: sky(),
            pixels: vec![255; SIZE.pixels() as usize * 4],
        }
    }

    /// The landscape of a scene.
    #[must_use]
    pub fn of(scene: Scene) -> Self {
        Self {
            has_storm: scene.has_storm,
            ..Self::new(scene.seed, scene.label != Label::Nothing)
        }
    }

    /// The clock of the system in milliseconds, as far as it fits into a label. It
    /// begins again after some hours.
    #[must_use]
    pub fn time() -> u32 {
        let time = SystemTime::now().duration_since(UNIX_EPOCH);
        let time = time.map_or(0, |time| time.as_millis());
        (time & ((1 << BITS) - 1)) as u32
    }

    /// How many milliseconds ago [`Scenery::time`] was this.
    #[must_use]
    pub fn since(time: u32) -> u32 {
        Self::time().wrapping_sub(time) & ((1 << BITS) - 1)
    }

    /// How large all pictures are.
    #[must_use]
    pub const fn size() -> Size {
        SIZE
    }

    /// Paints a picture as it is some seconds after the beginning. Returns four
    /// bytes per pixel, blue first.
    pub fn paint(&mut self, number: u32, seconds: f32) -> &[u8] {
        let (width, height) = (SIZE.width as usize, SIZE.height as usize);
        let phase = self.seed as f32 * 2.4;
        // The ridge of every dune, column by column.
        let ridges: Vec<[f32; 4]> = (0..width)
            .map(|column| {
                std::array::from_fn(|dune| {
                    let (_, top, swell, speed) = DUNES[dune];
                    let x = (column as f32 + seconds * speed) / width as f32;
                    let wave = (x * 5.1 + phase + dune as f32 * 1.7).sin()
                        + 0.45 * (x * 12.7 + phase * 0.7 + dune as f32).sin()
                        + 0.12 * (x * 31.0 + dune as f32 * 2.0).sin();
                    (top + swell * wave) * height as f32
                })
            })
            .collect();
        self.pixels.copy_from_slice(&self.sky);
        for (row, line) in self.pixels.chunks_exact_mut(width * 4).enumerate() {
            let y = row as f32;
            let (line, _) = line.as_chunks_mut::<4>();
            for (pixel, ridges) in line.iter_mut().zip(&ridges) {
                let Some(dune) = ridges.iter().rposition(|ridge| y >= *ridge) else {
                    continue;
                };
                // Light catches the ridge.
                let depth = ((y - ridges[dune]) / 90.0).min(1.0);
                let (colour, ..) = DUNES[dune];
                *pixel = bytes(mix(mix(colour, LOW, 0.16), colour, depth));
            }
        }
        if self.has_storm {
            self.blow(seconds);
        }
        if self.has_number {
            self.write(number);
        }
        &self.pixels
    }

    /// Paints sand that the wind carries along.
    fn blow(&mut self, seconds: f32) {
        let mut noise = self.seed | 1;
        let mut next = move |most: u32| {
            noise = noise.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            (noise >> 12) % most
        };
        for _ in 0..GRAINS {
            let (from, row) = (next(SIZE.width), next(SIZE.height - 2));
            let speed = 300 + next(900);
            let light = next(120) as i16 - 60;
            let way = f64::from(speed) * f64::from(seconds);
            let column = (from + way as u32) % (SIZE.width - 4);
            for row in row..row + 2 {
                let place = ((row * SIZE.width + column) * 4) as usize;
                for part in &mut self.pixels[place..][..12] {
                    *part = (i16::from(*part) + light).clamp(0, 255) as u8;
                }
            }
        }
    }

    /// Paints the number into the upper left corner, as dark and light squares.
    fn write(&mut self, number: u32) {
        let number = number & ((1 << BITS) - 1);
        let bits = number | check(number) << BITS;
        for bit in 0..32 {
            let (left, top) = place(bit);
            let ink = INKS[left / SQUARE % 2 + top / SQUARE % 2 * 2];
            let colour = ink[(bits >> bit & 1) as usize];
            for row in top..top + SQUARE {
                let begin = (row * SIZE.width as usize + left) * 4;
                self.pixels[begin..][..SQUARE * 4].fill(colour);
            }
        }
    }

    /// Reads the number from a picture that has gone a long way, however large
    /// it is now. Returns nothing when it cannot be recognised.
    #[must_use]
    pub fn read(planes: &Planes) -> Option<u32> {
        let size = planes.size();
        let mut bits = 0;
        for bit in 0..32 {
            let (left, top) = place(bit);
            let scaled = |place: usize, from: u32, to: u32| {
                (place + SQUARE / 2) * to as usize / from as usize
            };
            let column = scaled(left, SIZE.width, size.width);
            let row = scaled(top, SIZE.height, size.height);
            let value = planes.brightness()[row * size.width as usize + column];
            match value {
                0..=95 => {}
                150..=255 => bits |= 1 << bit,
                _ => return None,
            }
        }
        let number = bits & ((1 << BITS) - 1);
        (bits >> BITS == check(number)).then_some(number)
    }
}

/// Where the square of a bit is.
fn place(bit: u32) -> (usize, usize) {
    let bit = bit as usize;
    (bit % COLUMNS * SQUARE, bit / COLUMNS * SQUARE)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::codec::Image;
    use crate::convert::{Converter, Tables};
    use crate::picture::{Colours, Pixels};

    #[test]
    fn numbers_can_be_read_in_any_size() {
        let mut scenery = Scenery::new(1, true);
        for number in [0, 1, 0x00ab_cdef, 0x00ff_ffff] {
            let image = Image::Memory(Pixels {
                size: SIZE,
                stride: SIZE.width as usize * 4,
                data: scenery.paint(number, 0.0),
            });
            for height in [720, 480, 360] {
                let size = SIZE.within(Size::new(9999, height));
                let mut tables = Tables::new(size, Colours::Shared);
                Converter::default().take(image, &mut tables).unwrap();
                let mut planes = Planes::new(size, Colours::Shared);
                planes.split_mut().0.copy_from_slice(&tables.brightness);
                assert_eq!(Scenery::read(&planes), Some(number), "{height}");
            }
        }
        assert_eq!(Scenery::read(&Planes::new(SIZE, Colours::Full)), None);
    }
}
