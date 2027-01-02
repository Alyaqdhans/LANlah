//! An old telly next to the letter of whoever shares their screen.
//!
//! It grows out of the line, like everything else. A wave runs along the line, thin threads of wind
//! fly ahead of it, and where it arrives the telly pops up: thin and too tall, and then it swings
//! until it is calm. Switched off, it shrinks into a line again.
//!
//! It is drawn with a few thick strokes in the colour of the letter, and stands in front of it at
//! its lower corner, a little inside of it. Two reels turn on top of it instead of aerials, and a
//! film runs through its frame. Its screen says whether one can watch, or how many people do.

use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::f32::consts::TAU;
use std::rc::Rc;
use std::time::Duration;

use iced::advanced::layout::{Layout, Limits, Node};
use iced::advanced::text::{self, LineHeight, Renderer as _};
use iced::advanced::widget::{Operation, Tree, Widget, tree};
use iced::advanced::{Clipboard, Renderer as _, Shell, Text, mouse, overlay, renderer};
use iced::alignment::Vertical;
use iced::time::Instant;
use iced::{Color, Event, Font, Length, Pixels, Point, Rectangle, Size, Theme, Vector, window};

use super::blend::Blend;
use super::letter::{Letter, SAMPLE, Stamp};
use super::motion::{self, Pace, gently};
use super::ripple::Ripple;
use super::theme::BOLD;
use super::wire::{Path, Pen, WIDTH, rounded};
use super::{Element, fonts};
use crate::render::Renderer;

/// The size of a letter for which everything below is true.
const LETTER: f32 = 62.0;
/// Width and height of the telly, and how high its feet are.
const WIDE: f32 = 28.0;
const HIGH: f32 = 20.5;
const FEET: f32 = 3.2;
/// Half the thickness of a leg.
const LEG: f32 = 1.6;
/// The gap between the telly and the letter.
const GAP: f32 = 2.4;
/// How far each reel is from the middle, and how large it is. The large one is further away from
/// the letter.
const REELS: [(f32, f32); 2] = [(-6.1, 5.7), (6.1, 4.7)];
/// How much of a reel can be seen above the telly.
const ABOVE: f32 = 0.72;
/// How much its sides bulge. Two would be an ellipse, and much more a box.
const BULGE: f32 = 4.6;
/// Where its frame has no room for a film any more.
const SMALL: f32 = 0.8;
/// Where it is too small to be pressed by itself.
const TINY: f32 = 0.6;

/// How far it reaches into the first stroke that it meets.
const BITE: f32 = 0.7;
/// The most that the telly and the gap may hide of a letter, however thin that is.
const HIDDEN: f32 = 0.05;

/// How long the wave takes that brings it, and how far it comes from, in seconds and pixels.
const WAVE: f32 = 0.45;
const AWAY: f32 = 320.0;
/// When everything is calm.
const CALM: f32 = 3.0;
/// How long it takes to go.
const GOES: f32 = 0.4;
/// How often it twitches, in seconds.
const TWITCH: f32 = 2.5;
/// How fast the reels turn and the film runs, and the distance between two of its holes.
const TURNS: f32 = 2.6;
const RUNS: f32 = 12.0;
const HOLES: f32 = 4.7;
/// Time between two pictures while nothing but the reels moves. A film has as many.
const FILM: Duration = Duration::from_millis(41);
/// The threads of the wind.
const THREADS: u8 = 6;

/// What is on its screen.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Screen {
    /// It can be watched.
    Play,
    /// So many people watch.
    Count(usize),
    /// Nobody does, or nobody knows.
    Nothing,
}

/// What the telly and the line below it tell each other.
#[derive(Clone, Debug, Default)]
pub(crate) struct Stir(Rc<Cell<Moves>>);

#[derive(Clone, Copy, Debug, Default)]
struct Moves {
    /// For how many seconds it has been there, as long as that moves the line. Below zero, the
    /// wave is still on its way.
    age: Option<f32>,
    /// How far its middle is in front of the letter, and how large it is.
    out: f32,
    scale: f32,
    /// How far the line lifts the letter and the telly right now.
    lifts: [f32; 2],
}

impl Stir {
    /// Where the telly stands, next to a letter that begins at `edge`.
    fn place(&self, edge: f32, rtl: bool) -> f32 {
        let out = self.0.get().out;
        if rtl { edge + out } else { edge - out }
    }

    /// What its telly does to the line, if that has just come. First a wave runs there, and then
    /// the line gives way below its feet.
    pub(super) fn ripples(&self, edge: f32, rtl: bool) -> Vec<Ripple> {
        let Moves { age, scale, .. } = self.0.get();
        let Some(age) = age else {
            return Vec::new();
        };
        let to = self.place(edge, rtl);
        let wave = Ripple {
            to,
            before: AWAY * (-age / WAVE).max(0.0),
            height: 7.0 * scale * (1.0 - gently(age / 0.2)),
            width: 16.0 * scale,
        };
        let since = age.max(0.0);
        let dent = Ripple {
            to,
            before: 0.0,
            height: -4.0 * scale * (-6.0 * since).exp() * (19.0 * since).sin(),
            width: 24.0 * scale,
        };
        vec![wave, dent]
    }

    /// Lifts the letter and the telly with the line: `rise` says how far that goes up at a place.
    pub(super) fn lift(&self, letter: f32, telly: f32) {
        let mut moves = self.0.get();
        moves.lifts = [letter, telly];
        self.0.set(moves);
    }

    /// Where its telly stands, for [`lift`](Self::lift).
    pub(super) fn stands(&self, edge: f32, rtl: bool) -> f32 {
        self.place(edge, rtl)
    }
}

/// The parts of the telly at one height, from its middle: where each begins and ends, without any
/// that lie on each other. Everything is larger by `more` on all sides.
fn parts_at(up: f32, more: f32) -> Vec<(f32, f32)> {
    let mut parts = Vec::with_capacity(4);
    let high = (up - FEET - HIGH / 2.0).abs() / (HIGH / 2.0 + more);
    if high < 1.0 {
        let half = (WIDE / 2.0 + more) * (1.0 - high.powf(BULGE)).powf(1.0 / BULGE);
        parts.push((-half, half));
    }
    for (x, radius) in REELS {
        let (high, radius) = (up - FEET - HIGH - radius * ABOVE, radius + more);
        if high.abs() < radius {
            let half = (radius * radius - high * high).sqrt();
            parts.push((x - half, x + half));
        }
    }
    if up < FEET + 1.0 + more {
        for side in [-1.0, 1.0] {
            let middle = side * WIDE * (0.33 - 0.09 * (up / (FEET + 1.0)).clamp(0.0, 1.0));
            parts.push((middle - LEG - more, middle + LEG + more));
        }
    }
    parts.sort_by(|a, b| a.0.total_cmp(&b.0));
    parts.dedup_by(|next, last| {
        let touches = next.0 <= last.1;
        if touches {
            last.1 = last.1.max(next.1);
        }
        touches
    });
    parts
}

/// How far the middle of the telly stands in front of a letter, if a pixel of the stamp is `unit`
/// of the sizes above. It reaches a little into the first stroke that it meets, wherever that is:
/// below the arm of a T, it goes up to the stem. Thin letters would lose too much that way, so
/// what can still be seen of them counts as well.
fn stand(stamp: &Stamp, unit: f32, rtl: bool) -> f32 {
    let width = stamp.width();
    let between = |row: usize, from: f32, to: f32| {
        if rtl {
            stamp.between(row, width - to, width - from)
        } else {
            stamp.between(row, from, to)
        }
    };
    // The letter stands on the line, and the telly has its feet in the middle of it.
    let up = |row: usize| (row as f32 + 0.5) * unit + WIDTH / 2.0;
    let rows = 0..stamp.height();
    let first = |row: usize| {
        // A pixel is not ink before at least half of it is.
        (0..stamp.width() as usize).find(|at| between(row, *at as f32, *at as f32 + 1.0) > 127.0)
    };
    let nearest = rows.clone().filter_map(|row| {
        let (_, end) = *parts_at(up(row), 0.0).last()?;
        Some(first(row)? as f32 * unit - end)
    });
    let touches = nearest.fold(f32::INFINITY, f32::min);
    let all: f32 = rows.clone().map(|row| between(row, 0.0, width)).sum();
    let parts: Vec<_> = rows.map(|row| parts_at(up(row), GAP)).collect();
    let hidden = |middle: f32| -> f32 {
        let rows = parts.iter().enumerate();
        let hidden = rows.flat_map(|(row, parts)| {
            let parts = parts.iter();
            parts.map(move |(from, to)| (row, (middle + from) / unit, (middle + to) / unit))
        });
        hidden.map(|(row, from, to)| between(row, from, to)).sum()
    };
    let (mut outside, mut inside) = (-WIDE, width * unit / 2.0);
    for _ in 0..16 {
        let middle = outside.midpoint(inside);
        if hidden(middle) > HIDDEN * all {
            inside = middle;
        } else {
            outside = middle;
        }
    }
    -outside.min(touches + BITE)
}

/// What a telly stands in front of: a letter, its font, how large it is for its size, which fonts
/// are there, and whether the telly is on its right.
type Front = (String, Font, u32, u32, bool);

/// Next to which letter a telly stands, and how large it is.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Spot {
    /// How far its middle is in front of the letter.
    out: f32,
    scale: f32,
}

impl Spot {
    /// Next to a letter that is this large.
    pub(crate) fn beside(letter: &Letter, size: f32, rtl: bool) -> Self {
        thread_local! {
            static KNOWN: RefCell<HashMap<Front, f32>> = RefCell::default();
        }
        let scale = size / LETTER;
        // Very high and very wide letters are drawn smaller, and a mark can be in front of them.
        let (content, font, drawn) = letter.front();
        let key = (
            content.to_owned(),
            font,
            (drawn / size).to_bits(),
            fonts::edition(),
            rtl,
        );
        let known = KNOWN.with_borrow(|known| known.get(&key).copied());
        let out = known.unwrap_or_else(|| {
            let out = stand(&Stamp::of(content, font), drawn / SAMPLE / scale, rtl);
            KNOWN.with_borrow_mut(|known| known.insert(key, out));
            out
        });
        Self {
            out: out * scale,
            scale,
        }
    }

    /// Whether the telly is too small to be pressed by itself. Then it is a part of the letter.
    pub(crate) fn is_tiny(self) -> bool {
        self.scale < TINY
    }

    /// How large the area is that can be pressed. Nothing should be smaller than 24 pixels.
    pub(crate) fn area(self) -> Size {
        let high = HIGH + FEET + REELS[0].1 * (1.0 + ABOVE);
        Size::new((WIDE * self.scale).max(24.0), (high * self.scale).max(24.0))
    }
}

/// A letter on the line, perhaps with a telly next to it.
pub(crate) struct Telly<'a, Message> {
    /// The letter, and what can be pressed where the telly stands.
    parts: [Element<'a, Message>; 2],
    spot: Spot,
    /// What is on its screen, if it is there.
    screen: Option<Screen>,
    /// Its colour, and the one under the pointer.
    colors: [Color; 2],
    /// What is behind it.
    sheet: Color,
    /// Whether the film stands still.
    rests: bool,
    rtl: bool,
    stir: Stir,
}

impl<'a, Message> Telly<'a, Message> {
    /// `sign` is laid over the telly. It only needs to know what happens when it is pressed.
    pub(crate) fn new(
        letter: impl Into<Element<'a, Message>>,
        sign: impl Into<Element<'a, Message>>,
        spot: Spot,
        rtl: bool,
    ) -> Self {
        Self {
            parts: [letter.into(), sign.into()],
            spot,
            screen: None,
            colors: [Color::BLACK; 2],
            sheet: Color::WHITE,
            rests: false,
            rtl,
            stir: Stir::default(),
        }
    }

    /// Switches it on, or off.
    pub(crate) fn shows(mut self, screen: Option<Screen>) -> Self {
        self.screen = screen;
        self
    }

    /// Its colour, the one under the pointer, and that of what is behind it.
    pub(crate) fn colors(mut self, color: Color, hovered: Color, sheet: Color) -> Self {
        self.colors = [color, hovered];
        self.sheet = sheet;
        self
    }

    /// Lets the film stand still.
    pub(crate) fn rests(mut self, rests: bool) -> Self {
        self.rests = rests;
        self
    }

    /// Moves the line that it stands on.
    pub(crate) fn stirs(mut self, stir: Stir) -> Self {
        self.stir = stir;
        self
    }
}

/// Where it is in its life.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Phase {
    /// There is none.
    Gone,
    /// It is there, or about to come: below zero, a wave is on its way.
    Here(f32),
    /// It has been switched off.
    Goes(f32),
}

struct State {
    phase: Phase,
    /// What is on its screen, and what was there before.
    screen: Option<Screen>,
    before: Screen,
    /// For how many seconds that has been there.
    changed: f32,
    /// How long ago it was pressed.
    pressed: f32,
    /// How far the reels have turned and the film has run, and the time since it has twitched.
    turned: f32,
    run: f32,
    twitch: f32,
    blend: Blend,
    pace: Pace,
}

impl State {
    /// Whoever comes later finds it the way it is.
    fn new(screen: Option<Screen>) -> Self {
        Self {
            phase: screen.map_or(Phase::Gone, |_| Phase::Here(CALM)),
            screen,
            before: Screen::Nothing,
            changed: CALM,
            pressed: CALM,
            turned: 0.0,
            run: 0.0,
            twitch: TWITCH / 2.0,
            blend: Blend::default(),
            pace: Pace::default(),
        }
    }

    /// Finds out what has happened since the last picture.
    fn heed(&mut self, screen: Option<Screen>) {
        if self.screen == screen {
            return;
        }
        let before = std::mem::replace(&mut self.screen, screen);
        let moves = motion::is_allowed();
        self.changed = CALM;
        match (before, screen) {
            (None, _) => self.phase = Phase::Here(if moves { -WAVE } else { CALM }),
            (Some(before), None) => {
                self.before = before;
                self.phase = match self.phase {
                    Phase::Here(age) if moves && age > 0.0 => Phase::Goes(0.0),
                    _ => Phase::Gone,
                };
            }
            (Some(before), Some(_)) => {
                self.before = before;
                if moves {
                    self.changed = 0.0;
                }
            }
        }
    }

    /// Whether enough of it is there to be pressed.
    const fn is_there(&self) -> bool {
        matches!(self.phase, Phase::Here(age) if age > 0.15)
    }

    /// Whether something happens that one has to see.
    fn is_busy(&self) -> bool {
        let moves = match self.phase {
            Phase::Gone => false,
            Phase::Here(age) => age < CALM,
            Phase::Goes(_) => true,
        };
        moves || self.changed < 1.0 || self.pressed < 1.0 || self.blend.is_moving()
    }

    fn step(&mut self, seconds: f32, turns: bool) {
        self.phase = match self.phase {
            Phase::Here(age) => Phase::Here((age + seconds).min(CALM)),
            Phase::Goes(age) if age + seconds < GOES => Phase::Goes(age + seconds),
            Phase::Goes(_) | Phase::Gone => Phase::Gone,
        };
        self.changed = (self.changed + seconds).min(CALM);
        self.pressed = (self.pressed + seconds).min(CALM);
        self.blend.step(seconds);
        if turns {
            self.turned = (self.turned + seconds * TURNS) % TAU;
            self.run = (self.run + seconds * RUNS) % HOLES;
            self.twitch = (self.twitch + seconds) % TWITCH;
        }
    }

    /// What it looks like now, if it can be seen.
    fn pose(&self) -> Option<Pose> {
        let mut pose = match self.phase {
            Phase::Gone => return None,
            Phase::Here(age) => Pose::coming(age, self.twitch)?,
            Phase::Goes(age) => Pose::going(age),
        };
        // It gives way where somebody presses it, and when something else is on its screen.
        let since = self.pressed.min(self.changed);
        let dent = (-7.0 * since).exp() * (17.0 * since).sin();
        pose.wide *= 1.0 + 0.13 * dent;
        pose.high *= 1.0 - 0.16 * dent;
        Some(pose)
    }

    /// What is on its screen right now, and how much of its size it has.
    fn picture(&self) -> Option<(Screen, f32)> {
        let Phase::Here(age) = self.phase else {
            return None;
        };
        let size = ((age - 0.16) * 7.0).clamp(0.0, 1.0);
        if self.changed < 0.1 {
            return Some((self.before, size * (1.0 - gently(self.changed / 0.14))));
        }
        Some((self.screen?, size * ((self.changed - 0.1) * 8.0).min(1.0)))
    }
}

/// From 0 to 1, too far at first, and then it swings until it is calm.
fn boing(seconds: f32, speed: f32, calm: f32) -> f32 {
    if seconds <= 0.0 {
        return 0.0;
    }
    1.0 - (-calm * seconds).exp() * (speed * seconds).cos()
}

/// How it stands there. Everything is a share of how it is once it is calm, apart from `lean` and
/// `wobble`, which are as large as the sizes above.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Pose {
    wide: f32,
    high: f32,
    feet: f32,
    /// How much of the reels is there.
    reels: f32,
    /// How far its upper edge leans to one side.
    lean: f32,
    /// How much the reels tremble.
    wobble: f32,
}

impl Pose {
    /// It pops up. Whatever is taller is thinner, so it always seems to weigh the same.
    fn coming(age: f32, twitch: f32) -> Option<Self> {
        let high = boing(age, 15.0, 6.5);
        if high <= 0.02 {
            return None;
        }
        // What is loose comes a little later and swings longer.
        let late = (age - 0.1).max(0.0);
        let mut wobble = 10.0 * (-5.0 * late).exp() * (27.0 * late).sin();
        if age > 1.2 {
            wobble += 3.0 * (-5.0 * twitch).exp() * (28.0 * twitch).sin();
        }
        Some(Self {
            wide: 1.0 + 0.34 * (1.0 - high),
            high,
            feet: high.min(1.0),
            reels: boing(late, 19.0, 5.5).max(0.0),
            lean: 3.0 * (-5.0 * age).exp() * (20.0 * age).sin(),
            wobble,
        })
    }

    /// It falls together, until only a line is left.
    fn going(age: f32) -> Self {
        let gone = gently(age / 0.24);
        Self {
            wide: 1.0 + 0.22 * gone,
            high: 1.0 - gone,
            feet: 1.0 - gone,
            reels: 1.0 - gently(age / 0.12),
            lean: 0.0,
            wobble: 0.0,
        }
    }
}

/// What the telly is drawn on: places are counted from the middle of its feet, away from the side
/// of the letter and up.
#[derive(Clone, Copy)]
struct Easel {
    foot: Point,
    rtl: bool,
    color: Color,
    sheet: Color,
}

impl Easel {
    fn at(&self, x: f32, up: f32) -> Point {
        let x = if self.rtl { -x } else { x };
        self.foot + Vector::new(x, -up)
    }

    /// A box with bulging sides, whose upper edge leans.
    fn tube(&self, [x, up]: [f32; 2], [wide, high]: [f32; 2], lean: f32) -> Vec<Point> {
        const STEPS: u8 = 56;
        let bulge = |part: f32| part.abs().powf(2.0 / BULGE).copysign(part) / 2.0;
        (0..STEPS)
            .map(|step| {
                let (sin, cos) = (f32::from(step) / f32::from(STEPS) * TAU).sin_cos();
                let (aside, above) = (bulge(cos), bulge(sin));
                let lean = lean * (above + 0.5);
                self.at(x + aside * wide + lean, up + above * high)
            })
            .collect()
    }

    /// A box with round corners: two opposite ones, and how round they are.
    fn panel(&self, from: [f32; 2], to: [f32; 2], radius: f32) -> Vec<Point> {
        let radius = radius
            .min((to[0] - from[0]) / 2.0)
            .min((to[1] - from[1]) / 2.0);
        let (left, right) = (from[0] + radius, to[0] - radius);
        let (low, high) = (from[1] + radius, to[1] - radius);
        let corners = [(left, high), (right, high), (right, low), (left, low)];
        self.around(&corners, radius)
    }

    /// A shape around some corners, which go around it clockwise.
    fn around(&self, corners: &[(f32, f32)], radius: f32) -> Vec<Point> {
        let mut corners: Vec<_> = corners.iter().map(|(x, up)| self.at(*x, *up)).collect();
        if self.rtl {
            // Seen in a mirror, they go the other way.
            corners.reverse();
        }
        rounded(&corners, radius)
    }
}

/// How thick the frame of a telly of this size is, above and below its screen and next to it.
fn frame(scale: f32) -> [f32; 2] {
    if scale < SMALL {
        // Without the film, there is more room for the number.
        [(3.0 * scale).max(1.5), (3.0 * scale).max(1.5)]
    } else {
        [(4.3 * scale).round(), (3.4 * scale).round()]
    }
}

/// The telly at a moment, in pixels.
#[derive(Clone, Copy, Debug)]
struct Body {
    scale: f32,
    wide: f32,
    high: f32,
    /// How high its lower edge is above the middle of the line.
    low: f32,
    pose: Pose,
}

impl Body {
    /// Once it is calm, its edges lie between two pixels, so that they are sharp.
    fn new(scale: f32, pose: Pose) -> Self {
        let wide = (WIDE * scale / 2.0).round() * 2.0;
        let high = (HIGH * scale).round();
        let line = WIDTH / 2.0;
        let low = (FEET * scale - line).round().max(1.0) + line;
        Self {
            scale,
            wide: wide * pose.wide,
            high: high * pose.high,
            low: low * pose.feet,
            pose,
        }
    }

    fn middle(&self) -> f32 {
        self.low + self.high / 2.0
    }

    fn lean(&self) -> f32 {
        self.pose.lean * self.scale
    }

    /// Where both reels are, and how large.
    fn reels(&self) -> [([f32; 2], f32); 2] {
        REELS.map(|(x, radius)| {
            let radius = radius * self.scale;
            let x = x * self.scale + self.lean() + self.pose.wobble * self.scale * 0.2;
            let up = self.low + self.high + radius * ABOVE * self.pose.reels;
            ([x, up], radius * self.pose.reels.min(1.15))
        })
    }

    /// Both legs, from the telly to the line.
    fn legs(&self) -> [[(f32, f32); 2]; 2] {
        [-1.0, 1.0].map(|side| {
            let top = self.low + self.scale;
            [
                (side * self.wide * 0.24, top),
                (side * self.wide * 0.33, 0.0),
            ]
        })
    }

    /// Cuts it out of what is behind it, with a small gap around it. The line goes on below it.
    fn cut_out(&self, pen: &mut Pen, easel: &Easel) {
        let (gap, line) = (GAP * self.scale, WIDTH / 2.0);
        let clear = |up: f32| up.max(line + 0.45);
        for [(x, up), (to, _)] in self.legs() {
            let half = (LEG * self.scale) + gap;
            let bottom = clear(0.0).min(up);
            let sides = [
                (x - half, up),
                (x + half, up),
                (to + half, bottom),
                (to - half, bottom),
            ];
            pen.fill(&sides.map(|(x, up)| easel.at(x, up)), easel.sheet);
        }
        for ([x, up], radius) in self.reels() {
            if radius > 0.5 {
                pen.dot(easel.at(x, up), radius + gap, easel.sheet);
            }
        }
        let size = [self.wide + 2.0 * gap, self.high + 2.0 * gap];
        let mut tube = easel.tube([0.0, self.middle()], size, self.lean());
        let lowest = easel.at(0.0, clear(0.0)).y;
        for point in &mut tube {
            point.y = point.y.min(lowest);
        }
        pen.fill(&tube, easel.sheet);
    }

    fn draw(&self, pen: &mut Pen, easel: &Easel, [turned, run]: [f32; 2]) {
        let Self {
            scale, wide, high, ..
        } = *self;
        for leg in self.legs() {
            let leg = leg.map(|(x, up)| easel.at(x, up));
            pen.line(&Path::through(&leg, 0.0), 2.0 * LEG * scale, easel.color);
        }
        for (index, ([x, up], radius)) in self.reels().into_iter().enumerate() {
            if radius <= 0.5 {
                continue;
            }
            pen.dot(easel.at(x, up), radius, easel.color);
            if radius > 2.6 {
                // One of them gives the film, and the other one takes it.
                let way = if index == 0 { -1.0 } else { 1.0 };
                for hole in 0..3_u8 {
                    let turn = f32::from(hole) * TAU / 3.0 + turned + self.pose.wobble * 0.1;
                    let (sin, cos) = (turn * way).sin_cos();
                    let hole = easel.at(x + cos * radius * 0.5, up - sin * radius * 0.5);
                    pen.dot(hole, radius * 0.25, easel.sheet);
                }
            }
        }
        let (middle, lean) = (self.middle(), self.lean());
        pen.fill(&easel.tube([0.0, middle], [wide, high], lean), easel.color);
        let [edge, side] = frame(scale);
        let lean = lean / 2.0;
        if high <= 2.0 * edge + 2.0 {
            return;
        }
        let from = [side - wide / 2.0 + lean, middle - high / 2.0 + edge];
        let to = [wide / 2.0 - side + lean, middle + high / 2.0 - edge];
        pen.fill(&easel.panel(from, to, 3.0 * scale), easel.sheet);
        if scale < SMALL || high < 14.0 * scale {
            return;
        }
        let reach = wide / 2.0 - 4.6 * scale;
        for row in [-1.0, 1.0] {
            let up = middle + row * (high / 2.0 - edge / 2.0);
            let half = (0.95 * scale).round();
            let mut at = (run - HOLES) * scale - reach;
            while at < reach {
                let (from, to) = (at.max(-reach), (at + 2.4 * scale).min(reach));
                if to - from > 0.6 {
                    let (from, to) = ([from + lean, up - half], [to + lean, up + half]);
                    pen.fill(&easel.panel(from, to, 0.6 * scale), easel.sheet);
                }
                at += HOLES * scale;
            }
        }
    }

    /// The sign that one can watch, as on every player. It points to the same side everywhere, and
    /// stands where it looks like the middle.
    fn draw_play(&self, pen: &mut Pen, easel: &Easel, size: f32) {
        let radius = if self.scale < SMALL { 5.4 } else { 4.6 } * self.scale * size;
        if radius < 1.0 {
            return;
        }
        let middle = easel.at(self.lean() / 2.0, self.middle());
        let corners = [(-0.62, -0.86), (0.92, 0.0), (-0.62, 0.86)];
        let corners = corners.map(|(x, y)| middle + Vector::new(x, y) * radius);
        pen.fill(&rounded(&corners, radius * 0.17), easel.color);
    }

    /// How many people watch, if there is room for that.
    fn draw_count(
        &self,
        renderer: &mut Renderer,
        easel: &Easel,
        count: usize,
        size: f32,
        viewport: Rectangle,
    ) {
        let [edge, _] = frame(self.scale);
        let room = (HIGH * self.scale).round() - 2.0 * edge;
        if room < 8.0 || size < 0.05 {
            return;
        }
        let size = room * if count < 10 { 1.1 } else { 1.04 } * size;
        let text = count.to_string();
        let middle = easel.at(self.lean() / 2.0, self.middle());
        let text = Text {
            content: text,
            bounds: Size::INFINITE,
            size: Pixels(size),
            line_height: LineHeight::Relative(1.0),
            font: BOLD,
            align_x: text::Alignment::Center,
            align_y: Vertical::Center,
            shaping: text::Shaping::Basic,
            wrapping: text::Wrapping::None,
        };
        renderer.fill_text(text, middle, easel.color, viewport);
    }
}

/// Draws the threads of the wind. They overtake the wave, go up where the telly is about to be, and
/// are gone half a second later.
fn blow(pen: &mut Pen, easel: &Easel, scale: f32, age: f32) {
    if !(-WAVE..0.75).contains(&age) {
        return;
    }
    for thread in 0..THREADS {
        let number = f32::from(thread);
        let share = (age + WAVE - 0.16 * (number * 0.37).fract()) / 0.72;
        let seen = gently(share / 0.18) * (1.0 - gently((share - 0.82) / 0.4));
        if seen < 0.03 {
            continue;
        }
        let head = scale * (270.0 * share - 150.0);
        let length = scale * (52.0 + f32::from(thread * 29 % 38));
        let high = 9.0 + number * 7.5 + f32::from(thread % 2) * 3.0;
        let points: Vec<_> = (0..=18_u8)
            .map(|step| {
                let x = head - length * (1.0 - f32::from(step) / 18.0);
                let near = (-(x / (30.0 * scale)).powi(2)).exp();
                let sway = (x / (21.0 * scale) + number * 1.9).sin() * 3.2;
                easel.at(x, scale * (high + near * (13.0 - number) * 1.1 + sway))
            })
            .collect();
        let path = Path::through(&points, 4.0);
        let all = path.length().max(1.0);
        let thick = scale * if thread % 3 == 0 { 2.3 } else { 1.7 };
        pen.stroke(&path, easel.color.scale_alpha(0.85 * seen), |distance| {
            // Thickest a little before its head, and thin where it begins and ends.
            let along = (distance / all).clamp(0.0, 1.0).powf(1.5);
            thick * (along * TAU / 2.0).sin().max(0.0).powf(0.8)
        });
    }
}

impl<Message> Telly<'_, Message> {
    /// The middle of its feet on the line, next to a letter.
    fn foot(&self, letter: Rectangle) -> Point {
        let x = if self.rtl {
            letter.x + letter.width + self.spot.out
        } else {
            letter.x - self.spot.out
        };
        Point::new(x.round(), letter.y + letter.height + WIDTH / 2.0)
    }

    /// Who the pointer is for: the letter or the telly, which stands in front of it. A tiny one is
    /// a part of the letter.
    fn cursors(
        &self,
        state: &State,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
    ) -> [mouse::Cursor; 2] {
        if !state.is_there() || !cursor.is_over(layout.child(1).bounds()) {
            return [cursor, mouse::Cursor::Unavailable];
        }
        if self.spot.is_tiny() {
            let letter = layout.child(0).bounds();
            [
                mouse::Cursor::Available(letter.center()),
                mouse::Cursor::Unavailable,
            ]
        } else {
            [mouse::Cursor::Unavailable, cursor]
        }
    }

    /// Goes on to the next picture, and says when that is.
    fn go_on(&self, state: &mut State, now: Instant, shell: &mut Shell<'_, Message>) {
        state.heed(self.screen);
        state.blend.aim(self.colors[0]);
        let turns =
            state.screen.is_some() && !self.rests && motion::is_allowed() && !motion::is_aside();
        let is_busy = state.is_busy();
        if is_busy || turns {
            let seconds = state.pace.tick_within(now, 0.06);
            state.step(seconds, turns);
        } else {
            state.pace.rest();
        }
        if is_busy {
            shell.request_redraw();
        } else if turns {
            shell.request_redraw_at(now + FILM);
        }
        let mut moves = self.stir.0.get();
        moves.age = match state.phase {
            Phase::Here(age) if age < CALM => Some(age),
            _ => None,
        };
        moves.out = self.spot.out;
        moves.scale = self.spot.scale;
        self.stir.0.set(moves);
    }
}

impl<Message> Widget<Message, Theme, Renderer> for Telly<'_, Message> {
    fn tag(&self) -> tree::Tag {
        tree::Tag::of::<State>()
    }

    fn state(&self) -> tree::State {
        tree::State::new(State::new(self.screen))
    }

    fn children(&self) -> Vec<Tree> {
        self.parts.iter().map(Tree::new).collect()
    }

    fn diff(&self, tree: &mut Tree) {
        tree.diff_children(&self.parts);
    }

    fn size(&self) -> Size<Length> {
        Size::new(Length::Shrink, Length::Shrink)
    }

    fn layout(&mut self, tree: &mut Tree, renderer: &Renderer, limits: &Limits) -> Node {
        let [letter, sign] = &mut self.parts;
        let letter = letter.as_widget_mut();
        let letter = letter.layout(&mut tree.children[0], renderer, limits);
        let area = self.spot.area();
        let small = Limits::new(area, area);
        let sign = sign.as_widget_mut();
        let sign = sign.layout(&mut tree.children[1], renderer, &small);
        // Nobody has to make room for it: it stands in the gap in front of the letter.
        let size = letter.size();
        let foot = self.foot(Rectangle::with_size(size));
        let corner = Point::new(foot.x - area.width / 2.0, foot.y - area.height);
        Node::with_children(size, vec![letter, sign.move_to(corner)])
    }

    fn operate(
        &mut self,
        tree: &mut Tree,
        layout: Layout<'_>,
        renderer: &Renderer,
        operation: &mut dyn Operation,
    ) {
        let is_there = tree.state.downcast_ref::<State>().is_there();
        // Nobody can go to what they do not see.
        let count = if is_there && !self.spot.is_tiny() {
            2
        } else {
            1
        };
        operation.traverse(&mut |operation| {
            let parts = self.parts.iter_mut().zip(&mut tree.children);
            for ((part, tree), layout) in parts.zip(layout.children()).take(count) {
                let part = part.as_widget_mut();
                part.operate(tree, layout, renderer, operation);
            }
        });
    }

    fn update(
        &mut self,
        tree: &mut Tree,
        event: &Event,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        renderer: &Renderer,
        clipboard: &mut dyn Clipboard,
        shell: &mut Shell<'_, Message>,
        viewport: &Rectangle,
    ) {
        let state = tree.state.downcast_mut::<State>();
        let cursors = self.cursors(state, layout, cursor);
        match event {
            Event::Window(window::Event::RedrawRequested(now)) => self.go_on(state, *now, shell),
            Event::Mouse(mouse::Event::ButtonPressed(mouse::Button::Left))
                if motion::is_allowed()
                    && state.is_there()
                    && cursor.is_over(layout.child(1).bounds()) =>
            {
                state.pressed = 0.0;
                shell.request_redraw();
            }
            _ => {}
        }
        let parts = self.parts.iter_mut().zip(&mut tree.children);
        for (((part, tree), layout), cursor) in parts.zip(layout.children()).zip(cursors) {
            part.as_widget_mut().update(
                tree, event, layout, cursor, renderer, clipboard, shell, viewport,
            );
        }
    }

    fn mouse_interaction(
        &self,
        tree: &Tree,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        viewport: &Rectangle,
        renderer: &Renderer,
    ) -> mouse::Interaction {
        let cursors = self.cursors(tree.state.downcast_ref(), layout, cursor);
        let parts = self.parts.iter().zip(&tree.children);
        let all = parts.zip(layout.children()).zip(cursors);
        all.map(|(((part, tree), layout), cursor)| {
            let part = part.as_widget();
            part.mouse_interaction(tree, layout, cursor, viewport, renderer)
        })
        .max()
        .unwrap_or_default()
    }

    fn draw(
        &self,
        tree: &Tree,
        renderer: &mut Renderer,
        theme: &Theme,
        style: &renderer::Style,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        viewport: &Rectangle,
    ) {
        let state = tree.state.downcast_ref::<State>();
        let cursors = self.cursors(state, layout, cursor);
        let [letter_up, telly_up] = self.stir.0.get().lifts;
        let lift = Vector::new(0.0, -letter_up);
        let letter = |renderer: &mut Renderer, viewport: &Rectangle| {
            let (tree, layout) = (&tree.children[0], layout.child(0));
            let letter = self.parts[0].as_widget();
            letter.draw(tree, renderer, theme, style, layout, cursors[0], viewport);
        };
        if letter_up.abs() < 0.05 {
            letter(renderer, viewport);
        } else {
            renderer.with_translation(lift, |renderer| letter(renderer, &(*viewport - lift)));
        }

        let (Phase::Here(age) | Phase::Goes(age)) = state.phase else {
            return;
        };
        let [color, hovered] = self.colors;
        let is_lit = state.is_there() && cursor.is_over(layout.child(1).bounds())
            || self.spot.is_tiny() && cursor.is_over(layout.child(0).bounds());
        let scale = self.spot.scale;
        let easel = Easel {
            foot: self.foot(layout.child(0).bounds()) - Vector::new(0.0, telly_up),
            rtl: self.rtl,
            color: if is_lit {
                hovered
            } else {
                state.blend.over(color)
            },
            sheet: self.sheet,
        };
        renderer.with_layer(*viewport, |renderer| {
            let mut pen = Pen::new();
            let body = state.pose().map(|pose| Body::new(scale, pose));
            let seen = body.filter(|body| body.high >= 3.0 * scale);
            if let Some(body) = &seen {
                body.cut_out(&mut pen, &easel);
                body.draw(&mut pen, &easel, [state.turned, state.run]);
            } else if let (Some(body), Phase::Goes(_)) = (body, state.phase) {
                // Nothing but a line is left of it.
                let half = body.wide / 2.0 * (1.0 - gently((age - 0.2) / 0.2));
                let ends = [easel.at(-half, WIDTH / 2.0), easel.at(half, WIDTH / 2.0)];
                pen.line(&Path::through(&ends, 0.0), 3.6 * scale, easel.color);
            }
            let picture = state.picture().zip(seen);
            if let Some(((Screen::Play, size), body)) = &picture {
                body.draw_play(&mut pen, &easel, *size);
            }
            if let Phase::Here(age) = state.phase {
                blow(&mut pen, &easel, scale, age);
            }
            pen.finish(renderer, *viewport);
            if let Some(((Screen::Count(count), size), body)) = picture {
                body.draw_count(renderer, &easel, count, size, *viewport);
            }
        });
    }

    fn overlay<'b>(
        &'b mut self,
        tree: &'b mut Tree,
        layout: Layout<'b>,
        renderer: &Renderer,
        viewport: &Rectangle,
        translation: Vector,
    ) -> Option<overlay::Element<'b, Message, Theme, Renderer>> {
        let parts = &mut self.parts;
        overlay::from_children(parts, tree, layout, renderer, viewport, translation)
    }
}

impl<'a, Message: 'a> From<Telly<'a, Message>> for Element<'a, Message> {
    fn from(telly: Telly<'a, Message>) -> Self {
        Self::new(telly)
    }
}

#[cfg(test)]
mod tests {
    use super::super::theme::DISPLAY;
    use super::*;

    /// Every way to be, one after the other, with the time in between.
    fn watch(state: &mut State, seconds: f32) -> Vec<Option<Pose>> {
        let pictures = (seconds * 60.0) as usize;
        let poses = (0..pictures).map(|_| {
            state.step(1.0 / 60.0, true);
            state.pose()
        });
        poses.collect()
    }

    #[test]
    fn it_reaches_into_every_letter_and_next_to_nothing_of_them_is_hidden() {
        fonts::install();
        let unit = LETTER / SAMPLE;
        let check = |letter: char, rtl: bool| {
            let letter = letter.to_string();
            let stamp = Stamp::of(&letter, DISPLAY);
            let out = stand(&stamp, unit, rtl);
            let width = stamp.width();
            let (mut all, mut hidden) = (0.0, 0.0);
            for row in 0..stamp.height() {
                all += stamp.between(row, 0.0, width);
                let up = (row as f32 + 0.5) * unit + WIDTH / 2.0;
                for (from, to) in parts_at(up, GAP) {
                    let (from, to) = ((from - out) / unit, (to - out) / unit);
                    hidden += if rtl {
                        stamp.between(row, width - to, width - from)
                    } else {
                        stamp.between(row, from, to)
                    };
                }
            }
            let share = hidden / all;
            assert!(
                (0.005..=HIDDEN + 0.004).contains(&share),
                "{letter}: {share}"
            );
            out
        };
        for letter in 'A'..='Z' {
            check(letter, false);
        }
        for letter in "ابتثجحخدذرزسشصضطظعغفقكلمنهويأإآ".chars() {
            check(letter, true);
        }
        // Below the arm of a T, it goes up to the stem. An I has nothing like that.
        let places = [
            ('T', false, -0.6..1.4),
            ('I', false, 14.5..16.5),
            ('ا', true, 14.0..16.5),
        ];
        for (letter, rtl, expected) in places {
            let out = check(letter, rtl);
            assert!(expected.contains(&out), "{letter}: {out}");
        }
    }

    #[test]
    fn no_two_parts_of_it_lie_on_each_other() {
        for up in 0..80_u8 {
            for more in [0.0, GAP] {
                let parts = parts_at(f32::from(up) / 2.0, more);
                assert!(parts.iter().all(|(from, to)| from < to));
                assert!(
                    parts.windows(2).all(|two| two[0].1 < two[1].0),
                    "{up}: {parts:?}"
                );
            }
        }
        assert!(parts_at(40.0, GAP).is_empty(), "nothing is above its reels");
    }

    #[test]
    fn a_wave_brings_it_and_in_the_end_it_is_a_line_again() {
        let mut state = State::new(None);
        state.heed(Some(Screen::Play));
        // First there is only the wave.
        assert!(watch(&mut state, WAVE - 0.02).iter().all(Option::is_none));
        let poses = watch(&mut state, 2.0);
        let highest = poses.iter().flatten().map(|pose| pose.high);
        let highest = highest.fold(0.0, f32::max);
        assert!((1.2..1.6).contains(&highest), "it pops up: {highest}");
        let thinnest = poses.iter().flatten().map(|pose| pose.wide);
        assert!(
            thinnest.fold(1.0, f32::min) < 0.95,
            "whatever is taller is thinner"
        );
        let Some(Some(last)) = poses.last() else {
            panic!("it should be there");
        };
        assert!((last.high - 1.0).abs() < 0.01 && (last.wide - 1.0).abs() < 0.01);
        assert!(state.is_there() && state.is_busy());
        watch(&mut state, CALM);
        assert!(!state.is_busy(), "nothing but the reels moves now");
        state.heed(None);
        let poses = watch(&mut state, GOES - 0.05);
        let high = poses.iter().flatten().map(|pose| pose.high);
        assert!(high.is_sorted_by(|one, next| one >= next));
        assert!(poses.iter().all(Option::is_some));
        watch(&mut state, 0.1);
        assert_eq!((state.phase, state.pose()), (Phase::Gone, None));
    }

    #[test]
    fn whoever_comes_later_or_changes_their_mind_sees_no_show() {
        let mut state = State::new(Some(Screen::Count(3)));
        assert!(state.is_there() && !state.is_busy());
        state.heed(None);
        state.heed(Some(Screen::Play));
        assert_eq!(state.phase, Phase::Here(-WAVE), "this is another one");
        watch(&mut state, 0.2);
        state.heed(None);
        assert_eq!(state.phase, Phase::Gone, "it had not come yet");
    }

    #[test]
    fn what_is_on_its_screen_makes_room_for_the_next() {
        let mut state = State::new(Some(Screen::Play));
        assert_eq!(state.picture(), Some((Screen::Play, 1.0)));
        state.heed(Some(Screen::Count(4)));
        let mut seen = Vec::new();
        for _ in 0..30 {
            seen.extend(state.picture());
            state.step(1.0 / 60.0, true);
        }
        assert_eq!(seen[0], (Screen::Play, 1.0));
        assert_eq!(seen.last(), Some(&(Screen::Count(4), 1.0)));
        // One of them goes before the other one comes.
        let change = seen.windows(2).find(|two| two[0].0 != two[1].0);
        assert!(change.is_some_and(|two| two[0].1 < 0.5 && two[1].1 < 0.2));
    }

    #[test]
    fn everything_about_it_can_be_drawn_at_any_moment() {
        for rtl in [false, true] {
            for size in [24.0, 42.0, LETTER, 120.0] {
                let easel = Easel {
                    foot: Point::new(100.0, 80.0),
                    rtl,
                    color: Color::BLACK,
                    sheet: Color::WHITE,
                };
                let ages = (0..120_u8).map(|step| f32::from(step) / 40.0);
                let comes = ages
                    .clone()
                    .filter_map(|age| Pose::coming(age, age % TWITCH));
                let goes = ages.map(|age| Pose::going(age.min(GOES)));
                for pose in comes.chain(goes) {
                    let scale = size / LETTER;
                    let body = Body::new(scale, pose);
                    let mut pen = Pen::new();
                    if body.high >= 3.0 * scale {
                        body.cut_out(&mut pen, &easel);
                        body.draw(&mut pen, &easel, [1.0, 2.0]);
                        body.draw_play(&mut pen, &easel, 1.0);
                    }
                    assert!(pen.is_sound(), "{size}, {pose:?}");
                }
                for step in 0..60_u8 {
                    let mut pen = Pen::new();
                    blow(
                        &mut pen,
                        &easel,
                        size / LETTER,
                        f32::from(step) / 40.0 - WAVE,
                    );
                    assert!(pen.is_sound());
                }
            }
        }
    }

    #[test]
    fn the_wave_arrives_when_it_comes() {
        let stir = Stir::default();
        let at = |age: f32| {
            stir.0.set(Moves {
                age: Some(age),
                out: 10.0,
                scale: 1.0,
                lifts: [0.0; 2],
            });
            stir.ripples(200.0, false)
        };
        let [wave, _] = at(-WAVE)[..] else {
            panic!("there is a wave and a dent");
        };
        assert!((wave.to - 190.0).abs() < 0.01 && (wave.before - AWAY).abs() < 0.01);
        assert!((wave.height - 7.0).abs() < 0.01);
        assert!(at(0.0)[0].before.abs() < 0.01);
        // Then the line gives way below its feet, and is calm again after a while.
        assert!(at(0.07).iter().map(|one| one.height).fold(0.0, f32::min) < -2.0);
        assert!(at(2.0).iter().all(|one| one.height.abs() < 0.01));
        stir.0.set(Moves::default());
        assert_eq!(stir.ripples(200.0, true), []);
    }
}
