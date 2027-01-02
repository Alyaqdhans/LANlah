//! The line that everything hangs on, and the pen that draws it.
//!
//! iced only smooths the edges of shapes for the whole window at a high price.
//! The pen puts a thin transparent rim around everything instead, which looks
//! the same and costs nothing.

use std::f32::consts::{FRAC_PI_2, PI, TAU};

use iced::advanced::graphics::color::pack;
use iced::advanced::graphics::mesh::{Indexed, Mesh, Renderer as _, SolidVertex2D};
use iced::{Color, Point, Rectangle, Transformation, Vector};

use crate::render::Renderer;

/// How thick the line is.
pub(crate) const WIDTH: f32 = 3.0;
/// How thick it is below small things.
pub(crate) const THIN: f32 = 2.0;
/// Radius of its bends.
pub(crate) const BEND: f32 = 20.0;

/// Distance between two points of a swinging string that stay where they are.
const LOBE: f32 = 27.0;
/// Half the width of the rim.
const RIM: f32 = 0.45;
/// Points on a quarter of a circle.
const SMOOTHNESS: usize = 10;

/// The way of a line: straight parts and round bends.
#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct Path {
    points: Vec<Point>,
    /// How far each point is from the first one, along the path.
    distances: Vec<f32>,
}

impl Path {
    /// Leads through some corners, which become round where there is room.
    pub(crate) fn through(corners: &[Point], radius: f32) -> Self {
        let mut path = Self::default();
        for (index, &corner) in corners.iter().enumerate() {
            let before = index.checked_sub(1).and_then(|i| corners.get(i)).copied();
            let after = corners.get(index + 1).copied();
            let (Some(before), Some(after)) = (before, after) else {
                path.add(corner);
                continue;
            };
            let (into, away) = (corner - before, after - corner);
            let radius = radius.min(length(into) / 2.0).min(length(away) / 2.0);
            if radius < 0.5 {
                path.add(corner);
                continue;
            }
            let (into, away) = (unit(into), unit(away));
            let (from, to) = (corner + into * -radius, corner + away * radius);
            // The middle of the circle that touches both sides.
            let middle = from + away * radius;
            for step in 0..=SMOOTHNESS {
                let turn = step as f32 / SMOOTHNESS as f32 * FRAC_PI_2;
                path.add(middle + away * (-radius * turn.cos()) + into * (radius * turn.sin()));
            }
            path.add(to);
        }
        path
    }

    fn add(&mut self, point: Point) {
        let last = self.points.last().zip(self.distances.last());
        let distance = last.map_or(0.0, |(last, sum)| sum + last.distance(point));
        if last.is_some_and(|(last, _)| last.distance(point) < 0.01) {
            return;
        }
        self.points.push(point);
        self.distances.push(distance);
    }

    /// From one end to the other.
    pub(crate) fn length(&self) -> f32 {
        self.distances.last().copied().unwrap_or_default()
    }

    /// The point at a distance from the beginning.
    pub(crate) fn at(&self, distance: f32) -> Point {
        let next = self.distances.partition_point(|known| *known < distance);
        let Some((&to, &end)) = self.points.get(next).zip(self.distances.get(next)) else {
            return self.points.last().copied().unwrap_or(Point::ORIGIN);
        };
        let Some(previous) = next.checked_sub(1) else {
            return to;
        };
        let (from, start) = (self.points[previous], self.distances[previous]);
        from + (to - from) * ((distance - start) / (end - start).max(f32::EPSILON))
    }

    /// How far from the beginning it gets closest to a place.
    pub(crate) fn nearest(&self, place: Point) -> f32 {
        let mut closest = (f32::INFINITY, 0.0);
        for (ends, start) in self.points.windows(2).zip(&self.distances) {
            let (way, to) = (ends[1] - ends[0], place - ends[0]);
            let long = length(way).max(f32::EPSILON);
            let along = ((way.x * to.x + way.y * to.y) / long).clamp(0.0, long);
            let away = (ends[0] + way * (along / long)).distance(place);
            if away < closest.0 {
                closest = (away, start + along);
            }
        }
        closest.1
    }

    /// The stretch between two distances from the beginning.
    pub(crate) fn part(&self, from: f32, to: f32) -> Self {
        let (from, to) = (from.max(0.0), to.min(self.length()));
        let mut part = Self::default();
        if from >= to {
            return part;
        }
        part.add(self.at(from));
        for (point, distance) in self.points.iter().zip(&self.distances) {
            if *distance > from && *distance < to {
                part.add(*point);
            }
        }
        part.add(self.at(to));
        part
    }

    /// Lets one end hang loose: it is pushed aside by up to `push`, less and
    /// less over a stretch of the path.
    pub(crate) fn slack(mut self, is_first_end: bool, stretch: f32, push: Vector) -> Self {
        let length = self.length();
        for (point, distance) in self.points.iter_mut().zip(&self.distances) {
            let from_end = if is_first_end {
                *distance
            } else {
                length - distance
            };
            let share = (1.0 - from_end / stretch).max(0.0);
            *point += push * (share * share);
        }
        self
    }

    /// The same path where something runs along it: `push` says how far it goes to one side at a
    /// distance from its beginning, the right one if `rtl` holds. Distances still count along the
    /// path as it was, so everybody on it stays where they are.
    pub(crate) fn pushed(&self, rtl: bool, push: impl Fn(f32) -> f32) -> Self {
        let mut path = self.fine(3.0);
        let before = path.points.clone();
        for (index, (point, distance)) in path.points.iter_mut().zip(&path.distances).enumerate() {
            let way = push(*distance);
            if way.abs() < 0.01 {
                continue;
            }
            let from = before[index.saturating_sub(1)];
            let to = before[(index + 1).min(before.len() - 1)];
            let along = unit(to - from);
            let aside = if rtl {
                Vector::new(-along.y, along.x)
            } else {
                Vector::new(along.y, -along.x)
            };
            *point += aside * way;
        }
        path
    }

    /// The same path with a point at least every so often, so that it can be
    /// pushed aside smoothly.
    pub(crate) fn fine(&self, spacing: f32) -> Self {
        let mut fine = Self::default();
        let steps = (self.length() / spacing).ceil().max(1.0) as usize;
        let mut marks: Vec<f32> = (0..=steps)
            .map(|step| self.length() * step as f32 / steps as f32)
            .collect();
        marks.extend(&self.distances);
        marks.sort_by(f32::total_cmp);
        for mark in marks {
            fine.add(self.at(mark));
        }
        fine
    }
}

/// A shape around some corners, which go around it clockwise. All of them are round.
pub(crate) fn rounded(corners: &[Point], radius: f32) -> Vec<Point> {
    const STEPS: usize = 5;
    let count = corners.len();
    let mut points = Vec::with_capacity(count * (STEPS + 1));
    for (index, corner) in corners.iter().enumerate() {
        let into = *corner - corners[(index + count - 1) % count];
        let away = corners[(index + 1) % count] - *corner;
        // Up on a screen is smaller, so this is the outside of a shape that goes clockwise.
        let from = (-into.x).atan2(into.y);
        let turn = ((-away.x).atan2(away.y) - from).rem_euclid(TAU);
        points.extend((0..=STEPS).map(|step| {
            let (sin, cos) = (from + turn * step as f32 / STEPS as f32).sin_cos();
            *corner + Vector::new(cos, sin) * radius
        }));
    }
    points
}

fn length(vector: Vector) -> f32 {
    vector.x.hypot(vector.y)
}

fn unit(vector: Vector) -> Vector {
    vector * (1.0 / length(vector).max(f32::EPSILON))
}

/// Draws lines and dots.
pub(crate) struct Pen {
    vertices: Vec<SolidVertex2D>,
    indices: Vec<u32>,
}

impl Pen {
    /// Nothing drawn yet.
    pub(crate) const fn new() -> Self {
        Self {
            vertices: Vec::new(),
            indices: Vec::new(),
        }
    }

    /// A line with round ends.
    pub(crate) fn line(&mut self, path: &Path, width: f32, color: Color) {
        self.strip(path, width, color);
        if let ([first, second, ..], [.., before, last]) = (&*path.points, &*path.points) {
            self.cap(*first, *first - *second, width / 2.0, color);
            self.cap(*last, *last - *before, width / 2.0, color);
        } else if let Some(only) = path.points.first() {
            self.dot(*only, width / 2.0, color);
        }
    }

    /// The round end of a line, which points away from it. It touches the line without lying on
    /// it: soft edges that lie on each other would look like a patch.
    pub(crate) fn cap(&mut self, at: Point, away: Vector, radius: f32, color: Color) {
        const STEPS: u32 = 8;
        let along = unit(away);
        let across = Vector::new(-along.y, along.x);
        let bands = [
            (0.0, 1.0),
            ((radius - RIM).max(0.0), 1.0),
            (radius + RIM, 0.0),
        ];
        let first = self.vertices.len() as u32;
        for step in 0..=STEPS {
            let (sin, cos) = (step as f32 / STEPS as f32 * PI).sin_cos();
            for (distance, opacity) in bands {
                let point = at + across * (cos * distance) + along * (sin * distance);
                self.vertex(point, color.scale_alpha(opacity));
            }
        }
        for step in 0..STEPS {
            for lane in 0..2 {
                let near = first + step * 3 + lane;
                self.quad(near, near + 1, near + 3, near + 4);
            }
        }
    }

    /// A line whose ends touch another one.
    pub(crate) fn strip(&mut self, path: &Path, width: f32, color: Color) {
        let points = &path.points;
        if points.len() < 2 {
            return;
        }
        let half = width / 2.0;
        // From one side to the other: rim, inside, inside, rim.
        let across = [
            (-half - RIM, 0.0),
            (-half + RIM, 1.0),
            (half - RIM, 1.0),
            (half + RIM, 0.0),
        ];
        let first = self.vertices.len() as u32;
        for (index, point) in points.iter().enumerate() {
            let before = points[index.saturating_sub(1)];
            let after = points[(index + 1).min(points.len() - 1)];
            let along = unit(after - before);
            let normal = Vector::new(-along.y, along.x);
            for (offset, opacity) in across {
                self.vertex(*point + normal * offset, color.scale_alpha(opacity));
            }
        }
        for segment in 0..points.len() as u32 - 1 {
            for lane in 0..3 {
                let near = first + segment * 4 + lane;
                self.quad(near, near + 1, near + 4, near + 5);
            }
        }
    }

    /// A line that is not equally thick everywhere: `width` says how thick it is at a distance
    /// from its beginning.
    pub(crate) fn stroke(&mut self, path: &Path, color: Color, width: impl Fn(f32) -> f32) {
        let points = &path.points;
        if points.len() < 2 {
            return;
        }
        let first = self.vertices.len() as u32;
        for (index, (point, distance)) in points.iter().zip(&path.distances).enumerate() {
            let before = points[index.saturating_sub(1)];
            let after = points[(index + 1).min(points.len() - 1)];
            let along = unit(after - before);
            let normal = Vector::new(-along.y, along.x);
            let half = width(*distance) / 2.0;
            for (offset, opacity) in [
                (-half - RIM, 0.0),
                (-half + RIM, 1.0),
                (half - RIM, 1.0),
                (half + RIM, 0.0),
            ] {
                self.vertex(*point + normal * offset, color.scale_alpha(opacity));
            }
        }
        for segment in 0..points.len() as u32 - 1 {
            for lane in 0..3 {
                let near = first + segment * 4 + lane;
                self.quad(near, near + 1, near + 4, near + 5);
            }
        }
        for (end, distance) in [(points.first(), 0.0), (points.last(), path.length())] {
            if let Some(end) = end {
                self.dot(*end, width(distance) / 2.0, color);
            }
        }
    }

    /// What a reed pen leaves when it is put down: a dot with four corners.
    pub(crate) fn nib(&mut self, middle: Point, size: f32, color: Color) {
        let first = self.vertices.len() as u32;
        let sides = [(0.0, -1.0), (1.0, 0.0), (0.0, 1.0), (-1.0, 0.0)];
        self.vertex(middle, color);
        for (reach, opacity) in [((size - RIM).max(0.0), 1.0), (size + RIM, 0.0)] {
            for (x, y) in sides {
                self.vertex(
                    middle + Vector::new(x, y) * reach,
                    color.scale_alpha(opacity),
                );
            }
        }
        for side in 0..4 {
            let next = (side + 1) % 4;
            self.indices
                .extend([first, first + 1 + side, first + 1 + next]);
            self.quad(
                first + 1 + side,
                first + 1 + next,
                first + 5 + side,
                first + 5 + next,
            );
        }
    }

    /// A string that swings between two points, as the eye sees it: too fast to
    /// follow, so there are two of it, with a haze between them.
    pub(crate) fn swing(&mut self, from: Point, to: Point, sway: f32, width: f32, color: Color) {
        self.swing_along(&Path::through(&[from, to], 0.0), sway, width, color);
    }

    /// The same for a string that is not quite straight.
    pub(crate) fn swing_along(&mut self, string: &Path, sway: f32, width: f32, color: Color) {
        let length = string.length();
        if length < 1.0 {
            return;
        }
        let along = unit(string.at(length) - string.at(0.0));
        let across = Vector::new(-along.y, along.x);
        let lobes = (length / LOBE).round().max(1.0);
        let steps = (length / 2.5).ceil().max(2.0) as usize;
        let curve = |side: f32| {
            let mut path = Path::default();
            for step in 0..=steps {
                let share = step as f32 / steps as f32;
                let height = (share * lobes * PI).sin() * sway * side;
                path.add(string.at(share * length) + across * height);
            }
            path
        };
        let (one, other) = (curve(1.0), curve(-1.0));
        let first = self.vertices.len() as u32;
        for path in [&one, &other] {
            for step in 0..=steps {
                let distance = path.length() * step as f32 / steps as f32;
                self.vertex(path.at(distance), color.scale_alpha(0.16));
            }
        }
        let count = steps as u32;
        for step in first..first + count {
            self.quad(step, step + 1, step + count + 1, step + count + 2);
        }
        // Two strings are as much copper as one.
        let thin = width * (1.0 - 0.4 * (sway / width).min(1.0));
        self.strip(&one, thin, color);
        self.strip(&other, thin, color);
    }

    /// Fills what lies between two lines with the same number of points.
    pub(crate) fn haze(&mut self, one: &[Point], other: &[Point], color: Color) {
        let first = self.vertices.len() as u32;
        for (a, b) in one.iter().zip(other) {
            self.vertex(*a, color);
            self.vertex(*b, color);
        }
        for step in 1..one.len().min(other.len()) as u32 {
            let near = first + 2 * (step - 1);
            self.quad(near, near + 1, near + 2, near + 3);
        }
    }

    /// Fills a shape that bulges everywhere, such as a box with round corners. Its points go around
    /// it in any direction.
    pub(crate) fn fill(&mut self, points: &[Point], color: Color) {
        let count = points.len();
        if count < 3 {
            return;
        }
        let sum = points
            .iter()
            .fold(Vector::ZERO, |sum, point| sum + (*point - Point::ORIGIN));
        let middle = Point::ORIGIN + sum * (1.0 / count as f32);
        let first = self.vertices.len() as u32;
        self.vertex(middle, color);
        for (index, point) in points.iter().enumerate() {
            let (before, after) = (
                points[(index + count - 1) % count],
                points[(index + 1) % count],
            );
            let along = unit(after - before);
            let aside = Vector::new(-along.y, along.x);
            let out = *point - middle;
            let aside = if aside.x * out.x + aside.y * out.y < 0.0 {
                aside * -1.0
            } else {
                aside
            };
            // Something tiny has nothing but soft edges.
            let rim = RIM.min(length(out) * 0.5);
            self.vertex(*point + aside * -rim, color);
            self.vertex(*point + aside * RIM, color.scale_alpha(0.0));
        }
        for index in 0..count as u32 {
            let (near, next) = (
                first + 1 + index * 2,
                first + 1 + (index + 1) % count as u32 * 2,
            );
            self.indices.extend([first, near, next]);
            self.quad(near, near + 1, next, next + 1);
        }
    }

    /// A round dot.
    pub(crate) fn dot(&mut self, middle: Point, radius: f32, color: Color) {
        self.ring(middle, 0.0, radius, color);
    }

    /// A dot with a hole.
    pub(crate) fn ring(&mut self, middle: Point, hole: f32, radius: f32, color: Color) {
        let steps = ((radius * 3.0) as u32).clamp(12, 48);
        let bands = [
            ((hole - RIM).max(0.0), if hole > 0.0 { 0.0 } else { 1.0 }),
            (if hole > 0.0 { hole + RIM } else { 0.0 }, 1.0),
            ((radius - RIM).max(0.0), 1.0),
            (radius + RIM, 0.0),
        ];
        let first = self.vertices.len() as u32;
        for step in 0..=steps {
            let (sin, cos) = (step as f32 / steps as f32 * TAU).sin_cos();
            for (distance, opacity) in bands {
                let point = middle + Vector::new(cos * distance, sin * distance);
                self.vertex(point, color.scale_alpha(opacity));
            }
        }
        for step in 0..steps {
            for lane in 0..3 {
                let near = first + step * 4 + lane;
                self.quad(near, near + 1, near + 4, near + 5);
            }
        }
    }

    fn vertex(&mut self, point: Point, color: Color) {
        self.vertices.push(SolidVertex2D {
            position: [point.x, point.y],
            color: pack(color),
        });
    }

    fn quad(&mut self, a: u32, b: u32, c: u32, d: u32) {
        self.indices.extend([a, b, c, b, d, c]);
    }

    /// Whether everything that has been drawn is complete and somewhere.
    #[cfg(test)]
    pub(super) fn is_sound(&self) -> bool {
        let count = self.vertices.len() as u32;
        self.indices.len().is_multiple_of(3)
            && self.indices.iter().all(|index| *index < count)
            && self
                .vertices
                .iter()
                .all(|vertex| vertex.position.iter().all(|place| place.is_finite()))
    }

    /// Puts everything on screen, below the text that is drawn there.
    pub(crate) fn finish(self, renderer: &mut Renderer, clip: Rectangle) {
        if self.indices.is_empty() {
            return;
        }
        renderer.draw_mesh(Mesh::Solid {
            buffers: Indexed {
                vertices: self.vertices,
                indices: self.indices,
            },
            transformation: Transformation::IDENTITY,
            clip_bounds: clip,
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn corner() -> Path {
        let corners = [
            Point::new(0.0, 0.0),
            Point::new(100.0, 0.0),
            Point::new(100.0, 80.0),
        ];
        Path::through(&corners, 20.0)
    }

    #[test]
    fn corners_become_round() {
        let path = corner();
        // Two straight parts of 80 and 60, and a quarter of a circle.
        let expected = 80.0 + 60.0 + 20.0 * FRAC_PI_2;
        assert!((path.length() - expected).abs() < 0.2, "{}", path.length());
        assert!(!path.points.contains(&Point::new(100.0, 0.0)));
        let middle = path.at(80.0 + 10.0 * FRAC_PI_2);
        let distance = middle.distance(Point::new(80.0, 20.0));
        assert!((distance - 20.0).abs() < 0.2, "{middle:?}");
    }

    #[test]
    fn a_path_knows_where_it_passes_a_place() {
        let path = corner();
        assert!((path.nearest(Point::new(30.0, 12.0)) - 30.0).abs() < 0.01);
        assert!(path.nearest(Point::new(-9.0, 3.0)) < 0.01);
        let end = path.nearest(Point::new(104.0, 500.0));
        assert!((end - path.length()).abs() < 0.01);
        // It is the same place that it finds from there.
        let middle = path.length() / 2.0;
        assert!((path.nearest(path.at(middle)) - middle).abs() < 0.1);
    }

    #[test]
    fn bends_shrink_where_there_is_no_room() {
        let corners = [
            Point::new(0.0, 0.0),
            Point::new(10.0, 0.0),
            Point::new(10.0, 6.0),
            Point::new(30.0, 6.0),
        ];
        let path = Path::through(&corners, 20.0);
        assert!(path.points.iter().all(|p| (0.0..=30.0).contains(&p.x)));
        assert!(path.points.iter().all(|p| (0.0..=6.0).contains(&p.y)));
        assert_eq!(path.at(0.0), corners[0]);
        assert_eq!(path.at(1000.0), corners[3]);
    }

    #[test]
    fn a_part_begins_and_ends_where_it_should() {
        let path = corner();
        let part = path.part(10.0, path.length() - 5.0);
        assert!(part.at(0.0).distance(Point::new(10.0, 0.0)) < 0.01);
        assert!(part.at(1000.0).distance(Point::new(100.0, 75.0)) < 0.01);
        assert!((part.length() - (path.length() - 15.0)).abs() < 0.1);
        assert_eq!(path.part(50.0, 40.0), Path::default());
    }

    #[test]
    fn only_the_loose_end_moves() {
        let path = corner().fine(4.0);
        let end = path.length();
        let loose = path.clone().slack(true, 30.0, Vector::new(0.0, 9.0));
        assert_eq!(loose.points[0], Point::new(0.0, 9.0));
        assert_eq!(loose.at(end), path.at(end));
        assert_eq!(loose.points.len(), path.points.len());
    }

    #[test]
    fn a_wave_goes_to_the_outside_and_moves_nobody() {
        for (rtl, side) in [(false, 1.0), (true, -1.0)] {
            // Up, and then along the top of a page.
            let corners = [(0.0, 300.0), (0.0, 0.0), (400.0 * side, 0.0)];
            let path = Path::through(&corners.map(|(x, y)| Point::new(x, y)), BEND);
            let wave = path.pushed(rtl, |distance| {
                7.0 * (-((distance - 500.0) / 20.0).powi(2)).exp()
            });
            let (still, high) = (path.at(500.0), wave.at(500.0));
            assert!(
                (high.x - still.x).abs() < 0.3 && (high.y + 7.0).abs() < 0.1,
                "{high:?}"
            );
            assert!((wave.length() - path.length()).abs() < 0.5);
            assert!(wave.at(620.0).distance(path.at(620.0)) < 0.1);
            // Where it still leads up, the wave is on the side of the list.
            let early = path.pushed(rtl, |distance| if distance < 200.0 { 7.0 } else { 0.0 });
            assert!((early.at(100.0).x + 7.0 * side).abs() < 0.1);
        }
    }

    #[test]
    fn corners_of_a_shape_are_round_and_nothing_is_cut_off() {
        let corners = [(10.0, 10.0), (50.0, 10.0), (50.0, 30.0), (10.0, 30.0)];
        let shape = rounded(&corners.map(|(x, y)| Point::new(x, y)), 4.0);
        let [left, right, top, bottom] = shape.iter().fold(
            [f32::MAX, f32::MIN, f32::MAX, f32::MIN],
            |[left, right, top, bottom], point| {
                [
                    left.min(point.x),
                    right.max(point.x),
                    top.min(point.y),
                    bottom.max(point.y),
                ]
            },
        );
        let sides = [left - 6.0, right - 54.0, top - 6.0, bottom - 34.0];
        assert!(sides.iter().all(|far| far.abs() < 0.01), "{sides:?}");
        let corner = Point::new(6.0, 6.0);
        assert!(shape.iter().all(|point| point.distance(corner) > 1.5));
    }

    #[test]
    fn everything_drawn_is_complete() {
        let mut pen = Pen::new();
        pen.line(&corner(), WIDTH, Color::WHITE);
        pen.ring(Point::ORIGIN, 4.0, 8.0, Color::WHITE);
        let (from, to) = (Point::new(10.0, 50.0), Point::new(90.0, 50.0));
        pen.swing(from, to, 6.0, WIDTH, Color::WHITE);
        pen.swing(from, from, 6.0, WIDTH, Color::WHITE);
        pen.haze(&[from, to], &[to, from], Color::WHITE);
        pen.haze(&[from], &[to], Color::WHITE);
        pen.haze(&[], &[], Color::WHITE);
        pen.stroke(&corner(), Color::WHITE, |distance| 3.0 + distance / 20.0);
        pen.stroke(&Path::default(), Color::WHITE, |_| 3.0);
        pen.nib(from, 8.0, Color::WHITE);
        pen.fill(&corner().points, Color::WHITE);
        pen.fill(&[from, to], Color::WHITE);
        pen.fill(&[from, from, from], Color::WHITE);
        assert!(pen.is_sound());
    }
}
