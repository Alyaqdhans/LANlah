//! The mouse pointer. Pictures of screens come without it.

use windows::Win32::Graphics::Direct2D::Common::{
    D2D1_COMPOSITE_MODE_MASK_INVERT, D2D1_COMPOSITE_MODE_SOURCE_OVER,
};
use windows::Win32::Graphics::Direct3D11::{
    D3D11_BIND_SHADER_RESOURCE, D3D11_BOX, ID3D11Texture2D,
};
use windows::Win32::Graphics::Dxgi::Common::DXGI_FORMAT_B8G8R8A8_UNORM;
use windows::Win32::Graphics::Dxgi::{
    DXGI_OUTDUPL_POINTER_SHAPE_INFO, DXGI_OUTDUPL_POINTER_SHAPE_TYPE,
    DXGI_OUTDUPL_POINTER_SHAPE_TYPE_COLOR, DXGI_OUTDUPL_POINTER_SHAPE_TYPE_MASKED_COLOR,
    DXGI_OUTDUPL_POINTER_SHAPE_TYPE_MONOCHROME,
};
use windows_numerics::Matrix3x2;

use super::easel::{Easel, Sheet};
use super::gpu::Texture;
use crate::codec::VideoError;
use crate::picture::Size;

/// What a pointer looks like: four bytes for every pixel, multiplied by its
/// opacity.
#[derive(Debug, PartialEq, Eq)]
struct Look {
    size: Size,
    paint: Vec<u8>,
    /// Where it turns the colours below it into their opposite, as the pointer for
    /// text does.
    turning: Option<Vec<u8>>,
}

const NOTHING: [u8; 4] = [0; 4];
const EVERYTHING: [u8; 4] = [255; 4];

impl Look {
    /// Understands the three ways in which the system describes a pointer.
    fn read(info: &DXGI_OUTDUPL_POINTER_SHAPE_INFO, data: &[u8]) -> Option<Self> {
        let kind = DXGI_OUTDUPL_POINTER_SHAPE_TYPE(info.Type as i32);
        let is_plain = kind == DXGI_OUTDUPL_POINTER_SHAPE_TYPE_MONOCHROME;
        // There are two tables of bits, one below the other.
        let height = if is_plain {
            info.Height / 2
        } else {
            info.Height
        };
        let (width, rows, pitch) = (info.Width as usize, height as usize, info.Pitch as usize);
        let needed = if is_plain {
            width.div_ceil(8)
        } else {
            width * 4
        };
        if width == 0 || rows == 0 || pitch < needed || data.len() < pitch * info.Height as usize {
            return None;
        }
        // What is painted, and whether the colours below are turned around.
        let pixel = |column: usize, row: usize| -> ([u8; 4], bool) {
            if is_plain {
                let bit = |row: usize| data[row * pitch + column / 8] >> (7 - column % 8) & 1 == 1;
                return match (bit(row), bit(rows + row)) {
                    (false, false) => ([0, 0, 0, 255], false),
                    (false, true) => (EVERYTHING, false),
                    (true, is_turning) => (NOTHING, is_turning),
                };
            }
            let place = row * pitch + column * 4;
            let [blue, green, red, last] = [0, 1, 2, 3].map(|channel| data[place + channel]);
            if kind == DXGI_OUTDUPL_POINTER_SHAPE_TYPE_MASKED_COLOR {
                return if last == 0 {
                    ([blue, green, red, 255], false)
                } else {
                    (NOTHING, [blue, green, red] != [0; 3])
                };
            }
            let faded = |value: u8| (u16::from(value) * u16::from(last) / 255) as u8;
            ([faded(blue), faded(green), faded(red), last], false)
        };
        if !(is_plain
            || kind == DXGI_OUTDUPL_POINTER_SHAPE_TYPE_MASKED_COLOR
            || kind == DXGI_OUTDUPL_POINTER_SHAPE_TYPE_COLOR)
        {
            return None;
        }
        let places = || (0..rows).flat_map(|row| (0..width).map(move |column| (column, row)));
        let paint = places().flat_map(|(x, y)| pixel(x, y).0).collect();
        let is_turning = places().any(|(x, y)| pixel(x, y).1);
        let turning = |(x, y)| if pixel(x, y).1 { EVERYTHING } else { NOTHING };
        Some(Self {
            size: Size::new(info.Width, height),
            paint,
            turning: is_turning.then(|| places().flat_map(turning).collect()),
        })
    }
}

/// The part of a pointer that is inside of a picture.
fn overlap(place: (i32, i32), pointer: Size, picture: Size) -> Option<D3D11_BOX> {
    let part = |start: i32, length: u32, end: u32| {
        let end = (i64::from(start) + i64::from(length)).clamp(0, i64::from(end)) as u32;
        let start = start.max(0) as u32;
        (start < end).then_some((start, end))
    };
    let (left, right) = part(place.0, pointer.width, picture.width)?;
    let (top, bottom) = part(place.1, pointer.height, picture.height)?;
    Some(D3D11_BOX {
        left,
        top,
        front: 0,
        right,
        bottom,
        back: 1,
    })
}

struct Shape {
    size: Size,
    paint: Sheet,
    turning: Option<Sheet>,
    /// What was below it before it was painted.
    below: ID3D11Texture2D,
}

/// Paints the pointer on pictures, and takes it off again.
#[derive(Default)]
pub(super) struct Pointer {
    shape: Option<Shape>,
    /// Whether anybody may see it.
    pub(super) is_shown: bool,
    /// Where it is, unless it is hidden.
    pub(super) place: Option<(i32, i32)>,
    /// Where it is painted at the moment.
    painted: Option<D3D11_BOX>,
}

impl Pointer {
    /// The pointer looks different from now on. It must not be painted at the
    /// moment.
    pub(super) fn change(
        &mut self,
        picture: &Texture,
        easel: &Easel,
        info: &DXGI_OUTDUPL_POINTER_SHAPE_INFO,
        data: &[u8],
    ) -> Result<(), VideoError> {
        self.shape = None;
        let Some(look) = Look::read(info, data) else {
            tracing::debug!(?info, "an unknown kind of pointer");
            return Ok(());
        };
        let turning = look.turning.map(|data| easel.sheet(look.size, &data));
        let binding = D3D11_BIND_SHADER_RESOURCE.0;
        self.shape = Some(Shape {
            size: look.size,
            paint: easel.sheet(look.size, &look.paint)?,
            turning: turning.transpose()?,
            below: picture
                .gpu
                .texture(look.size, DXGI_FORMAT_B8G8R8A8_UNORM, binding)?,
        });
        Ok(())
    }

    /// Paints the pointer, and remembers what is below it.
    pub(super) fn paint(
        &mut self,
        picture: &Texture,
        canvas: &Sheet,
        easel: &Easel,
    ) -> Result<(), VideoError> {
        let place = self.place.filter(|_| self.is_shown);
        let (Some(shape), Some(place)) = (&self.shape, place) else {
            return Ok(());
        };
        let Some(area) = overlap(place, shape.size, picture.size) else {
            return Ok(());
        };
        // SAFETY: The area is inside of the picture, and not larger than the
        // texture that receives it.
        unsafe {
            picture.gpu.context.CopySubresourceRegion(
                &shape.below,
                0,
                0,
                0,
                0,
                &picture.inner,
                0,
                Some(&raw const area),
            );
        }
        self.painted = Some(area);
        let paint = (&shape.paint, D2D1_COMPOSITE_MODE_SOURCE_OVER);
        let turning = shape
            .turning
            .as_ref()
            .map(|sheet| (sheet, D2D1_COMPOSITE_MODE_MASK_INVERT));
        let sheets: Vec<_> = [paint].into_iter().chain(turning).collect();
        let place = Matrix3x2::translation(place.0 as f32, place.1 as f32);
        easel.paint(canvas, &place, &sheets)
    }

    /// Takes the pointer off the picture again.
    pub(super) fn wipe(&mut self, picture: &Texture) {
        let (Some(shape), Some(area)) = (&self.shape, self.painted.take()) else {
            return;
        };
        let part = D3D11_BOX {
            left: 0,
            top: 0,
            right: area.right - area.left,
            bottom: area.bottom - area.top,
            ..area
        };
        // SAFETY: Goes back to where it was taken from.
        unsafe {
            picture.gpu.context.CopySubresourceRegion(
                &picture.inner,
                0,
                area.left,
                area.top,
                0,
                &shape.below,
                0,
                Some(&raw const part),
            );
        }
    }

    /// Everything belongs to another graphics adapter now.
    pub(super) fn reset(&mut self) {
        self.shape = None;
        self.painted = None;
    }

    /// The picture was replaced, so the pointer is not painted any more.
    pub(super) fn forget(&mut self) {
        self.painted = None;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn info(
        kind: DXGI_OUTDUPL_POINTER_SHAPE_TYPE,
        (width, height, pitch): (u32, u32, u32),
    ) -> DXGI_OUTDUPL_POINTER_SHAPE_INFO {
        DXGI_OUTDUPL_POINTER_SHAPE_INFO {
            Type: kind.0 as u32,
            Width: width,
            Height: height,
            Pitch: pitch,
            ..DXGI_OUTDUPL_POINTER_SHAPE_INFO::default()
        }
    }

    #[test]
    fn plain_pointers_are_understood() {
        // Black, white, nothing and the opposite, next to each other.
        let info = info(DXGI_OUTDUPL_POINTER_SHAPE_TYPE_MONOCHROME, (4, 2, 4));
        let look = Look::read(&info, &[0b0011_0000, 0, 0, 0, 0b0101_0000, 0, 0, 0]).unwrap();
        assert_eq!(look.size, Size::new(4, 1));
        let paint = [[0, 0, 0, 255], EVERYTHING, NOTHING, NOTHING].concat();
        assert_eq!(look.paint, paint);
        let turning = [NOTHING, NOTHING, NOTHING, EVERYTHING].concat();
        assert_eq!(look.turning, Some(turning));
    }

    #[test]
    fn colourful_pointers_are_understood() {
        let solid = info(DXGI_OUTDUPL_POINTER_SHAPE_TYPE_COLOR, (2, 1, 8));
        let look = Look::read(&solid, &[10, 20, 30, 255, 100, 200, 50, 51]).unwrap();
        assert_eq!(look.paint, [10, 20, 30, 255, 20, 40, 10, 51]);
        assert_eq!(look.turning, None);

        let masked = info(DXGI_OUTDUPL_POINTER_SHAPE_TYPE_MASKED_COLOR, (3, 1, 12));
        let data = [1, 2, 3, 0, 0, 0, 0, 255, 255, 255, 255, 255];
        let look = Look::read(&masked, &data).unwrap();
        assert_eq!(look.paint, [[1, 2, 3, 255], NOTHING, NOTHING].concat());
        assert_eq!(look.turning, Some([NOTHING, NOTHING, EVERYTHING].concat()));
    }

    #[test]
    fn nonsense_is_not_a_pointer() {
        let colour = DXGI_OUTDUPL_POINTER_SHAPE_TYPE_COLOR;
        assert_eq!(Look::read(&info(colour, (2, 2, 8)), &[0; 12]), None);
        assert_eq!(Look::read(&info(colour, (0, 0, 0)), &[]), None);
        assert_eq!(Look::read(&info(colour, (4, 1, 8)), &[0; 16]), None);
        let unknown = DXGI_OUTDUPL_POINTER_SHAPE_TYPE(3);
        assert_eq!(Look::read(&info(unknown, (1, 1, 4)), &[0; 4]), None);
    }

    #[test]
    fn pointers_can_stick_out() {
        let (pointer, picture) = (Size::new(32, 32), Size::new(100, 80));
        let area =
            |place| overlap(place, pointer, picture).map(|a| (a.left, a.top, a.right, a.bottom));
        assert_eq!(area((10, 20)), Some((10, 20, 42, 52)));
        assert_eq!(area((90, 70)), Some((90, 70, 100, 80)));
        assert_eq!(area((100, 0)), None);
        assert_eq!(area((-32, 0)), None);
    }
}
