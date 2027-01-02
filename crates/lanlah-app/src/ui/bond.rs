//! What holds the line together, and where it breaks.
//!
//! A line is whole until it has come to those it leads to. If nobody is there, it breaks: both of
//! its ends spring back and swing, and crumbs fly off. Whatever is written then waits on the loose
//! end. When somebody comes back, the ends meet again, and all of that runs to them.

use iced::{Color, Point, Vector};

use super::motion::{GLIDE, Spring};
use super::sparks::{LOOSE, Sparks};
use super::switchboard::Connection;
use super::wire::{Path, Pen};

/// How long it takes until a line that breaks is open.
const SNAP: f32 = 0.18;
/// How much of a gap may still be there when it counts as closed.
const CLOSED: f32 = 0.05;
/// How far the loose end hangs to the side, and over which stretch.
const ASIDE: f32 = 11.0;
const BENT: f32 = 34.0;
/// How far crumbs fly to each side, and up.
const REACH: Vector = Vector::new(56.0, 34.0);

/// Where a line is open, and how its two ends hang there.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct Gap {
    /// Up to where it leads, from its beginning.
    pub(super) near: f32,
    /// From where it goes on.
    pub(super) far: f32,
    /// How far each of them is pushed aside.
    push: [Vector; 2],
}

impl Gap {
    /// Both parts of a line of which so much is there, and how far from its beginning each of them
    /// starts.
    pub(super) fn parts(&self, line: &Path, tip: f32) -> [(f32, Path); 2] {
        let near = line.part(0.0, self.near.min(tip)).fine(5.0);
        let far = line.part(self.far, tip).fine(5.0);
        [
            (0.0, near.slack(false, LOOSE, self.push[0])),
            (self.far, far.slack(true, BENT, self.push[1])),
        ]
    }
}

/// How the line holds.
#[derive(Debug)]
pub(super) struct Bond {
    /// Which conversation the line leads to.
    key: u64,
    /// Whether it is still on its way there.
    is_coming: bool,
    /// How far it is open, from 0 to 1.
    open: Spring,
    /// What flies off because it has just broken.
    sparks: Option<Sparks>,
    /// Whether its ends are about to meet again, and what can be seen when they do.
    joins: bool,
    glint: Option<Sparks>,
    /// Messages that wait on the loose end.
    waiting: usize,
}

impl Bond {
    /// A line that has to be laid first.
    pub(super) const fn new() -> Self {
        Self {
            key: 0,
            is_coming: true,
            open: Spring::at(0.0, GLIDE),
            sparks: None,
            joins: false,
            glint: None,
            waiting: 0,
        }
    }

    /// Breaks or closes, as the connection is. `has_come` says whether the line is where it leads,
    /// and `waiting` how many messages lie on it. Returns how many of them can run on because
    /// somebody has come back.
    pub(super) fn heed(&mut self, connection: Connection, has_come: bool, waiting: usize) -> usize {
        if std::mem::replace(&mut self.key, connection.key) != connection.key {
            // On its way to somebody else, it is whole again.
            self.is_coming = true;
        }
        self.is_coming &= !(has_come && self.is_closed());
        let was_open = self.is_open();
        let is_open = connection.is_cut && !self.is_coming;
        if is_open && !was_open {
            self.open.take(SNAP);
            self.sparks = Sparks::new();
        } else if was_open && !is_open {
            self.open.take(GLIDE);
        }
        self.open.aim(if is_open { 1.0 } else { 0.0 });
        let is_back = was_open && !is_open && !self.is_coming;
        self.joins = is_back || (self.joins && !is_open && !self.is_coming);
        if is_open {
            self.waiting = waiting;
        } else if is_back {
            return std::mem::take(&mut self.waiting);
        } else if self.is_closed() {
            self.waiting = 0;
        }
        0
    }

    /// Whether it is broken, or about to be.
    pub(super) fn is_open(&self) -> bool {
        self.open.aims_at(1.0)
    }

    /// How far it is open, from 0 to 1.
    pub(super) const fn share(&self) -> f32 {
        self.open.value()
    }

    fn is_closed(&self) -> bool {
        self.open.value() < CLOSED
    }

    /// How many messages wait on the loose end.
    pub(super) const fn waiting(&self) -> usize {
        self.waiting
    }

    pub(super) fn is_moving(&self) -> bool {
        self.open.is_moving() || self.sparks.is_some() || self.glint.is_some()
    }

    pub(super) fn step(&mut self, seconds: f32) {
        self.open.step(seconds);
        self.sparks.take_if(|sparks| !sparks.step(seconds));
        self.glint.take_if(|glint| !glint.fade(seconds));
        if self.joins && self.is_closed() {
            self.joins = false;
            self.glint = Sparks::glint();
        }
    }

    /// Where the line is open, if there is room for that from one place to another. The loose end
    /// hangs to the right, or to the left if `aside` is -1.
    pub(super) fn gap(&self, (from, to): (f32, f32), aside: f32) -> Option<Gap> {
        let open = self.open.value();
        if open <= 0.001 {
            return None;
        }
        let closed = (1.0 - open) * (to - from) / 2.0;
        let [near, far] = self.sparks.as_ref().map_or([0.0; 2], Sparks::swings);
        Some(Gap {
            near: from + closed,
            far: to - closed,
            push: [
                Vector::new(0.0, near),
                Vector::new(aside * (ASIDE * open + far), 0.0),
            ],
        })
    }

    /// Draws what can be seen for a moment where the line has just broken, or has closed again.
    pub(super) fn draw(&self, pen: &mut Pen, at: Point, color: Color) {
        if let Some(sparks) = &self.sparks {
            sparks.draw(pen, at, REACH, color);
        }
        if let Some(glint) = &self.glint {
            glint.flash(pen, at, REACH.y, color);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const HERE: Connection = Connection {
        key: 1,
        is_cut: false,
        waiting: 0,
        sent: 0,
        arrived: None,
    };
    const GONE: Connection = Connection {
        key: 2,
        is_cut: true,
        ..HERE
    };

    /// Lets so many seconds pass, a picture at a time. Returns how many messages have run on.
    fn pass(bond: &mut Bond, connection: Connection, has_come: bool, seconds: f32) -> usize {
        let pictures = (seconds * 60.0).round() as usize;
        let mut released = 0;
        for _ in 0..pictures {
            released += bond.heed(connection, has_come, connection.waiting);
            bond.step(1.0 / 60.0);
        }
        released
    }

    #[test]
    fn a_line_breaks_when_it_has_come_and_nobody_is_there() {
        let mut bond = Bond::new();
        pass(&mut bond, GONE, false, 0.5);
        // Until then, nobody knows.
        assert!(!bond.is_open() && !bond.is_moving() && bond.gap((0.0, 60.0), 1.0).is_none());
        pass(&mut bond, GONE, true, 0.05);
        assert!(bond.is_open() && bond.sparks.is_some());
        let gap = bond.gap((0.0, 60.0), 1.0).unwrap();
        assert!(gap.near > 0.0 && gap.near < gap.far && gap.far < 60.0);
        pass(&mut bond, GONE, true, 1.5);
        assert!(!bond.is_moving(), "it only breaks once");
        let gap = bond.gap((0.0, 60.0), 1.0).unwrap();
        assert_eq!((gap.near, gap.far), (0.0, 60.0));
    }

    #[test]
    fn on_the_way_to_somebody_else_it_closes_and_breaks_again() {
        let mut bond = Bond::new();
        pass(&mut bond, GONE, true, 2.0);
        let other = Connection { key: 3, ..GONE };
        // The list says at once where it goes, but there is a gap in it.
        pass(&mut bond, other, true, 0.05);
        assert!(!bond.is_open() && bond.sparks.is_none());
        pass(&mut bond, other, true, 0.35);
        assert!(bond.is_open() && bond.sparks.is_some());
        assert!(bond.glint.is_none() && !bond.joins, "nobody has come back");
        pass(&mut bond, HERE, true, 2.0);
        assert!(!bond.is_open() && !bond.is_moving());
    }

    #[test]
    fn whoever_goes_breaks_it_at_once() {
        let mut bond = Bond::new();
        pass(&mut bond, HERE, true, 0.5);
        assert!(!bond.is_open() && !bond.is_moving());
        let gone = Connection {
            is_cut: true,
            ..HERE
        };
        pass(&mut bond, gone, true, 1.0 / 60.0);
        assert!(bond.is_open() && bond.sparks.is_some());
    }

    #[test]
    fn what_has_waited_runs_to_whoever_comes_back() {
        let mut bond = Bond::new();
        let waits = Connection { waiting: 2, ..GONE };
        assert_eq!(pass(&mut bond, waits, true, 1.5), 0);
        assert_eq!(bond.waiting(), 2);
        let back = Connection {
            is_cut: false,
            ..GONE
        };
        assert_eq!(pass(&mut bond, back, true, 0.1), 2);
        assert_eq!(bond.waiting(), 0);
        assert!(bond.glint.is_none(), "its ends have not met yet");
        pass(&mut bond, back, true, 0.2);
        assert!(bond.glint.is_some());
        assert_eq!(pass(&mut bond, back, true, 2.0), 0);
        assert!(!bond.is_moving());
    }

    #[test]
    fn what_waits_for_one_person_does_not_run_to_another() {
        let mut bond = Bond::new();
        pass(&mut bond, Connection { waiting: 3, ..GONE }, true, 1.5);
        assert_eq!(pass(&mut bond, HERE, true, 0.05), 0);
        // It goes together with the gap.
        assert_eq!(bond.waiting(), 3);
        assert_eq!(pass(&mut bond, HERE, true, 1.0), 0);
        assert_eq!(bond.waiting(), 0);
    }

    #[test]
    fn both_parts_of_a_line_are_where_they_were() {
        let line = Path::through(&[Point::ORIGIN, Point::new(400.0, 0.0)], 0.0);
        let gap = Gap {
            near: 100.0,
            far: 160.0,
            push: [Vector::ZERO; 2],
        };
        let [(from, near), (to, far)] = gap.parts(&line, 400.0);
        assert_eq!((from, near.length()), (0.0, 100.0));
        assert_eq!((to, far.at(0.0).x), (160.0, 160.0));
        assert!((far.length() - 240.0).abs() < 0.01);
        // Of a line that is not that long yet, there is only the first part.
        let [(_, near), (_, far)] = gap.parts(&line, 60.0);
        assert!((near.length() - 60.0).abs() < 0.01 && far.length() <= 0.0);
    }
}
