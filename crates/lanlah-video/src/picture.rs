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

    /// The largest size of the same shape that is not larger than this one and
    /// fits into `room`. Its sides are even, because colours are stored for
    /// squares of four pixels.
    #[must_use]
    pub fn within(self, room: Self) -> Self {
        let (width, height) = (f64::from(self.width.max(2)), f64::from(self.height.max(2)));
        let scale = (f64::from(room.width) / width)
            .min(f64::from(room.height) / height)
            .min(1.0);
        let even = |side: f64| ((side * scale / 2.0).round() as u32 * 2).max(2);
        Self::new(even(width), even(height))
    }
}

/// A picture the way codecs want it (NV12): the brightness of every pixel, and
/// after that two values of colour for every square of four. The colours are
/// those of high definition television (BT.709, 16 to 235).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Planes {
    size: Size,
    data: Vec<u8>,
}

impl Planes {
    /// A black picture. The sides are made even.
    #[must_use]
    pub fn new(size: Size) -> Self {
        let size = Size::new(size.width & !1, size.height & !1);
        let pixels = size.pixels() as usize;
        let mut data = vec![16; pixels + pixels / 2];
        data[pixels..].fill(128);
        Self { size, data }
    }

    /// How large it is.
    #[must_use]
    pub const fn size(&self) -> Size {
        self.size
    }

    /// The brightness of every pixel, row by row.
    #[must_use]
    pub fn brightness(&self) -> &[u8] {
        &self.data[..self.size.pixels() as usize]
    }

    /// Two values of colour for every square of four pixels, row by row.
    #[must_use]
    pub fn colour(&self) -> &[u8] {
        &self.data[self.size.pixels() as usize..]
    }

    /// Brightness and colour to write to.
    pub(crate) fn split_mut(&mut self) -> (&mut [u8], &mut [u8]) {
        self.data.split_at_mut(self.size.pixels() as usize)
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
    pub(crate) fn paint(&mut self, size: Size, fill: impl FnOnce(&mut Planes)) -> Arc<Planes> {
        self.0.retain(|planes| planes.size() == size);
        let free = self
            .0
            .iter()
            .position(|planes| Arc::strong_count(planes) == 1);
        let mut planes = free.map_or_else(
            || Arc::new(Planes::new(size)),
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
    }

    #[test]
    fn pictures_are_used_again() {
        let mut pool = Pool::default();
        let size = Size::new(64, 32);
        let first = pool.paint(size, |planes| planes.split_mut().0.fill(1));
        let second = pool.paint(size, |planes| planes.split_mut().0.fill(2));
        assert_eq!((first.brightness()[0], second.brightness()[0]), (1, 2));
        let place = Arc::as_ptr(&first);
        drop(first);
        let third = pool.paint(size, |planes| planes.split_mut().0.fill(3));
        assert_eq!(Arc::as_ptr(&third), place);
        assert_eq!(second.brightness()[0], 2);
    }
}
