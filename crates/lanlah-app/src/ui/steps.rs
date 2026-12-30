//! How people come to the line and leave it.
//!
//! Whoever comes steps onto it: their letter rises out of the line, and their name comes down
//! from it. Whoever goes steps down again, and the others move together to make room or to
//! close the gap.

use std::cell::RefCell;
use std::collections::HashMap;

use iced::advanced::Renderer as _;
use iced::time::Instant;
use iced::{Point, Rectangle, Vector};

use super::list::Key;
use super::motion::{self, GLIDE, Pace, Spring};
use super::wire::WIDTH;
use crate::render::{Afterimage, Renderer};

/// How long somebody takes to step onto the line, and down from it.
const STEP: f32 = 0.45;
const DOWN: f32 = 0.3;

/// What somebody looked like the last time, and where that was in their row.
#[derive(Clone)]
struct Seen {
    at: Point,
    whole: Rectangle,
    image: Afterimage,
}

#[derive(Default)]
pub(super) struct Steps {
    /// Where everybody belongs, from the left side.
    places: HashMap<Key, f32>,
    /// How far they still are from there.
    shifts: HashMap<Key, Spring>,
    /// How far those have come who are stepping onto the line, from 0 to 1.
    coming: HashMap<Key, Spring>,
    /// The same for whoever is stepping down from it.
    gone: Vec<(Spring, Seen)>,
    seen: RefCell<HashMap<Key, Seen>>,
    pace: Pace,
}

impl Steps {
    /// Takes note of who is there now, and where. The keys say as well who has only just come.
    pub(super) fn meet(&mut self, keys: &[(Key, bool)], places: Vec<f32>) {
        let before = std::mem::take(&mut self.places);
        let is_first = before.is_empty();
        self.places = keys.iter().map(|(key, _)| *key).zip(places).collect();
        self.shifts.retain(|key, _| self.places.contains_key(key));
        self.coming.retain(|key, _| self.places.contains_key(key));
        for (key, is_new) in keys {
            match before.get(key) {
                Some(from) => {
                    let way = from - self.places[key];
                    if way.abs() > 0.5 {
                        let shift = self.shifts.entry(*key);
                        shift.or_insert(Spring::at(0.0, GLIDE)).displace(way);
                    }
                }
                None if (*is_new || !is_first) && motion::is_allowed() => {
                    let mut step = Spring::at(0.0, STEP);
                    step.aim(1.0);
                    self.coming.insert(*key, step);
                }
                None => {}
            }
        }
        let seen = self.seen.get_mut();
        let gone = before.keys().filter(|key| !self.places.contains_key(key));
        for seen in gone.filter_map(|key| seen.remove(key)) {
            let mut step = Spring::at(1.0, DOWN);
            step.aim(0.0);
            if step.is_moving() {
                self.gone.push((step, seen));
            }
        }
    }

    pub(super) fn is_moving(&self) -> bool {
        !self.shifts.is_empty() || !self.coming.is_empty() || !self.gone.is_empty()
    }

    /// Moves everybody on. Returns whether another picture is needed.
    pub(super) fn advance(&mut self, now: Instant) -> bool {
        if !self.is_moving() {
            self.pace.rest();
            return false;
        }
        let seconds = self.pace.tick(now);
        for springs in [&mut self.shifts, &mut self.coming] {
            springs.retain(|_, spring| {
                spring.step(seconds);
                spring.is_moving()
            });
        }
        self.gone.retain_mut(|(spring, _)| {
            spring.step(seconds);
            spring.is_moving()
        });
        true
    }

    /// How far somebody still is from their place.
    pub(super) fn shift(&self, key: Key) -> f32 {
        self.shifts.get(&key).map_or(0.0, Spring::value)
    }

    /// How far somebody has come who is stepping onto the line, if they are.
    pub(super) fn step(&self, key: Key) -> Option<f32> {
        self.coming.get(&key).map(Spring::value)
    }

    /// Remembers what somebody looks like, who is drawn there.
    pub(super) fn remember(
        &self,
        renderer: &mut Renderer,
        key: Key,
        origin: Point,
        whole: Rectangle,
        draw: impl FnOnce(&mut Renderer),
    ) {
        let image = renderer.remember(draw);
        let at = whole.position() - (origin - Point::ORIGIN);
        let seen = Seen { at, whole, image };
        self.seen.borrow_mut().insert(key, seen);
    }

    /// Draws whoever is stepping down from the line, which is `stand` below their upper end.
    pub(super) fn draw_gone(
        &self,
        renderer: &mut Renderer,
        viewport: &Rectangle,
        origin: Point,
        stand: f32,
    ) {
        for (step, seen) in &self.gone {
            let at = seen.at + (origin - Point::ORIGIN);
            let there = at - seen.whole.position();
            let whole = seen.whole + there;
            for (clip, way) in sides(whole, stand, *viewport) {
                let shift = there + Vector::new(0.0, (way * (1.0 - step.value())).round());
                let Some(clip) = clip.intersection(viewport) else {
                    continue;
                };
                renderer.with_layer(clip, |renderer| {
                    renderer.with_translation(shift, |renderer| {
                        renderer.recall(&seen.image, &(clip - shift));
                    });
                });
            }
        }
    }
}

/// Both sides of the line at somebody who stands on it: where they can be seen there, and how far
/// that part of them goes until nothing is left. The letter goes down and the name goes up.
pub(super) fn sides(whole: Rectangle, stand: f32, viewport: Rectangle) -> [(Rectangle, f32); 2] {
    let line = whole.y + stand;
    // A wide name may reach over the edge of its place.
    let above = Rectangle {
        y: line - viewport.height,
        ..viewport
    };
    let below = Rectangle {
        y: line + WIDTH,
        ..viewport
    };
    [(above, stand), (below, -stand)]
}

#[cfg(test)]
mod tests {
    use iced::Size;

    use super::*;

    fn seen(steps: &Steps, key: Key) {
        let whole = Rectangle::new(Point::new(40.0, 10.0), Size::new(30.0, 80.0));
        let (at, image) = (Point::new(40.0, 0.0), Afterimage::default());
        steps
            .seen
            .borrow_mut()
            .insert(key, Seen { at, whole, image });
    }

    #[test]
    fn everybody_makes_room_and_closes_the_gap() {
        let mut steps = Steps::default();
        steps.meet(&[(1, false), (2, false)], vec![0.0, 150.0]);
        // Those who were there from the beginning simply stand there.
        assert!(!steps.is_moving());
        steps.meet(
            &[(1, false), (3, false), (2, false)],
            vec![0.0, 100.0, 200.0],
        );
        assert_eq!((steps.shift(1), steps.shift(2)), (0.0, -50.0));
        assert_eq!((steps.step(3), steps.step(1)), (Some(0.0), None));
        for key in 1..=3 {
            seen(&steps, key);
        }
        steps.meet(&[(3, false), (2, false)], vec![0.0, 150.0]);
        assert_eq!(steps.gone.len(), 1);
        let mut now = Instant::now();
        for _ in 0..90 {
            now += std::time::Duration::from_millis(16);
            steps.advance(now);
        }
        assert!(!steps.is_moving() && steps.step(3).is_none());
    }

    #[test]
    fn a_letter_goes_down_and_a_name_goes_up() {
        let viewport = Rectangle::with_size(Size::new(400.0, 300.0));
        let whole = Rectangle::new(Point::new(20.0, 50.0), Size::new(60.0, 90.0));
        let [(above, down), (below, up)] = sides(whole, 60.0, viewport);
        assert_eq!((above.y + above.height, down), (110.0, 60.0));
        assert_eq!((below.y, up), (110.0 + WIDTH, -60.0));
    }
}
