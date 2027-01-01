//! Pictures in memory.

use std::sync::Arc;

/// Width and height in pixels.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct Size {
    /// From left to right.
    pub width: u32,
    /// From top to bottom.
    pub height: u32,
}

impl Size {
    /// Makes a size.
    #[must_use]
    pub const fn new(width: u32, height: u32) -> Self {
        Self { width, height }
    }

    /// How many pixels there are.
    #[must_use]
    pub const fn pixels(self) -> u64 {
        self.width as u64 * self.height as u64
    }

    /// The size of all blocks of 16 pixels that a picture touches. Graphics
    /// adapters encode nothing smaller.
    #[cfg(any(windows, target_os = "linux", test))]
    #[must_use]
    pub(crate) const fn in_blocks(self) -> Self {
        Self::new(
            self.width.next_multiple_of(16),
            self.height.next_multiple_of(16),
        )
    }

    /// The largest size of the same shape that fits into `room`, even if it is
    /// larger than this one.
    #[must_use]
    pub(crate) fn around(self, room: Self) -> Self {
        let scale = |side: u32, room: u32| f64::from(room) / f64::from(side.max(1));
        let scale = scale(self.width, room.width).min(scale(self.height, room.height));
        let side = |side: u32| ((f64::from(side) * scale) as u32).max(1);
        Self::new(side(self.width), side(self.height))
    }

    /// The part that is inside of both sizes.
    #[must_use]
    pub(crate) fn overlap(self, other: Self) -> Self {
        Self::new(self.width.min(other.width), self.height.min(other.height))
    }

    /// The largest size of the same shape that is not larger than this one and
    /// fits into `room`. Its sides are even, because colours are stored for
    /// squares of four pixels.
    #[must_use]
    pub fn within(self, room: Self) -> Self {
        let (part, whole) = self.scale(room);
        self.scaled(part.min(whole), whole)
    }

    /// The same, but it may be larger than this one. That says how large something is seen of
    /// which only the shape is known.
    #[must_use]
    pub fn filling(self, room: Self) -> Self {
        let (part, whole) = self.scale(room);
        self.scaled(part, whole)
    }

    /// What all sides have to be multiplied with and divided by, so that they fit into `room`.
    fn scale(self, room: Self) -> (u64, u64) {
        let sides = |size: Self| (u64::from(size.width), u64::from(size.height));
        let (width, height) = sides(Self::new(self.width.max(2), self.height.max(2)));
        let (across, down) = sides(room);
        if across * height <= down * width {
            (across, width)
        } else {
            (down, height)
        }
    }

    fn scaled(self, part: u64, whole: u64) -> Self {
        // The closest even number. This is exact, so everybody who calculates it gets the same.
        let even = |side: u32| {
            let twice = (u64::from(side.max(2)) * part + whole) / (2 * whole);
            u32::try_from(2 * twice).map_or(u32::MAX - 1, |side| side.max(2))
        };
        Self::new(even(self.width), even(self.height))
    }
}

/// How many colours a picture has.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum Colours {
    /// One for every square of four pixels, which is enough for films (4:2:0).
    #[default]
    Shared,
    /// One for every pixel, which keeps small coloured letters clear (4:4:4).
    Full,
}

impl Colours {
    /// How many there are in a picture, from left to right and from top to bottom.
    #[must_use]
    pub const fn count(self, size: Size) -> Size {
        match self {
            Self::Shared => Size::new(size.width / 2, size.height / 2),
            Self::Full => size,
        }
    }
}

/// A picture the way codecs want it: the brightness of every pixel, and after that
/// two values for every colour. They are those of high definition television
/// (BT.709, 16 to 235).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Planes {
    size: Size,
    colours: Colours,
    data: Vec<u8>,
}

/// How a picture for codecs lies in memory that somebody else has made.
#[cfg(any(windows, target_os = "linux", test))]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct Layout {
    /// Bytes from one row to the next.
    pub(crate) stride: usize,
    /// Rows of brightness. The rows of colour follow.
    pub(crate) rows: usize,
    /// Columns and rows that are left out at the beginning.
    pub(crate) corner: (usize, usize),
}

impl Planes {
    /// A black picture. The sides are made even.
    #[must_use]
    pub fn new(size: Size, colours: Colours) -> Self {
        Self::plain(size, colours, [16, 128, 128])
    }

    /// A picture that has the same brightness, blue and red everywhere. The sides are
    /// made even.
    #[must_use]
    pub fn plain(size: Size, colours: Colours, [brightness, blue, red]: [u8; 3]) -> Self {
        let size = Size::new(size.width & !1, size.height & !1);
        let pixels = size.pixels() as usize;
        let mut data = vec![brightness; pixels];
        data.extend([blue, red].repeat(colours.count(size).pixels() as usize));
        Self {
            size,
            colours,
            data,
        }
    }

    /// A picture with these values, the brightness first. Returns nothing if there are not as many
    /// as there should be.
    #[must_use]
    pub fn of(size: Size, colours: Colours, data: Vec<u8>) -> Option<Self> {
        let is_even = size.width.is_multiple_of(2) && size.height.is_multiple_of(2);
        let values = size.pixels() + 2 * colours.count(size).pixels();
        (is_even && data.len() as u64 == values).then_some(Self {
            size,
            colours,
            data,
        })
    }

    /// How large it is.
    #[must_use]
    pub const fn size(&self) -> Size {
        self.size
    }

    /// How many colours it has.
    #[must_use]
    pub const fn colours(&self) -> Colours {
        self.colours
    }

    /// The brightness of every pixel, row by row.
    #[must_use]
    pub fn brightness(&self) -> &[u8] {
        &self.data[..self.size.pixels() as usize]
    }

    /// Two values for every colour, row by row: how blue it is, and how red.
    #[must_use]
    pub fn colour(&self) -> &[u8] {
        &self.data[self.size.pixels() as usize..]
    }

    /// Changes the brightness of every pixel, by its column and row.
    pub fn draw(&mut self, brightness: impl Fn(u32, u32) -> u8) {
        let width = self.size.width as usize;
        let (pixels, _) = self.split_mut();
        for (y, row) in (0..).zip(pixels.chunks_exact_mut(width.max(1))) {
            for (x, pixel) in (0..).zip(row) {
                *pixel = brightness(x, y);
            }
        }
    }

    /// Brightness and colour to write to.
    pub(crate) fn split_mut(&mut self) -> (&mut [u8], &mut [u8]) {
        self.data.split_at_mut(self.size.pixels() as usize)
    }

    /// Takes over a part of a picture that may be larger. Both have shared colours.
    #[cfg(any(windows, target_os = "linux", test))]
    pub(crate) fn cut(&mut self, data: &[u8], layout: Layout) {
        debug_assert_eq!(self.colours, Colours::Shared);
        let width = self.size.width as usize;
        // Colours belong to squares of four pixels.
        let (left, top) = (layout.corner.0 & !1, layout.corner.1 & !1);
        let row = |row: usize| &data[row * layout.stride + left..][..width];
        let (brightness, colour) = self.split_mut();
        for (number, target) in brightness.chunks_exact_mut(width).enumerate() {
            target.copy_from_slice(row(top + number));
        }
        for (number, target) in colour.chunks_exact_mut(width).enumerate() {
            target.copy_from_slice(row(layout.rows + top / 2 + number));
        }
    }
}

/// A picture the way screens want it: four bytes for every pixel, blue first.
#[derive(Clone, Copy, Debug)]
pub struct Pixels<'a> {
    /// How large it is.
    pub size: Size,
    /// Bytes from one row to the next.
    pub stride: usize,
    /// All rows.
    pub data: &'a [u8],
}

impl<'a> Pixels<'a> {
    /// A row of the picture.
    pub(crate) fn row(&self, row: usize) -> &'a [u8] {
        &self.data[row * self.stride..][..self.size.width as usize * 4]
    }
}

/// Pictures that are used again and again, because making room for a new one
/// takes longer than filling it.
#[derive(Debug, Default)]
pub(crate) struct Pool(Vec<Arc<Planes>>);

impl Pool {
    /// Most pictures that are kept.
    const MOST: usize = 6;

    /// Lets `fill` paint a picture that nobody looks at any more.
    pub(crate) fn paint(
        &mut self,
        size: Size,
        colours: Colours,
        fill: impl FnOnce(&mut Planes),
    ) -> Arc<Planes> {
        self.0
            .retain(|planes| (planes.size(), planes.colours()) == (size, colours));
        let free = self
            .0
            .iter()
            .position(|planes| Arc::strong_count(planes) == 1);
        let mut planes = free.map_or_else(
            || Arc::new(Planes::new(size, colours)),
            |place| self.0.swap_remove(place),
        );
        // Nobody else has it, so this never copies.
        fill(Arc::make_mut(&mut planes));
        if self.0.len() < Self::MOST {
            self.0.push(Arc::clone(&planes));
        }
        planes
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sizes_keep_their_shape_and_never_grow() {
        let screen = Size::new(1920, 1080);
        assert_eq!(screen.within(Size::new(1280, 720)), Size::new(1280, 720));
        assert_eq!(screen.within(Size::new(5000, 5000)), screen);
        assert_eq!(screen.within(Size::new(1000, 5000)), Size::new(1000, 562));
        let odd = Size::new(1367, 769).within(Size::new(4000, 4000));
        assert_eq!((odd.width % 2, odd.height % 2), (0, 0));
        assert_eq!(Size::new(0, 0).within(screen), Size::new(2, 2));
        assert_eq!(screen.in_blocks(), Size::new(1920, 1088));
        let upright = Size::new(90, 160).around(Size::new(1280, 720));
        assert_eq!(upright, Size::new(405, 720));
        let most = Size::new(u32::MAX, u32::MAX);
        assert_eq!(most.within(most), Size::new(u32::MAX - 1, u32::MAX - 1));
    }

    #[test]
    fn a_shape_is_enough_to_know_how_large_something_is_seen() {
        let wide = Size::new(16, 9);
        assert_eq!(wide.filling(Size::new(1920, 1080)), Size::new(1920, 1080));
        assert_eq!(wide.filling(Size::new(1387, 780)), Size::new(1386, 780));
        assert_eq!(wide.filling(Size::new(400, 9999)), Size::new(400, 226));
        // The other side finds the same, although it calculates with the size of the screen.
        for (width, height) in [(1920, 1080), (2560, 1440), (3840, 2160)] {
            for room in 100..1000 {
                let room = Size::new(room * 16 / 9 + room % 7, room);
                let screen = Size::new(width, height);
                assert_eq!(screen.within(room), wide.filling(room), "{room:?}");
            }
        }
    }

    #[test]
    fn parts_of_larger_pictures_are_taken_over() {
        // Eight columns, of which six are real, and four rows with the colours of
        // two below them. Every value says where it comes from.
        let data: Vec<u8> = (0..6)
            .flat_map(|row| (0..8).map(move |column| row * 10 + column))
            .collect();
        let layout = Layout {
            stride: 8,
            rows: 4,
            corner: (2, 2),
        };
        let mut planes = Planes::new(Size::new(4, 2), Colours::Shared);
        planes.cut(&data, layout);
        assert_eq!(planes.brightness(), [22, 23, 24, 25, 32, 33, 34, 35]);
        assert_eq!(planes.colour(), [52, 53, 54, 55]);
    }

    #[test]
    fn pictures_are_used_again() {
        let mut pool = Pool::default();
        let size = Size::new(64, 32);
        let mut paint =
            |colours, value| pool.paint(size, colours, |planes| planes.split_mut().0.fill(value));
        let first = paint(Colours::Shared, 1);
        let second = paint(Colours::Shared, 2);
        assert_eq!((first.brightness()[0], second.brightness()[0]), (1, 2));
        let place = Arc::as_ptr(&first);
        drop(first);
        let third = paint(Colours::Shared, 3);
        assert_eq!(Arc::as_ptr(&third), place);
        assert_eq!(second.brightness()[0], 2);
        assert_eq!(paint(Colours::Full, 4).colour().len(), 2 * 64 * 32);
    }
}
