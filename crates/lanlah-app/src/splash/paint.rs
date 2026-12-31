//! Paints a few shapes without a graphics card, because that is what everybody waits for.
//!
//! There are only four of them: a sheet with round corners, what is dark below it, a line and a
//! ball. All edges are soft, and whatever is solid is filled row by row, so that even a picture
//! as large as the screen takes a few milliseconds.

use std::ops::Range;

use iced::{Color, Point, Rectangle, Vector};

/// How soft an edge is, in dots to each side.
const SOFT: f32 = 0.5;

/// How much of every dot a line covers. Where its parts overlap, the larger one counts, or their
/// soft edges would add up to knots.
#[derive(Default)]
pub(super) struct Cover {
    width: usize,
    dots: Vec<f32>,
    /// From where to where something is in each row.
    rows: Vec<(usize, usize)>,
}

impl Cover {
    fn fit(&mut self, width: usize, height: usize) {
        if self.width != width || self.rows.len() != height {
            self.width = width;
            self.dots.clear();
            self.dots.resize(width * height, 0.0);
            self.rows.clear();
            self.rows.resize(height, (usize::MAX, 0));
        }
    }
}

/// Something to paint on. Every dot has its blue, green and red, already multiplied with how much
/// of it is there, and then that. This is how the system wants it.
pub(super) struct Canvas<'a> {
    dots: &'a mut [u32],
    width: usize,
    cover: &'a mut Cover,
}

impl<'a> Canvas<'a> {
    /// Takes rows of this width, and empties them.
    pub(super) fn new(dots: &'a mut [u32], width: usize, cover: &'a mut Cover) -> Self {
        dots.fill(0);
        cover.fit(width, dots.len().checked_div(width).unwrap_or(0));
        Self { dots, width, cover }
    }

    fn height(&self) -> usize {
        self.cover.rows.len()
    }

    /// A sheet with round corners.
    pub(super) fn sheet(&mut self, area: Rectangle, radius: f32, color: Color) {
        self.border(
            area,
            radius,
            |distance| fade(-distance),
            color,
            f32::INFINITY,
        );
    }

    /// The edge of such a sheet, one dot wide and just inside of it.
    pub(super) fn edge(&mut self, area: Rectangle, radius: f32, width: f32, color: Color) {
        let half = width / 2.0;
        let share = |distance: f32| fade(half - (distance + half).abs());
        self.border(area, radius, share, color, width + 1.0);
    }

    /// Fills whatever has a share of the color, which depends on how far it is outside of the
    /// sheet. Deeper inside than `depth`, nothing is looked at one by one.
    fn border(
        &mut self,
        area: Rectangle,
        radius: f32,
        share: impl Fn(f32) -> f32,
        color: Color,
        depth: f32,
    ) {
        let solid = pack(color);
        let is_filled = depth.is_infinite();
        // Beyond that, only one side is close.
        let corner = radius + 2.0;
        let columns = span(area.x - 1.0, area.x + area.width + 1.0, self.width);
        let inner = span(area.x + corner, area.x + area.width - corner, self.width);
        for y in span(area.y - 1.0, area.y + area.height + 1.0, self.height()) {
            let row = &mut self.dots[y * self.width..][..self.width];
            let middle = y as f32 + 0.5;
            let at = |x: usize| Point::new(x as f32 + 0.5, middle);
            let mut look = |x: usize| {
                let share = share(outside(area, radius, at(x)));
                over(&mut row[x], color, share);
            };
            // The same all along the straight part of the top and the bottom.
            let across = outside_level(area, middle);
            if inner.is_empty() {
                columns.clone().for_each(look);
                continue;
            }
            (columns.start..inner.start).for_each(&mut look);
            (inner.end..columns.end).for_each(&mut look);
            let along = share(across);
            if along >= 1.0 && color.a >= 1.0 && is_filled {
                row[inner.clone()].fill(solid);
            } else if along > 0.0 {
                row[inner.clone()]
                    .iter_mut()
                    .for_each(|dot| over(dot, color, along));
            }
        }
    }

    /// What is dark around a sheet that floats, behind everything that is there already.
    pub(super) fn shadow(&mut self, area: Rectangle, radius: f32, reach: f32, strength: f32) {
        let below = Vector::new(0.0, reach * 0.22);
        let dark = area + below;
        let columns = span(dark.x - reach, dark.x + dark.width + reach, self.width);
        for y in span(dark.y - reach, dark.y + dark.height + reach, self.height()) {
            let row = &mut self.dots[y * self.width..][..self.width];
            for x in columns.clone() {
                let dot = &mut row[x];
                let there = (*dot >> 24) as f32 / 255.0;
                if there >= 1.0 {
                    continue;
                }
                let at = Point::new(x as f32 + 0.5, y as f32 + 0.5);
                let away = (outside(dark, radius, at) / reach).clamp(0.0, 1.0);
                let share = strength * (1.0 - away).powi(3) * (1.0 - there);
                *dot += ((share * 255.0) as u32) << 24;
            }
        }
    }

    /// A line through some points with round ends. `half` says how thick it is at each of them, to
    /// both sides. If it is `inside`, it is only seen where something has been painted already.
    pub(super) fn line(&mut self, points: &[(Point, f32)], color: Color, inside: bool) {
        let height = self.height();
        for pair in points.windows(2) {
            let ((from, thin), (to, thick)) = (pair[0], pair[1]);
            let reach = thin.max(thick) + 1.0;
            if reach <= 1.0 {
                continue;
            }
            let way = to - from;
            let length = way.x.mul_add(way.x, way.y * way.y).max(1e-6);
            let columns = span(
                from.x.min(to.x) - reach,
                from.x.max(to.x) + reach,
                self.width,
            );
            if columns.is_empty() {
                continue;
            }
            for y in span(from.y.min(to.y) - reach, from.y.max(to.y) + reach, height) {
                let row = &mut self.cover.dots[y * self.width..][..self.width];
                for x in columns.clone() {
                    let at = Point::new(x as f32 + 0.5, y as f32 + 0.5);
                    let off = at - from;
                    let along = (off.x.mul_add(way.x, off.y * way.y) / length).clamp(0.0, 1.0);
                    let rest = off - way * along;
                    let half = thin + (thick - thin) * along;
                    let share = fade(half - rest.x.hypot(rest.y));
                    row[x] = row[x].max(share);
                }
                let (start, end) = &mut self.cover.rows[y];
                *start = (*start).min(columns.start);
                *end = (*end).max(columns.end);
            }
        }
        for (y, (start, end)) in self.cover.rows.iter_mut().enumerate() {
            if *start >= *end {
                continue;
            }
            let columns = y * self.width + *start..y * self.width + *end;
            let cover = &mut self.cover.dots[columns.clone()];
            for (dot, share) in self.dots[columns].iter_mut().zip(cover) {
                let share = std::mem::take(share);
                if share > 0.0 {
                    let there = if inside {
                        (*dot >> 24) as f32 / 255.0
                    } else {
                        1.0
                    };
                    over(dot, color, share * there);
                }
            }
            (*start, *end) = (usize::MAX, 0);
        }
    }

    /// A ball that is stretched along its way, or pressed flat where `stretch` is below 1. It
    /// always has the same size.
    pub(super) fn ball(&mut self, ball: Ball, color: Color, inside: bool) {
        let Ball {
            middle,
            radius,
            way,
            stretch,
        } = ball;
        if radius <= 0.0 {
            return;
        }
        let (long, short) = (radius * stretch, radius / stretch);
        let reach = long.max(short) + 1.0;
        let columns = span(middle.x - reach, middle.x + reach, self.width);
        for y in span(middle.y - reach, middle.y + reach, self.height()) {
            let row = &mut self.dots[y * self.width..][..self.width];
            for x in columns.clone() {
                let off = Point::new(x as f32 + 0.5, y as f32 + 0.5) - middle;
                let along = off.x.mul_add(way.x, off.y * way.y);
                let across = off.y.mul_add(way.x, -off.x * way.y);
                // How far a dot is outside of an ellipse, close to its edge.
                let near = (along / long).hypot(across / short);
                let slope = (along / (long * long)).hypot(across / (short * short));
                let outside = if near < 0.5 {
                    -radius
                } else {
                    near * (near - 1.0) / slope.max(1e-6)
                };
                let dot = &mut row[x];
                let there = if inside {
                    (*dot >> 24) as f32 / 255.0
                } else {
                    1.0
                };
                over(dot, color, fade(-outside) * there);
            }
        }
    }
}

/// A ball, and how it is stretched.
#[derive(Clone, Copy, Debug)]
pub(super) struct Ball {
    pub(super) middle: Point,
    pub(super) radius: f32,
    /// The direction in which it is longer, of length 1.
    pub(super) way: Vector,
    /// How much longer.
    pub(super) stretch: f32,
}

/// The dots from here to there, as far as there are any.
fn span(from: f32, to: f32, most: usize) -> Range<usize> {
    let from = (from.floor().max(0.0) as usize).min(most);
    let to = (to.ceil().max(0.0) as usize).min(most);
    from..to.max(from)
}

/// How much of a dot is covered whose middle is so far inside of something.
fn fade(inside: f32) -> f32 {
    (inside + SOFT).clamp(0.0, 1.0)
}

/// How far a point is outside of a sheet with round corners. Inside, it is below zero.
fn outside(area: Rectangle, radius: f32, at: Point) -> f32 {
    let middle = area.center();
    let x = (at.x - middle.x).abs() - area.width / 2.0 + radius;
    let y = (at.y - middle.y).abs() - area.height / 2.0 + radius;
    x.max(0.0).hypot(y.max(0.0)) + x.max(y).min(0.0) - radius
}

/// The same where the left and the right side are far away.
fn outside_level(area: Rectangle, y: f32) -> f32 {
    (y - area.center_y()).abs() - area.height / 2.0
}

/// Paints a share of a color over a dot.
fn over(dot: &mut u32, color: Color, share: f32) {
    let share = share * color.a;
    if share <= 0.0 {
        return;
    }
    let [blue, green, red, there] = dot.to_le_bytes();
    let mix = |new: f32, old: u8| (new * 255.0).mul_add(share, f32::from(old) * (1.0 - share));
    let dots = [
        mix(color.b, blue),
        mix(color.g, green),
        mix(color.r, red),
        mix(1.0, there),
    ];
    *dot = u32::from_le_bytes(dots.map(|part| (part + 0.5) as u8));
}

/// A dot that is all of this color.
fn pack(color: Color) -> u32 {
    let part = |part: f32| (part * color.a * 255.0 + 0.5) as u8;
    let there = (color.a * 255.0 + 0.5) as u8;
    u32::from_le_bytes([part(color.b), part(color.g), part(color.r), there])
}

#[cfg(test)]
mod tests {
    use std::f32::consts::PI;

    use super::*;

    const RED: Color = Color::from_rgb(1.0, 0.0, 0.0);
    const WIDTH: usize = 120;

    /// How much of every dot is there, after something has been painted.
    fn painted(paint: impl FnOnce(&mut Canvas<'_>)) -> Vec<f32> {
        let mut dots = vec![0xdead_beef; WIDTH * 100];
        let mut cover = Cover::default();
        paint(&mut Canvas::new(&mut dots, WIDTH, &mut cover));
        assert!(cover.dots.iter().sum::<f32>() < 0.001, "it is reused");
        let there = dots.iter().map(|dot| {
            let [blue, green, red, there] = dot.to_le_bytes();
            assert!(blue <= there && green <= there && red <= there, "{dot:x}");
            f32::from(there) / 255.0
        });
        there.collect()
    }

    fn at(dots: &[f32], x: usize, y: usize) -> f32 {
        dots[y * WIDTH + x]
    }

    fn area(x: f32, y: f32, width: f32, height: f32) -> Rectangle {
        Rectangle {
            x,
            y,
            width,
            height,
        }
    }

    #[test]
    fn a_sheet_is_solid_and_has_round_corners() {
        let dots = painted(|canvas| canvas.sheet(area(10.0, 10.0, 80.0, 60.0), 16.0, RED));
        assert_eq!(at(&dots, 50, 40), 1.0);
        assert_eq!((at(&dots, 10, 40), at(&dots, 9, 40)), (1.0, 0.0));
        assert_eq!((at(&dots, 50, 69), at(&dots, 50, 70)), (1.0, 0.0));
        assert_eq!((at(&dots, 11, 11), at(&dots, 88, 68)), (0.0, 0.0));
        let all: f32 = dots.iter().sum();
        let wanted = 80.0 * 60.0 - (4.0 - PI) * 16.0 * 16.0;
        assert!((all - wanted).abs() < 6.0, "{all} of {wanted}");
    }

    #[test]
    fn an_edge_is_as_wide_as_it_should_be_and_leaves_the_inside_alone() {
        for width in [1.0, 2.0] {
            let dots =
                painted(|canvas| canvas.edge(area(10.0, 10.0, 80.0, 60.0), 16.0, width, RED));
            assert_eq!((at(&dots, 9, 40), at(&dots, 50, 40)), (0.0, 0.0));
            assert!(at(&dots, 10, 40) > 0.99 && at(&dots, 50, 69) > 0.99);
            let all: f32 = dots.iter().sum();
            let around = 2.0 * (48.0 + 28.0) + 2.0 * PI * (16.0 - width / 2.0);
            assert!((all - around * width).abs() < 5.0, "{all} of {around}");
        }
    }

    #[test]
    fn a_sheet_can_be_larger_than_the_paper() {
        let dots = painted(|canvas| canvas.sheet(area(-50.0, -9.0, 900.0, 500.0), 40.0, RED));
        assert!(dots.iter().all(|there| *there > 0.999));
        let dots = painted(|canvas| canvas.sheet(area(500.0, 500.0, 9.0, 9.0), 2.0, RED));
        assert!(dots.iter().sum::<f32>() < 0.001);
    }

    #[test]
    fn pieces_of_a_line_do_not_add_up() {
        let whole = [(Point::new(20.0, 50.0), 3.0), (Point::new(90.0, 50.0), 3.0)];
        let pieces: Vec<_> = (0..=140)
            .map(|step| (Point::new(20.0 + step as f32 * 0.5, 50.0), 3.0))
            .collect();
        let half = RED.scale_alpha(0.5);
        let whole = painted(|canvas| canvas.line(&whole, half, false));
        let pieces = painted(|canvas| canvas.line(&pieces, half, false));
        for (one, other) in whole.iter().zip(&pieces) {
            assert!((one - other).abs() < 0.01);
        }
        let all: f32 = whole.iter().sum();
        let wanted = f32::midpoint(70.0 * 6.0, PI * 9.0);
        assert!((all - wanted).abs() < 4.0, "{all} of {wanted}");
    }

    #[test]
    fn what_is_inside_ends_with_the_sheet() {
        let line = [(Point::new(5.0, 40.0), 4.0), (Point::new(110.0, 40.0), 4.0)];
        let ball = Ball {
            middle: Point::new(90.0, 60.0),
            radius: 12.0,
            way: Vector::new(1.0, 0.0),
            stretch: 1.0,
        };
        let dots = painted(|canvas| {
            canvas.sheet(area(30.0, 20.0, 60.0, 60.0), 0.0, Color::BLACK);
            canvas.line(&line, RED, true);
            canvas.ball(ball, RED, true);
        });
        assert_eq!((at(&dots, 20, 40), at(&dots, 95, 40)), (0.0, 0.0));
        assert_eq!((at(&dots, 95, 60), at(&dots, 50, 40)), (0.0, 1.0));
    }

    #[test]
    fn a_ball_stays_as_large_as_it_is() {
        for stretch in [0.8, 1.0, 1.3] {
            let ball = Ball {
                middle: Point::new(60.0, 50.0),
                radius: 20.0,
                way: Vector::new(0.6, 0.8),
                stretch,
            };
            let all: f32 = painted(|canvas| canvas.ball(ball, RED, false)).iter().sum();
            let wanted = PI * 400.0;
            assert!((all - wanted).abs() < 25.0, "{stretch}: {all} of {wanted}");
        }
    }

    #[test]
    fn a_shadow_is_behind_everything() {
        let sheet = area(40.0, 30.0, 40.0, 40.0);
        let dots = painted(|canvas| {
            canvas.sheet(sheet, 6.0, RED);
            canvas.shadow(sheet, 6.0, 24.0, 0.4);
        });
        assert_eq!(at(&dots, 60, 50), 1.0);
        // It is strongest right below the sheet, and then it fades.
        let below = [71, 78, 84, 90, 96].map(|y| at(&dots, 60, y));
        assert!(below[0] > 0.35 && below[0] < 0.41, "{below:?}");
        assert!(below.is_sorted_by(|one, next| one > next), "{below:?}");
        assert_eq!(at(&dots, 5, 5), 0.0);
    }
}
