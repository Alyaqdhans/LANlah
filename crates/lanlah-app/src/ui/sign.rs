//! The sign of LANlah in pixels, for wherever the system shows it.
//!
//! It is the same as `assets/icon/lanlah.svg`, but it also says how things are: its line
//! swings while the user is in a voice, whoever stands on it is hollow while nobody hears
//! them, it is grey while nobody can be reached, and everything lights up when there is
//! something new. It is drawn from distances, so it is sharp in any size.

use iced::Color;

/// Pixels on each side that a system may ask for.
pub(crate) const SIDES: [u32; 7] = [16, 20, 24, 32, 40, 48, 64];
/// The size in the Dock of macOS, which nothing else needs.
pub(crate) const DOCK: Option<u32> = if cfg!(target_os = "macos") {
    Some(512)
} else {
    None
};

/// Units on each side of the drawing.
const SIDE: f32 = 1024.0;
/// Below this size, everything lies exactly on the pixels and is a little thicker.
const SMALL: u32 = 40;
/// How far the line is from the left, its bend, how low it lies, and how wide it is.
const LEFT: f32 = 346.0;
const BEND: f32 = 150.0;
const GROUND: f32 = 748.0;
const WIDTH: f32 = 66.0;
/// Where somebody stands on it, and how large they are.
const MIDDLE: f32 = 664.0;
const HEAD: f32 = 106.0;
/// How far it swings.
const SWAY: f32 = 70.0;

/// How things are.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(crate) struct Mood {
    /// There is something that the user has not seen.
    pub(crate) has_news: bool,
    /// Nobody can be reached.
    pub(crate) is_alone: bool,
    /// The user is in a voice, and this says whether the others hear them.
    pub(crate) is_heard: Option<bool>,
}

/// What it is drawn with.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Paint {
    pub(crate) plate: Color,
    pub(crate) line: Color,
    pub(crate) head: Color,
    pub(crate) grey: Color,
}

/// How far a point is from the edge of a rounded square. Inside it is negative.
fn plate(x: f32, y: f32, margin: f32, radius: f32) -> f32 {
    let half = SIDE / 2.0 - margin - radius;
    let away = |v: f32| (v - SIDE / 2.0).abs() - half;
    let (x, y) = (away(x), away(y));
    x.max(0.0).hypot(y.max(0.0)) + x.max(y).min(0.0) - radius
}

/// Where everything is in a picture of a certain size.
struct Shape {
    /// Units of the drawing in a pixel.
    unit: f32,
    left: f32,
    ground: f32,
    width: f32,
    sway: f32,
    /// The middle of whoever stands on the line, and how large they are.
    head: (f32, f32, f32),
}

impl Shape {
    fn new(side: u32, swings: bool) -> Self {
        let unit = SIDE / side as f32;
        let sway = if swings { SWAY.max(1.4 * unit) } else { 0.0 };
        let (mut left, mut ground, mut width) = (LEFT, GROUND, WIDTH);
        let (mut middle, mut radius) = (MIDDLE, HEAD);
        if side < SMALL {
            let whole = |v: f32| (v / unit).round() * unit;
            (left, ground) = (whole(left), whole(ground));
            width = whole(width).max(2.0 * unit);
            // An odd number of pixels, with one in the middle.
            let half = |v: f32| ((v / unit).floor() + 0.5) * unit;
            (middle, radius) = (half(middle), half(radius).max(2.5 * unit));
        }
        let above = if swings { 0.0 } else { width / 2.0 };
        Self {
            unit,
            left,
            ground,
            width,
            sway,
            head: (middle, ground - above - radius, radius),
        }
    }

    /// How far a point is from the middle of the line.
    fn line(&self, x: f32, y: f32) -> f32 {
        let (turn_x, turn_y) = (self.left + BEND, self.ground - BEND);
        if x < turn_x && y > turn_y {
            return ((x - turn_x).hypot(y - turn_y) - BEND).abs();
        }
        let down = if y <= turn_y {
            (x - self.left).abs()
        } else {
            f32::INFINITY
        };
        if x < turn_x {
            return down;
        }
        // It begins to swing behind the bend, and more and more.
        let length = SIDE - turn_x;
        let height = |x: f32| {
            let share = (x - turn_x).max(0.0) / length;
            let sway = self.sway * (share * 3.0).min(1.0);
            self.ground - sway * (share * 3.0 * std::f32::consts::PI).sin()
        };
        let slope = height(x + 1.0) - height(x);
        down.min((y - height(x)).abs() / 1.0_f32.hypot(slope))
    }
}

/// Draws the sign: red, green, blue and opacity of every pixel, row by row.
pub(crate) fn draw(side: u32, mood: Mood, paint: &Paint) -> Vec<u8> {
    let shape = Shape::new(side, mood.is_heard == Some(true));
    let (margin, corner) = if side < SMALL {
        (0.0, 230.0)
    } else {
        (40.0, 212.0)
    };
    let is_hollow = mood.is_heard == Some(false);
    let (ground, line, head) = match (mood.has_news, mood.is_alone) {
        (true, _) => (paint.line, paint.plate, paint.plate),
        (false, true) => (paint.plate, paint.grey, paint.grey),
        (false, false) => (paint.plate, paint.line, paint.head),
    };
    // How much of a pixel something covers whose edge is that far away.
    let cover = |distance: f32| (0.5 - distance / shape.unit).clamp(0.0, 1.0);
    let byte = |value: f32| (value.clamp(0.0, 1.0) * 255.0).round() as u8;
    let mut pixels = Vec::with_capacity((side * side * 4) as usize);
    for number in 0..side * side {
        let place = |v: u32| (v as f32 + 0.5) * shape.unit;
        let (x, y) = (place(number % side), place(number / side));
        let mut color = ground;
        let mut lay = |over: Color, share: f32| {
            let mix = |from: f32, to: f32| from + (to - from) * share;
            color.r = mix(color.r, over.r);
            color.g = mix(color.g, over.g);
            color.b = mix(color.b, over.b);
        };
        lay(line, cover(shape.line(x, y) - shape.width / 2.0));
        let (head_x, head_y, radius) = shape.head;
        let away = (x - head_x).hypot(y - head_y) - radius;
        lay(head, cover(away));
        if is_hollow {
            lay(ground, cover(away + shape.width * 0.8));
        }
        let opacity = cover(plate(x, y, margin, corner));
        pixels.extend([byte(color.r), byte(color.g), byte(color.b), byte(opacity)]);
    }
    pixels
}

/// The same for a menu bar that fills everything with a colour of its own. Whatever is dark
/// otherwise cannot be seen there, so only the opacity of the pixels counts.
#[cfg_attr(
    not(any(target_os = "macos", test)),
    expect(dead_code, reason = "only macOS has such a menu bar")
)]
pub(crate) fn stencil(side: u32, mood: Mood) -> Vec<u8> {
    let paint = Paint {
        plate: Color::BLACK,
        line: Color::WHITE,
        head: Color::WHITE,
        grey: Color::from_rgb(0.5, 0.5, 0.5),
    };
    let mut pixels = draw(side, mood, &paint);
    for pixel in pixels.as_chunks_mut::<4>().0 {
        let [light, _, _, opacity] = *pixel;
        *pixel = [0, 0, 0, (u16::from(light) * u16::from(opacity) / 255) as u8];
    }
    pixels
}

#[cfg(test)]
mod tests {
    use super::*;

    const PAINT: Paint = Paint {
        plate: Color::BLACK,
        line: Color::from_rgb(1.0, 0.0, 0.0),
        head: Color::WHITE,
        grey: Color::from_rgb(0.5, 0.5, 0.5),
    };

    /// The pixel at a place of the drawing.
    fn at(pixels: &[u8], x: f32, y: f32) -> [u8; 4] {
        let side = (pixels.len() as f32 / 4.0).sqrt();
        let place = |v: f32| (v / SIDE * side) as usize;
        let start = (place(y) * side as usize + place(x)) * 4;
        pixels[start..start + 4].try_into().unwrap()
    }

    #[test]
    fn it_looks_like_the_icon() {
        let pixels = draw(256, Mood::default(), &PAINT);
        assert_eq!(pixels.len(), 256 * 256 * 4);
        assert_eq!(at(&pixels, 4.0, 4.0)[3], 0, "the corners are round");
        assert_eq!(at(&pixels, 700.0, 200.0), [0, 0, 0, 255]);
        for (x, y) in [(LEFT, 300.0), (900.0, GROUND), (391.0, 704.0)] {
            assert_eq!(at(&pixels, x, y), [255, 0, 0, 255], "{x}, {y}");
        }
        assert_eq!(at(&pixels, MIDDLE, 609.0), [255; 4]);
    }

    #[test]
    fn it_says_how_things_are() {
        let draw = |mood| draw(64, mood, &PAINT);
        let news = draw(Mood {
            has_news: true,
            ..Mood::default()
        });
        assert_eq!(at(&news, 700.0, 200.0), [255, 0, 0, 255]);
        assert_eq!(at(&news, MIDDLE, 609.0), [0, 0, 0, 255]);
        let alone = draw(Mood {
            is_alone: true,
            ..Mood::default()
        });
        assert_eq!(at(&alone, LEFT, 300.0), [128, 128, 128, 255]);
        let muted = draw(Mood {
            is_heard: Some(false),
            ..Mood::default()
        });
        assert_eq!(at(&muted, MIDDLE, 609.0), [0, 0, 0, 255], "it is hollow");
        let heard = draw(Mood {
            is_heard: Some(true),
            ..Mood::default()
        });
        assert_ne!(heard, muted);
    }

    #[test]
    fn a_menu_bar_only_sees_what_is_drawn() {
        let quiet = stencil(64, Mood::default());
        assert_eq!(at(&quiet, 700.0, 200.0), [0; 4], "there is no plate");
        assert_eq!(at(&quiet, LEFT, 300.0), [0, 0, 0, 255]);
        let news = Mood {
            has_news: true,
            ..Mood::default()
        };
        let news = stencil(64, news);
        assert_eq!(at(&news, 700.0, 200.0), [0, 0, 0, 255]);
        assert_eq!(at(&news, LEFT, 300.0), [0; 4], "the line is cut out");
        let alone = Mood {
            is_alone: true,
            ..Mood::default()
        };
        assert_eq!(at(&stencil(64, alone), LEFT, 300.0)[3], 128);
    }
}
