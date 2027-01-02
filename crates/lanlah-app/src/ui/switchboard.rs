//! Leads the line from a person to the place where the user writes.
//!
//! On one side is a list, on the other what was picked there. The line starts
//! below what was picked, runs down between the two sides and curls under the
//! page: an L, and in Arabic a ل. Where there is no connection it breaks as soon as
//! it has come there, and what has been written meanwhile waits on it. Whoever
//! comes back catches up with what has happened: messages run along the line, and
//! the part below the page only grows as far as they have arrived.
//!
//! While people talk to each other, the line also leads up and along the top of
//! the page, like a track behind a switch. They stand on it, and it swings below
//! whoever is heard.

use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::rc::Rc;
use std::time::Duration;

use iced::advanced::layout::{self, Layout};
use iced::advanced::widget::{Operation, Tree, Widget, tree};
use iced::advanced::{Clipboard, Renderer as _, Shell, mouse, overlay, renderer};
use iced::time::Instant;
use iced::{Color, Event, Length, Point, Rectangle, Size, Theme, Vector, window};

use super::bond::{Bond, Gap};
use super::bowstring::Tune;
use super::motion::{GLIDE, PRESS, Pace, Spring, gently, is_allowed, keep_swinging};
use super::opening::{self, Course};
use super::ripple::Ripple;
use super::sparks::{LOOSE, REACH, Sparks};
use super::wire::{BEND, Path, Pen, THIN, WIDTH};
use super::{Element, Ui};
use crate::render::Renderer;

/// How long the line of a page that somebody leaves takes to go, in seconds.
const LEAVE: f32 = 0.22;
/// Width of the list.
pub(crate) const LIST: f32 = 312.0;
/// Distance of the lower part of the line from the bottom of the window.
pub(crate) const FOOT: f32 = 36.0;
/// Distance between the edge of the window and the ends of the line.
pub(crate) const EDGE: f32 = 28.0;
/// Distance between the edge of the window and the line in a small one.
pub(crate) const NARROW: f32 = 16.0;

/// Where the line comes from: just outside of the window, so that nobody sees an end.
const OUTSIDE: f32 = -WIDTH;
/// Where the line begins, from the side of the window.
const START: f32 = 22.0;
/// How long a message that arrives takes to run along the line, in seconds.
const RUN: f32 = 0.6;
/// The shortest time between two of them.
const NEXT: Duration = Duration::from_millis(220);
/// When a message that has been sent comes out of the line, and when all of it is there, in
/// seconds. By then, the button for sending has sunk into the line at the same place.
const COMES_OUT: (f32, f32) = (0.2, 0.4);
/// When it sets off, and how much later the next one does.
const SETS_OFF: f32 = 0.5;
const BEHIND: f32 = 0.4;
/// The same for those that have waited on the line, once somebody has come back.
const RUNS_ON: f32 = 0.26;
const CLOSE_BEHIND: f32 = 0.09;
/// How far it runs in a second, so that an eye can follow it, and how many seconds it takes at
/// least and at most.
const SPEED: f32 = 1000.0;
const TAKES: (f32, f32) = (1.1, 2.2);
/// Messages that wait for the one before them. More would still be running long after all of
/// them have arrived.
const QUEUE: u8 = 3;
/// Width of the button for sending, which stands at the end of the line.
pub(crate) const BUTTON: f32 = 64.0;
/// Messages on the line that are drawn. More would not be counted anyway.
pub(crate) const WAITING: usize = 6;
/// Distance between them.
const APART: f32 = 17.0;
/// How far the line swings to each side at most.
const SWAY: f32 = 7.0;
/// How close it has to be to the place that it leads to.
const CLOSE: f32 = 3.0;
/// How long a new colour takes to climb the line, and how long it waits before that. By then,
/// everything else has it already.
const CLIMB: f32 = 0.8;
const LATER: f32 = 0.26;

/// What the line is plugged into.
#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) enum Contact {
    /// Nothing.
    #[default]
    Nowhere,
    /// It begins below a row of the list, at this height.
    Row(f32),
    /// It begins below the title of the only side there is.
    Title(f32),
    /// It begins with the user and leads past everybody else.
    Everybody {
        /// The heights of the rows they stand in.
        rows: Vec<f32>,
        /// How many of them there are.
        count: usize,
    },
}

/// The part of the line somebody stands on.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Footing {
    /// Tells people apart.
    pub(crate) key: u64,
    /// From where to where, from the left side of the window.
    pub(crate) from: f32,
    pub(crate) to: f32,
    /// How loud they are, from 0 to 1.
    pub(crate) loudness: f32,
    /// What the line plays below them while nobody has answered.
    pub(crate) tune: Option<Tune>,
}

/// The line above the page, where people talk.
#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct Track {
    /// Its height.
    pub(crate) y: f32,
    pub(crate) people: Vec<Footing>,
    /// What runs along it.
    pub(super) ripples: Vec<Ripple>,
}

/// The way back below the people who talk, where pictures hang.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(crate) struct Hang {
    /// Its height.
    pub(crate) y: f32,
    /// Where it ends, from the left side of the window.
    pub(crate) until: f32,
}

/// Where the line leads.
#[derive(Clone, Debug, Default)]
struct Plug {
    contact: Contact,
    /// How far each row still is from its place.
    lifts: Vec<f32>,
    /// How far the line still is from the row that it is on its way to.
    rest: f32,
    track: Option<Track>,
    hang: Option<Hang>,
    /// Whether it is broken, once the line has said so.
    is_open: Option<bool>,
    /// Where the messages are that wait on the line, in the window, once the line has said so.
    beads: Option<Vec<Point>>,
    /// Where somebody has just gone who stood on it.
    cut: Option<(Point, Sparks)>,
}

/// Tells the line where it is plugged in. Whoever draws that place sets it.
#[derive(Clone, Debug, Default)]
pub(crate) struct Socket(Rc<RefCell<Plug>>);

impl Socket {
    /// Plugs the line in.
    pub(crate) fn set(&self, contact: Contact) {
        self.0.borrow_mut().contact = contact;
    }

    /// The same below a row of the list, and how far the line still is from there.
    pub(super) fn set_row(&self, y: f32, rest: f32) {
        let mut plug = self.0.borrow_mut();
        plug.contact = Contact::Row(y);
        plug.rest = rest;
    }

    /// Whether the line is broken because nobody is there. Nothing if it has not said that yet.
    pub(super) fn is_open(&self) -> Option<bool> {
        self.0.borrow().is_open
    }

    /// Leads the line along the top of the page as well.
    pub(crate) fn lay(&self, track: Track) {
        self.0.borrow_mut().track = Some(track);
    }

    /// Leads it back from there, so that something can hang from it.
    pub(crate) fn hang(&self, hang: Hang) {
        self.0.borrow_mut().hang = Some(hang);
    }

    /// How far the line still is from where a row of people belongs. They stand on it all the
    /// time.
    pub(crate) fn lift(&self, row: usize) -> f32 {
        self.0.borrow().lifts.get(row).copied().unwrap_or_default()
    }

    /// Where the line passes above or below everybody right now, if it is on its way to another
    /// place.
    pub(crate) fn passes(&self, above: bool) -> Option<f32> {
        let plug = self.0.borrow();
        let Contact::Everybody { rows, .. } = &plug.contact else {
            return None;
        };
        let mut all = rows.iter().zip(&plug.lifts);
        let (y, lift) = if above { all.next() } else { all.next_back() }?;
        (lift.abs() > 0.5).then_some(y + lift)
    }

    /// Cuts the line for a picture, close to where somebody has stood on it until now.
    pub(super) fn cut(&self, place: Point, sparks: Sparks) {
        self.0.borrow_mut().cut = Some((place, sparks));
    }

    /// The heights at which the line leads along a page, the highest one first.
    pub(super) fn floors(&self, page: Rectangle) -> Vec<f32> {
        match &self.0.borrow().contact {
            Contact::Nowhere => Vec::new(),
            Contact::Everybody { rows, .. } => rows.clone(),
            Contact::Row(_) | Contact::Title(_) => vec![page.y + page.height - FOOT],
        }
    }

    /// Where the messages are that wait on the line, beginning at its loose end. Nothing if the
    /// line has not said that yet.
    pub(super) fn beads(&self) -> Option<Vec<Point>> {
        self.0.borrow().beads.clone()
    }

    fn contact(&self) -> Contact {
        self.0.borrow().contact.clone()
    }

    fn track(&self) -> Option<Track> {
        self.0.borrow().track.clone()
    }

    fn hung(&self) -> Option<Hang> {
        self.0.borrow().hang
    }
}

/// How far a string swings to each side for a loudness from 0 to 1. Nothing
/// moves for breathing, and nobody has to shout to be seen.
pub(crate) fn sway(loudness: f32, most: f32) -> f32 {
    let share = ((loudness - 0.3) / 0.5).clamp(0.0, 1.0);
    if share > 0.0 && !is_allowed() {
        // It only differs from a line on which nothing happens.
        return 0.6 * most;
    }
    share * most
}

/// What the line says.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(crate) struct Connection {
    /// Tells conversations apart.
    pub(crate) key: u64,
    /// Whether nobody can be reached.
    pub(crate) is_cut: bool,
    /// Messages that wait for somebody to come back.
    pub(crate) waiting: usize,
    /// Messages the user has sent since the start.
    pub(crate) sent: u64,
    /// While somebody catches up, how much of it has arrived, from 0 to 1.
    pub(crate) arrived: Option<f32>,
}

/// A message that has been sent, on its way to the others.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Sent {
    /// For how many seconds. Below zero, another one goes first.
    age: f32,
    /// How many seconds it runs.
    takes: f32,
    /// From where on the line, if it has waited there and does not come from the button.
    from: Option<f32>,
}

impl Sent {
    /// One that has so far to go, behind the one before it. Nothing if too many wait already.
    fn after(before: Option<&Self>, distance: f32) -> Option<Self> {
        let age = before.map_or(0.0, |before| (before.age - BEHIND).min(0.0));
        let latest = -BEHIND * (f32::from(QUEUE) + 0.5);
        (age > latest).then(|| Self {
            age,
            takes: (distance / SPEED).clamp(TAKES.0, TAKES.1),
            from: None,
        })
    }

    /// One that has waited on the line, and lets so many others go first.
    fn from_line(from: f32, others: usize) -> Self {
        Self {
            age: SETS_OFF - RUNS_ON - CLOSE_BEHIND * others as f32,
            takes: (from / SPEED).clamp(TAKES.0, TAKES.1),
            from: Some(from),
        }
    }

    /// How much of it has come out of the line, from 0 to 1.
    fn size(self) -> f32 {
        if self.from.is_some() {
            return 1.0;
        }
        let (from, to) = COMES_OUT;
        gently((self.age - from) / (to - from))
    }

    /// How much of the way lies behind it, from 0 to 1.
    fn way(self) -> f32 {
        gently((self.age - SETS_OFF) / self.takes)
    }

    fn has_arrived(self) -> bool {
        self.age >= SETS_OFF + self.takes
    }
}

/// A list, a page, and the line that connects them.
pub(crate) struct Switchboard<'a, Message> {
    /// The list, unless there is only room for the page, and the page.
    sides: Vec<Element<'a, Message>>,
    socket: Socket,
    connection: Connection,
    rtl: bool,
    line: Color,
    faint: Color,
    ink: Color,
    sheet: Color,
    /// Whether there was a line in the same place just before.
    goes_on: bool,
}

impl<'a, Message> Switchboard<'a, Message> {
    /// Puts the list where reading starts.
    pub(crate) fn new(
        ui: &Ui,
        list: Option<Element<'a, Message>>,
        page: Element<'a, Message>,
        socket: Socket,
    ) -> Self {
        Self {
            sides: list.into_iter().chain([page]).collect(),
            socket,
            connection: Connection::default(),
            rtl: ui.rtl(),
            line: ui.wire,
            faint: ui.colors.faint,
            ink: ui.colors.ink,
            sheet: ui.colors.sheet,
            goes_on: false,
        }
    }

    /// Does not lay the line anew, because it takes the place of one that looks the same.
    pub(crate) const fn going_on(mut self) -> Self {
        self.goes_on = true;
        self
    }

    /// Says how the connection is.
    pub(crate) const fn connection(mut self, connection: Connection) -> Self {
        self.connection = connection;
        self
    }
}

struct State {
    contact: Contact,
    /// How far each row of people still is from its place.
    lifts: Vec<Spring>,
    track: Option<Track>,
    /// How much of the line has been laid.
    laid: Spring,
    /// What is still there of the one on the last page.
    leaving: Option<Leaving>,
    /// How much of the track above the page has been laid.
    raised: Spring,
    /// Where pictures hang, and how much of the way there has been laid.
    hang: Option<Hang>,
    back: Spring,
    /// How far the line swings below everybody.
    swings: HashMap<u64, Spring>,
    /// When a tune began.
    tune: Option<Instant>,
    /// Whether the line is whole.
    bond: Bond,
    /// Where the page has cut the line in the last picture. What is drawn behind the page does not
    /// hear of the newest one in time.
    last_cut: Cell<Option<(Point, Sparks)>>,
    /// Messages on their way to the others, and how many have been sent.
    running: Vec<Sent>,
    sent: u64,
    /// How much of the part below the page is there, from 0 to 1.
    grown: Spring,
    /// What the line was last told about that, and which conversation it is about.
    arrived: Option<f32>,
    key: u64,
    /// Messages on their way here, from 0 to 1, and when the last one set out.
    arriving: Vec<Spring>,
    set_out: Option<Instant>,
    /// The colour of the line, and those it had before, for as long as they can be seen. The
    /// oldest comes first.
    color: Option<Color>,
    former: Vec<Former>,
    pace: Pace,
}

/// A line that goes back to where it came from, because its page goes.
struct Leaving {
    /// Its parts, and how far from its beginning each of them starts.
    parts: Vec<(f32, Path)>,
    /// What waits on it, and how far from its beginning that is.
    beads: Vec<(f32, Point)>,
    length: f32,
    /// How much of it is still there, from 0 to 1.
    left: Spring,
}

/// A colour that the line had, until a new one has climbed it.
#[derive(Clone, Copy, Debug)]
struct Former {
    color: Color,
    /// How much of the line still has it, from 0 to 1.
    left: Spring,
    /// How long the new one waits, in seconds.
    waits: f32,
}

/// The colours of the line, counted from where a new one sets off: how far each of them goes.
#[derive(Clone, Debug, PartialEq)]
struct Bands(Vec<(f32, Color)>);

impl Bands {
    /// The parts between two places with a colour of their own.
    fn between(&self, from: f32, to: f32) -> impl Iterator<Item = (f32, f32, Color)> {
        let mut start = from;
        self.0.iter().filter_map(move |(until, color)| {
            let end = until.min(to);
            (end > start).then(|| (std::mem::replace(&mut start, end), end, *color))
        })
    }

    /// The colour at a place.
    fn at(&self, place: f32) -> Color {
        let here = self.0.iter().find(|(until, _)| place < *until);
        here.or(self.0.last())
            .map_or(Color::TRANSPARENT, |(_, color)| *color)
    }
}

impl State {
    /// Lets a new colour climb the line. Whoever changes their mind sees one follow the other.
    fn recolour(&mut self, color: Color) {
        let Some(before) = self.color.replace(color).filter(|before| *before != color) else {
            return;
        };
        if is_allowed() {
            let mut left = Spring::at(1.0, CLIMB);
            left.aim(0.0);
            let waits = LATER;
            self.former.push(Former {
                color: before,
                left,
                waits,
            });
        }
    }

    /// Where the line has which colour, if it is so long.
    fn bands(&self, length: f32, color: Color) -> Bands {
        let mut bands = Vec::with_capacity(self.former.len() + 1);
        let mut reached = 0.0_f32;
        let mut color = color;
        // The last one has come the least far.
        for former in self.former.iter().rev() {
            reached = reached.max(length * (1.0 - former.left.value()));
            bands.push((reached, color));
            color = former.color;
        }
        bands.push((f32::INFINITY, color));
        Bands(bands)
    }

    /// Lets the line glide to where people stand now, if somebody has come or gone.
    fn make_room(&mut self, contact: &mut Contact) {
        let (
            Contact::Everybody { rows, count },
            Contact::Everybody {
                rows: old,
                count: known,
            },
        ) = (contact, &self.contact)
        else {
            self.lifts.clear();
            return;
        };
        if count != known {
            // What was there counts, wherever it was on its way.
            let from = |row: usize| old.get(row).or(old.last()).copied();
            let lifts = rows.iter().enumerate().map(|(row, y)| {
                let mut lift = Spring::at(0.0, GLIDE);
                lift.displace(from(row).map_or(0.0, |from| from - y));
                lift
            });
            self.lifts = lifts.collect();
        }
        for (y, lift) in rows.iter_mut().zip(&self.lifts) {
            *y += lift.value();
        }
    }

    /// Lets the line swing below everybody who is heard.
    fn listen(&mut self, track: Option<&Track>, now: Instant) -> Swinging {
        let mut swings = HashMap::new();
        let mut plays = false;
        let mut is_loud = false;
        for footing in track.iter().flat_map(|track| &track.people) {
            let known = self.swings.remove(&footing.key);
            let mut swing = known.unwrap_or(Spring::at(0.0, PRESS));
            if let Some(tune) = footing.tune {
                let began = *self.tune.get_or_insert(now);
                let seconds = now.saturating_duration_since(began).as_secs_f32();
                swing.jump(tune.strength(seconds) * SWAY);
                plays = true;
            } else {
                swing.aim(sway(footing.loudness, SWAY));
                is_loud |= footing.loudness > 0.0;
            }
            swings.insert(footing.key, swing);
        }
        self.swings = swings;
        if !plays {
            self.tune = None;
        }
        if is_loud || self.swings.values().any(Spring::is_moving) {
            Swinging::Voices
        } else if plays {
            Swinging::Tune
        } else {
            Swinging::Nothing
        }
    }

    /// Everything that goes from one place to another, and then rests.
    fn springs(&mut self) -> impl Iterator<Item = &mut Spring> {
        [
            &mut self.laid,
            &mut self.raised,
            &mut self.back,
            &mut self.grown,
        ]
        .into_iter()
        .chain(&mut self.lifts)
        .chain(&mut self.arriving)
    }

    fn is_moving(&mut self) -> bool {
        self.bond.is_moving()
            || self.leaving.is_some()
            || !self.former.is_empty()
            || !self.running.is_empty()
            || self.springs().any(|spring| spring.is_moving())
    }

    fn step(&mut self, seconds: f32) {
        self.springs().for_each(|spring| spring.step(seconds));
        self.bond.step(seconds);
        self.leaving.take_if(|leaving| {
            leaving.left.step(seconds);
            !leaving.left.is_moving()
        });
        for former in &mut self.former {
            let waited = former.waits.min(seconds);
            former.waits -= waited;
            former.left.step(seconds - waited);
        }
        self.former.retain(|former| former.left.is_moving());
        for swing in self.swings.values_mut() {
            swing.step(seconds);
        }
        for sent in &mut self.running {
            sent.age += seconds;
        }
        // They have arrived.
        self.running.retain(|sent| !sent.has_arrived());
        self.arriving.retain(Spring::is_moving);
    }

    /// Lets messages that have just been sent set off, on a line that is so long.
    fn send(&mut self, sent: u64, length: f32) {
        let new = sent.saturating_sub(self.sent);
        self.sent = sent;
        if is_allowed() {
            for _ in 0..new.min(QUEUE.into()) {
                let next = Sent::after(self.running.last(), length);
                self.running.extend(next);
            }
        }
    }

    /// Lets messages run on that have waited on the line until now, the closest one first.
    fn run_on(&mut self, waited: usize, far: f32) {
        if is_allowed() {
            let waited = 0..waited.min(WAITING);
            let all = waited.map(|index| Sent::from_line(slot(far, index), index));
            self.running.extend(all);
        }
    }

    /// Lets the line grow as far as messages have arrived.
    fn catch_up(&mut self, connection: Connection, now: Instant) {
        let arrived = connection.arrived;
        if self.key != connection.key {
            // What is there of another conversation has nothing to do with this one.
            self.key = connection.key;
            self.grown.jump(arrived.unwrap_or(1.0));
            self.arriving.clear();
            self.running.clear();
            self.sent = connection.sent;
        }
        self.grown.aim(arrived.unwrap_or(1.0));
        let may_set_out = self.set_out.is_none_or(|last| now - last >= NEXT);
        if arrived > self.arrived && may_set_out && is_allowed() {
            let mut message = Spring::at(0.0, RUN);
            message.aim(1.0);
            self.arriving.push(message);
            self.set_out = Some(now);
        }
        self.arrived = arrived;
    }
}

/// What lets the line swing.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Swinging {
    Nothing,
    /// It plays something for whoever is called.
    Tune,
    Voices,
}

/// Where the line begins next to the user, in a window of a given size.
pub(crate) const fn beginning(size: Size) -> Point {
    Point::new(START + 56.0, size.height - 14.0)
}

/// The corners of the line from left to right, for a window of a given size.
fn corners(contact: &Contact, size: Size) -> Vec<Point> {
    let foot = size.height - FOOT;
    let end = Point::new(size.width - EDGE, foot);
    match contact {
        Contact::Nowhere => Vec::new(),
        Contact::Row(y) => vec![
            Point::new(OUTSIDE, *y),
            Point::new(LIST, *y),
            Point::new(LIST, foot),
            end,
        ],
        Contact::Title(y) => vec![
            Point::new(size.width - START, *y),
            Point::new(NARROW, *y),
            Point::new(NARROW, foot),
            end,
        ],
        Contact::Everybody { rows, .. } if rows.is_empty() => Vec::new(),
        Contact::Everybody { rows, .. } => {
            // From the user, up between the sides and along the first row. It
            // turns at the edge and comes back below the next one.
            let (from, turn) = (beginning(size), size.width - NARROW);
            let between = LIST + BEND;
            let mut points = vec![from, Point::new(between, from.y)];
            for (index, y) in rows.iter().enumerate() {
                let is_last = index + 1 == rows.len();
                let (from, to) = if index % 2 == 0 {
                    (between, if is_last { size.width + 8.0 } else { turn })
                } else {
                    (turn, between + BEND)
                };
                points.extend([Point::new(from, *y), Point::new(to, *y)]);
            }
            points
        }
    }
}

/// The corners of the way to the track above the page.
fn branch(contact: &Contact, y: f32, size: Size) -> Vec<Point> {
    let end = Point::new(size.width - EDGE, y);
    match contact {
        Contact::Row(row) => vec![
            Point::new(LIST - 2.0 * BEND, *row),
            Point::new(LIST, *row),
            Point::new(LIST, y),
            end,
        ],
        Contact::Title(title) => vec![
            Point::new(NARROW, title.midpoint(y)),
            Point::new(NARROW, y),
            end,
        ],
        Contact::Nowhere | Contact::Everybody { .. } => Vec::new(),
    }
}

/// How far from its beginning the line can break, and where it goes on then: around its first bend,
/// which is next to whoever it leads to.
fn room(contact: &Contact, corners: &[Point], line: &Path) -> Option<(f32, f32)> {
    let (Contact::Row(_) | Contact::Title(_), [begin, bend, ..]) = (contact, corners) else {
        return None;
    };
    let first = begin.distance(*bend);
    let from = first - BEND - 8.0;
    let to = (first + BEND + 22.0).min(line.length() - 60.0);
    (to > from).then_some((from, to))
}

/// A line that has just been cut: up to where it is as before, its two loose ends, and from where it
/// is as before again.
struct Cut {
    at: Point,
    until: f32,
    ends: [Path; 2],
    from: f32,
}

impl Cut {
    fn new(line: &Path, (place, sparks): (Point, Sparks)) -> Self {
        let at = line.nearest(place);
        let (open, swings) = sparks.ends();
        let [before, after] = swings.map(|swing| Vector::new(0.0, swing));
        let (until, from) = (at - open - LOOSE, at + open + LOOSE);
        let one = line.part(until, at - open).fine(4.0);
        let other = line.part(at + open, from).fine(4.0);
        Self {
            at: line.at(at),
            until,
            ends: [
                one.slack(false, LOOSE, before),
                other.slack(true, LOOSE, after),
            ],
            from,
        }
    }
}

/// Where a message waits on a line whose loose end is there.
fn slot(far: f32, index: usize) -> f32 {
    far + 34.0 + index.min(WAITING) as f32 * APART
}

/// Which part of the way to the track is drawn.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Part {
    /// The way there, which nothing may cover.
    Way,
    /// Where people stand. It is behind their letters.
    Floor,
}

/// Where the track leaves the line, and where people can stand on it: distances from its first
/// corner. In front of that it lies on the line, and what is drawn twice looks darker.
fn joints(corners: &[Point], front: &Path) -> Option<(f32, f32)> {
    let ([first, second, ..], [.., bend, end]) = (corners, corners) else {
        return None;
    };
    let leaves = (first.distance(*second) - BEND).max(0.0);
    let floor = front.length() - (bend.distance(*end) - BEND).max(0.0);
    Some((leaves, floor))
}

impl<Message> Switchboard<'_, Message> {
    /// The corners of the line in window coordinates.
    fn corners(&self, contact: &Contact, bounds: Rectangle) -> Vec<Point> {
        let place = |point: Point| {
            let x = if self.rtl {
                bounds.width - point.x
            } else {
                point.x
            };
            Point::new(bounds.x + x, bounds.y + point.y)
        };
        let corners = corners(contact, bounds.size());
        corners.into_iter().map(place).collect()
    }

    /// Where the line can break.
    fn room(state: &State, corners: &[Point], whole: &Path) -> Option<(f32, f32)> {
        // Next to a title, the way to the track needs the same place.
        let is_taken = matches!(state.contact, Contact::Title(_)) && state.track.is_some();
        room(&state.contact, corners, whole).filter(|_| !is_taken)
    }

    /// Where it is open, because it has broken.
    fn gap(&self, state: &State, corners: &[Point], whole: &Path) -> Option<Gap> {
        let aside = if self.rtl { -1.0 } else { 1.0 };
        state.bond.gap(Self::room(state, corners, whole)?, aside)
    }

    /// Whether it has come to whoever it leads to.
    fn has_come(&self, state: &State, bounds: Rectangle) -> bool {
        if opening::is_on() {
            return opening::has_written();
        }
        let length = Path::through(&self.corners(&state.contact, bounds), BEND).length();
        let is_laid = length * (1.0 - state.laid.value()) < CLOSE;
        length > 0.0 && is_laid && self.socket.0.borrow().rest.abs() < CLOSE
    }

    /// The line as it is now, which goes back to where it came from.
    fn leave(&self, state: &State, corners: &[Point]) -> Leaving {
        let whole = Path::through(corners, BEND);
        let length = whole.length();
        let gap = self.gap(state, corners, &whole);
        let beads = gap.iter().flat_map(|gap| {
            let waiting = 0..state.bond.waiting().min(WAITING);
            waiting.map(|index| slot(gap.far, index))
        });
        let beads = beads.map(|place| (place, whole.at(place))).collect();
        let parts = match gap {
            Some(gap) => gap.parts(&whole, length).into(),
            None => vec![(0.0, whole)],
        };
        let mut left = Spring::at(1.0, LEAVE);
        left.aim(0.0);
        Leaving {
            parts,
            beads,
            length,
            left,
        }
    }

    fn draw_leaving(&self, leaving: &Leaving, pen: &mut Pen) {
        let tip = leaving.length * leaving.left.value();
        for (start, part) in leaving.parts.iter().filter(|(start, _)| *start < tip) {
            pen.line(&part.part(0.0, tip - start), WIDTH, self.line);
        }
        for (place, at) in &leaving.beads {
            self.draw_message(pen, *at, ((tip - place) / 20.0).clamp(0.0, 1.0));
        }
    }

    /// Draws the line in window coordinates, and everything on it.
    fn draw_line(&self, state: &State, bounds: Rectangle, pen: &mut Pen) {
        if let Some(leaving) = &state.leaving {
            self.draw_leaving(leaving, pen);
        }
        let corners = self.corners(&state.contact, bounds);
        let whole = Path::through(&corners, BEND);
        let length = whole.length();
        let gap = self.gap(state, &corners, &whole);
        // Below the page, it may still have to grow.
        let below = match corners.as_slice() {
            [.., bend, end] => (bend.distance(*end) - BEND).max(0.0),
            _ => 0.0,
        };
        let laid = length * state.laid.value();
        let tip = (length - below * (1.0 - state.grown.value())).min(laid);
        if opening::is_on() {
            opening::write(pen, self.line, gap.as_ref());
            if !opening::has_written() {
                // Nothing lies on a line that is not there yet.
                return;
            }
        } else if length >= 1.0 {
            if tip < laid {
                pen.line(&whole.part(tip, laid), THIN, self.faint);
            }
            self.draw_parts(state, bounds, &whole, tip, gap.as_ref(), pen);
        }
        if let Some((from, to)) = Self::room(state, &corners, &whole) {
            let middle = whole.at(from.midpoint(to));
            state.bond.draw(pen, middle, self.line);
        }
        self.draw_messages(state, &whole, tip, gap.as_ref(), pen);
    }

    /// Draws as much of the line as there is, in one part or in two.
    fn draw_parts(
        &self,
        state: &State,
        bounds: Rectangle,
        whole: &Path,
        tip: f32,
        gap: Option<&Gap>,
        pen: &mut Pen,
    ) {
        let length = whole.length();
        // A new colour sets off at the lower end, which is where one writes, or the user.
        let bands = state.bands(length + self.front(state, bounds).length(), self.line);
        let is_forth = matches!(state.contact, Contact::Everybody { .. });
        let turn = |place: f32| if is_forth { place } else { length - place };
        let draw = |pen: &mut Pen, path: &Path, start: f32| {
            let end = start + path.length();
            let (low, high) = (turn(start).min(turn(end)), turn(start).max(turn(end)));
            // The new one lies on the end of the old one.
            let parts: Vec<_> = bands.between(low, high).collect();
            for (from, to, color) in parts.into_iter().rev() {
                let (from, to) = (turn(from) - start, turn(to) - start);
                pen.line(&path.part(from.min(to), from.max(to)), WIDTH, color);
            }
        };
        if let Some(gap) = gap {
            let [(_, near), (far, loose)] = gap.parts(whole, tip);
            if state.track.is_some() && state.raised.value() > 0.0 {
                // It goes on as the way to the track.
                let joint = gap.near.min(tip).min(LIST - 2.0 * BEND - OUTSIDE);
                let color = bands.at(turn(joint));
                pen.strip(&whole.part(0.0, joint), WIDTH, color);
            } else {
                draw(pen, &near, 0.0);
            }
            draw(pen, &loose, far);
        } else if let Some(cut) = self.socket.0.borrow().cut.filter(|_| is_forth) {
            let open = Cut::new(whole, cut);
            draw(pen, &whole.part(0.0, open.until), 0.0);
            for end in &open.ends {
                pen.line(end, WIDTH, self.line);
            }
            draw(pen, &whole.part(open.from, tip), open.from);
            cut.1.draw(pen, open.at, REACH, self.line);
        } else {
            draw(pen, &whole.part(0.0, tip), 0.0);
        }
    }

    /// Draws the messages on the line: those on their way here, those that wait for somebody, and
    /// those on their way to the others.
    fn draw_messages(
        &self,
        state: &State,
        whole: &Path,
        tip: f32,
        gap: Option<&Gap>,
        pen: &mut Pen,
    ) {
        for message in &state.arriving {
            // They come from the others and stay where the line ends for now.
            let at = tip * message.value();
            let size = ((tip - at) / 40.0).clamp(0.0, 1.0);
            self.draw_message(pen, whole.at(at), size * 0.8);
        }
        // A broken line keeps what is sent; a whole one lets it through.
        let open = gap.map_or(0.0, |_| state.bond.share().clamp(0.0, 1.0));
        let slot = |index: usize| gap.map_or(0.0, |gap| slot(gap.far, index));
        let waiting = state.bond.waiting();
        if gap.is_some() {
            for index in 0..waiting.min(WAITING) {
                self.draw_message(pen, whole.at(slot(index)), open);
            }
        }
        for (index, message) in state.running.iter().enumerate() {
            let goal = slot(waiting + index) * open;
            let from = message.from.unwrap_or(whole.length() - BUTTON / 2.0);
            let at = from + (goal - from) * message.way();
            // It shrinks when it arrives, unless it has to wait.
            let left = ((at - goal) / 40.0).clamp(open, 1.0);
            self.draw_message(pen, whole.at(at), left * message.size());
        }
    }

    /// Where messages wait once the line has broken.
    fn beads(&self, state: &State, bounds: Rectangle) -> Vec<Point> {
        let count = state.bond.waiting().min(WAITING);
        if count == 0 || state.bond.share() < 0.99 {
            return Vec::new();
        }
        let corners = self.corners(&state.contact, bounds);
        let whole = Path::through(&corners, BEND);
        let Some((_, far)) = Self::room(state, &corners, &whole) else {
            return Vec::new();
        };
        (0..count).map(|index| whole.at(slot(far, index))).collect()
    }

    /// The corners of the way to the track above the page, and along it.
    fn track_corners(&self, state: &State, bounds: Rectangle) -> Vec<Point> {
        let Some(track) = &state.track else {
            return Vec::new();
        };
        let place = |point: Point| {
            let x = if self.rtl {
                bounds.width - point.x
            } else {
                point.x
            };
            Point::new(bounds.x + x, bounds.y + point.y)
        };
        let corners = branch(&state.contact, track.y, bounds.size());
        corners.into_iter().map(place).collect()
    }

    /// The part of it that people stand on.
    fn front(&self, state: &State, bounds: Rectangle) -> Path {
        Path::through(&self.track_corners(state, bounds), BEND)
    }

    /// Draws the track above the page, which swings below whoever talks.
    fn draw_track(&self, state: &State, bounds: Rectangle, part: Part, pen: &mut Pen) {
        let Some(track) = &state.track else {
            return;
        };
        let corners = self.track_corners(state, bounds);
        // The part people stand on ends where the line turns back.
        let Some(&end) = corners.last() else {
            return;
        };
        let front = Path::through(&corners, BEND);
        if front.length() < 1.0 {
            return;
        }
        // A new colour comes here when it has climbed the line.
        let below = Path::through(&self.corners(&state.contact, bounds), BEND).length();
        let bands = state.bands(below + front.length(), self.line);
        let draw = |pen: &mut Pen, path: &Path, from: f32, to: f32| {
            let parts: Vec<_> = bands.between(below + from, below + to).collect();
            for (from, to, color) in parts.into_iter().rev() {
                pen.strip(&path.part(from - below, to - below), WIDTH, color);
            }
        };
        let mut whole = front.clone();
        let mut laid = front.length() * state.raised.value();
        if let Some(hang) = state.hang.filter(|_| state.back.value() > 0.001) {
            let mut corners = corners.clone();
            corners.extend([Point::new(end.x, hang.y), Point::new(hang.until, hang.y)]);
            whole = Path::through(&corners, BEND);
            laid += (whole.length() - front.length()).max(0.0) * state.back.value();
        }
        let Some((leaves, floor)) = joints(&corners, &front) else {
            return;
        };
        // Its last part is straight, so distances can be counted from the end.
        let distance = |x: f32| front.length() - (end.x - x).abs();
        if !track.ripples.is_empty() {
            let ripples = track.ripples.iter();
            let ripples: Vec<_> = ripples.map(|one| (distance(one.to), one)).collect();
            whole = whole.pushed(self.rtl, |at| {
                let rises = ripples.iter().map(|(to, ripple)| ripple.rise(at - to));
                rises.sum()
            });
        }
        if part == Part::Way {
            if let Some((place, sparks)) = self.socket.0.borrow().cut {
                let at = whole.at(whole.nearest(place));
                sparks.draw(pen, at, REACH * 0.75, self.line);
            }
            // While the line is cut, this is what it goes on as.
            let is_cut = state.bond.share() > 0.001 && matches!(state.contact, Contact::Row(_));
            let from = if is_cut { 0.0 } else { leaves };
            let until = laid.min(floor);
            if until > from {
                draw(pen, &whole, from, until);
            }
            if laid < floor && laid > 0.0 {
                let away = whole.at(laid) - whole.at(laid - 0.5);
                pen.cap(whole.at(laid), away, WIDTH / 2.0, bands.at(below + laid));
            }
            return;
        }
        if laid <= floor {
            return;
        }
        let mut swinging: Vec<(f32, f32, f32)> = track
            .people
            .iter()
            .filter_map(|footing| {
                let sway = state.swings.get(&footing.key)?.value();
                let (a, b) = (distance(footing.from), distance(footing.to));
                (sway > 0.15).then_some((a.min(b), a.max(b), sway))
            })
            .collect();
        // Where somebody has just left the call, nothing swings but the two loose ends.
        let cut = state.last_cut.get().map(|cut| Cut::new(&whole, cut));
        if let Some(cut) = &cut {
            swinging.retain(|(from, to, _)| *to < cut.until || *from > cut.from);
            swinging.push((cut.until, cut.from, 0.0));
        }
        swinging.sort_by(|a, b| a.0.total_cmp(&b.0));
        let mut done = floor;
        for (from, to, sway) in swinging {
            if to > laid || from < done {
                continue;
            }
            draw(pen, &whole, done, from);
            let color = bands.at(below + from.midpoint(to));
            match &cut {
                Some(cut) if sway <= 0.0 => {
                    cut.ends.iter().for_each(|end| pen.line(end, WIDTH, color));
                }
                _ => pen.swing_along(&whole.part(from, to), sway, WIDTH, color),
            }
            done = to;
        }
        draw(pen, &whole, done, laid);
        // Where it stops swinging there is no joint otherwise.
        if done > floor {
            pen.dot(whole.at(done), WIDTH / 2.0, bands.at(below + done));
        }
        let away = whole.at(laid) - whole.at(laid - 0.5);
        pen.cap(whole.at(laid), away, WIDTH / 2.0, bands.at(below + laid));
    }

    fn draw_message(&self, pen: &mut Pen, at: Point, size: f32) {
        if size > 0.05 {
            pen.dot(at, 8.0 * size, self.sheet);
            pen.dot(at, 5.5 * size, self.ink);
        }
    }
}

impl<Message> Widget<Message, Theme, Renderer> for Switchboard<'_, Message> {
    fn tag(&self) -> tree::Tag {
        tree::Tag::of::<State>()
    }

    fn state(&self) -> tree::State {
        tree::State::new(State {
            contact: Contact::Nowhere,
            lifts: Vec::new(),
            track: None,
            laid: Spring::at(0.0, GLIDE),
            leaving: None,
            raised: Spring::at(0.0, GLIDE),
            hang: None,
            back: Spring::at(0.0, GLIDE),
            swings: HashMap::new(),
            tune: None,
            bond: Bond::new(),
            last_cut: Cell::new(None),
            running: Vec::new(),
            sent: self.connection.sent,
            grown: Spring::at(self.connection.arrived.unwrap_or(1.0), GLIDE),
            arrived: self.connection.arrived,
            key: self.connection.key,
            arriving: Vec::new(),
            set_out: None,
            color: None,
            former: Vec::new(),
            pace: Pace::default(),
        })
    }

    fn children(&self) -> Vec<Tree> {
        self.sides.iter().map(Tree::new).collect()
    }

    fn diff(&self, tree: &mut Tree) {
        // The page stays what it is when the list appears next to it.
        if tree.children.len() == 2 && self.sides.len() == 1 {
            tree.children.remove(0);
        } else if tree.children.len() == 1 && self.sides.len() == 2 {
            tree.children.insert(0, Tree::new(&self.sides[0]));
        }
        tree.diff_children(&self.sides);
    }

    fn size(&self) -> Size<Length> {
        Size::new(Length::Fill, Length::Fill)
    }

    fn layout(
        &mut self,
        tree: &mut Tree,
        renderer: &Renderer,
        limits: &layout::Limits,
    ) -> layout::Node {
        let size = limits.max();
        let list = if self.sides.len() == 2 { LIST } else { 0.0 };
        let page = size.width - list;
        let widths = if self.sides.len() == 2 {
            vec![list, page]
        } else {
            vec![page]
        };
        let mut x = 0.0;
        let nodes = self
            .sides
            .iter_mut()
            .zip(&mut tree.children)
            .zip(widths)
            .map(|((side, tree), width)| {
                let limits = layout::Limits::new(Size::ZERO, Size::new(width, size.height));
                let node = side.as_widget_mut().layout(tree, renderer, &limits);
                let left = if self.rtl { size.width - x - width } else { x };
                x += width;
                node.move_to(Point::new(left, 0.0))
            })
            .collect();
        layout::Node::with_children(size, nodes)
    }

    fn operate(
        &mut self,
        tree: &mut Tree,
        layout: Layout<'_>,
        renderer: &Renderer,
        operation: &mut dyn Operation,
    ) {
        operation.container(None, layout.bounds());
        operation.traverse(&mut |operation| {
            for ((side, tree), layout) in self
                .sides
                .iter_mut()
                .zip(&mut tree.children)
                .zip(layout.children())
            {
                side.as_widget_mut()
                    .operate(tree, layout, renderer, operation);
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
        for ((side, tree), layout) in self
            .sides
            .iter_mut()
            .zip(&mut tree.children)
            .zip(layout.children())
        {
            side.as_widget_mut().update(
                tree, event, layout, cursor, renderer, clipboard, shell, viewport,
            );
        }

        let Event::Window(window::Event::RedrawRequested(now)) = event else {
            return;
        };
        let state = tree.state.downcast_mut::<State>();
        let mut contact = self.socket.contact();
        state.make_room(&mut contact);
        let lifts = state.lifts.iter().map(Spring::value).collect();
        self.socket.0.borrow_mut().lifts = lifts;
        // Going from row to row, the list moves the line. Coming from somewhere
        // else, it is laid anew.
        if std::mem::discriminant(&contact) != std::mem::discriminant(&state.contact) {
            let corners = self.corners(&state.contact, layout.bounds());
            if opening::is_on() && corners.len() > 1 {
                // It goes back to where it came from, and takes the last page along.
                state.leaving = Some(self.leave(state, &corners));
            }
            let goes_on = self.goes_on && state.contact == Contact::Nowhere;
            state.laid.jump(if goes_on { 1.0 } else { 0.0 });
            state.laid.aim(1.0);
        }
        state.contact = contact;
        if opening::is_on() {
            // It is not laid but written.
            state.laid.jump(1.0);
            let corners = self.corners(&state.contact, layout.bounds());
            if opening::go_on(*now, Course::Stays, corners) {
                shell.request_redraw();
            }
        }
        state.recolour(self.line);
        state.catch_up(self.connection, *now);
        let was_open = state.bond.is_open();
        let has_come = self.has_come(state, layout.bounds());
        let waiting = self.connection.waiting;
        let waiting = waiting.saturating_sub(state.running.len());
        let waited = state.bond.heed(self.connection, has_come, waiting);
        if waited > 0 {
            let corners = self.corners(&state.contact, layout.bounds());
            if let Some(gap) = self.gap(state, &corners, &Path::through(&corners, BEND)) {
                state.run_on(waited, gap.far);
            }
        }
        if state.bond.is_open() != was_open {
            // Whatever hangs below it has to hear of that.
            shell.request_redraw();
        }
        self.socket.0.borrow_mut().is_open = Some(state.bond.is_open());
        if self.connection.sent != state.sent {
            let corners = self.corners(&state.contact, layout.bounds());
            state.send(self.connection.sent, Path::through(&corners, BEND).length());
        }

        let track = self.socket.track();
        if track.is_none() {
            state.raised.jump(0.0);
        }
        state.raised.aim(if track.is_some() { 1.0 } else { 0.0 });
        // Where pictures hang is remembered until the line has been taken back.
        let hang = self.socket.hung().filter(|_| track.is_some());
        state.back.aim(if hang.is_some() { 1.0 } else { 0.0 });
        if track.is_none() {
            state.back.jump(0.0);
        }
        state.hang = hang.or(state.hang);
        let swinging = state.listen(track.as_ref(), *now);
        state.track = track;
        let beads = self.beads(state, layout.bounds());
        self.socket.0.borrow_mut().beads = Some(beads);

        let is_moving = state.is_moving();
        if is_moving {
            shell.request_redraw();
        } else if swinging == Swinging::Voices || (swinging == Swinging::Tune && is_allowed()) {
            keep_swinging(shell, *now);
        }
        if is_moving || swinging == Swinging::Voices {
            let seconds = state.pace.tick(*now);
            state.step(seconds);
        } else {
            state.pace.rest();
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
        self.sides
            .iter()
            .zip(&tree.children)
            .zip(layout.children())
            .map(|((side, tree), layout)| {
                side.as_widget()
                    .mouse_interaction(tree, layout, cursor, viewport, renderer)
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
        // A string swings behind the letters that stand on it.
        let state = tree.state.downcast_ref::<State>();
        let mut pen = Pen::new();
        self.draw_track(state, layout.bounds(), Part::Floor, &mut pen);
        pen.finish(renderer, *viewport);
        renderer.with_layer(*viewport, |renderer| {
            for ((side, tree), layout) in
                self.sides.iter().zip(&tree.children).zip(layout.children())
            {
                side.as_widget()
                    .draw(tree, renderer, theme, style, layout, cursor, viewport);
            }
        });
        let mut pen = Pen::new();
        self.draw_track(state, layout.bounds(), Part::Way, &mut pen);
        self.draw_line(state, layout.bounds(), &mut pen);
        state.last_cut.set(self.socket.0.borrow_mut().cut.take());
        renderer.with_layer(*viewport, |renderer| pen.finish(renderer, *viewport));
    }

    fn overlay<'b>(
        &'b mut self,
        tree: &'b mut Tree,
        layout: Layout<'b>,
        renderer: &Renderer,
        viewport: &Rectangle,
        translation: Vector,
    ) -> Option<overlay::Element<'b, Message, Theme, Renderer>> {
        overlay::from_children(
            &mut self.sides,
            tree,
            layout,
            renderer,
            viewport,
            translation,
        )
    }
}

impl<'a, Message: 'a> From<Switchboard<'a, Message>> for Element<'a, Message> {
    fn from(switchboard: Switchboard<'a, Message>) -> Self {
        Self::new(switchboard)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const WINDOW: Size = Size::new(1100.0, 720.0);

    #[test]
    fn the_line_leads_from_the_row_to_the_end_of_the_page() {
        let corners = corners(&Contact::Row(158.0), WINDOW);
        let line = Path::through(&corners, BEND);
        assert_eq!(line.at(0.0), Point::new(OUTSIDE, 158.0));
        let end = Point::new(1100.0 - EDGE, 720.0 - FOOT);
        assert!(line.at(line.length()).distance(end) < 0.01);
    }

    #[test]
    fn it_can_break_wherever_the_row_is() {
        let small = Size::new(420.0, 480.0);
        let rows = [80.0, 300.0, 600.0, 650.0, 683.0].map(|y| (Contact::Row(y), WINDOW));
        for (contact, window) in rows.into_iter().chain([(Contact::Title(84.0), small)]) {
            let corners = corners(&contact, window);
            let line = Path::through(&corners, BEND);
            let (from, to) = room(&contact, &corners, &line).unwrap();
            assert!(
                from > 100.0 && to > from && to < line.length() - 50.0,
                "{contact:?}"
            );
        }
        let rows = vec![200.0];
        let everybody = Contact::Everybody { rows, count: 1 };
        let corners = corners(&everybody, WINDOW);
        let line = Path::through(&corners, BEND);
        assert_eq!(room(&everybody, &corners, &line), None);
    }

    #[test]
    fn messages_that_have_waited_run_on_in_their_order() {
        let mut state = at_rest();
        state.run_on(3, 360.0);
        let way = |sent: &Sent| {
            let from = sent.from.unwrap();
            from * (1.0 - sent.way())
        };
        let places: Vec<_> = state.running.iter().map(way).collect();
        assert_eq!(places, [0, 1, 2].map(|index| slot(360.0, index)));
        for _ in 0..40 {
            state.step(1.0 / 60.0);
            let places: Vec<_> = state.running.iter().map(way).collect();
            assert!(places.is_sorted_by(|a, b| a < b), "{places:?}");
            assert!(state.running.iter().all(|sent| sent.size() >= 1.0));
        }
        assert!(way(&state.running[0]) < 300.0);
        // What is written now goes behind them.
        state.send(1, 1500.0);
        assert!(state.running[3].way() <= 0.0 && state.running[3].from.is_none());
        for _ in 0..200 {
            state.step(1.0 / 60.0);
        }
        assert_eq!(state.running, []);
    }

    #[test]
    fn the_way_to_the_track_begins_where_the_line_bends() {
        let size = Size::new(1000.0, 640.0);
        let corners = branch(&Contact::Row(200.0), 76.0, size);
        let front = Path::through(&corners, BEND);
        let (leaves, floor) = joints(&corners, &front).unwrap();
        let near = |one: Point, other: Point| one.distance(other) < 0.3;
        assert!(near(front.at(leaves), Point::new(LIST - BEND, 200.0)));
        assert!(near(front.at(floor), Point::new(LIST + BEND, 76.0)));
    }

    #[test]
    fn the_track_branches_off_wherever_the_row_is() {
        for row in [80.0, 140.0, 150.0, 152.0, 600.0] {
            for contact in [Contact::Row(row), Contact::Title(84.0)] {
                let line = Path::through(&branch(&contact, 150.0, WINDOW), BEND);
                let end = line.at(line.length());
                assert_eq!(end, Point::new(WINDOW.width - EDGE, 150.0), "{row}");
                // Its last part is straight.
                assert_eq!(line.at(line.length() - 600.0).y, 150.0, "{row}");
            }
        }
        assert_eq!(branch(&Contact::Nowhere, 150.0, WINDOW), []);
    }

    fn at_rest() -> State {
        State {
            contact: Contact::Nowhere,
            lifts: Vec::new(),
            track: None,
            leaving: None,
            laid: Spring::at(1.0, GLIDE),
            raised: Spring::at(0.0, GLIDE),
            hang: None,
            back: Spring::at(0.0, GLIDE),
            swings: HashMap::new(),
            tune: None,
            bond: Bond::new(),
            last_cut: Cell::new(None),
            running: Vec::new(),
            sent: 0,
            grown: Spring::at(1.0, GLIDE),
            arrived: None,
            key: 0,
            arriving: Vec::new(),
            set_out: None,
            color: None,
            former: Vec::new(),
            pace: Pace::default(),
        }
    }

    #[test]
    fn a_new_colour_climbs_the_line_from_below() {
        let (old, new) = (Color::BLACK, Color::WHITE);
        let mut state = at_rest();
        state.recolour(old);
        assert!(state.former.is_empty(), "the first one is there at once");
        state.recolour(new);
        // It waits until everything else has changed.
        state.step(LATER / 2.0);
        assert_eq!(state.bands(100.0, new).at(1.0), old);
        state.step(LATER / 2.0 + 0.2);
        let bands = state.bands(100.0, new);
        assert_eq!((bands.at(1.0), bands.at(99.0)), (new, old));
        let parts: Vec<_> = bands.between(0.0, 100.0).collect();
        assert_eq!(parts.len(), 2);
        assert_eq!((parts[0].0, parts[1].1), (0.0, 100.0));
        assert_eq!(parts[0].1, parts[1].0);
        for _ in 0..60 {
            state.step(0.05);
        }
        assert!(!state.is_moving());
        assert_eq!(state.bands(100.0, new).at(99.0), new);
    }

    #[test]
    fn colours_follow_each_other_when_somebody_changes_their_mind() {
        let (a, b, c) = (Color::BLACK, Color::WHITE, Color::from_rgb(1.0, 0.0, 0.0));
        let mut state = at_rest();
        for color in [a, b] {
            state.recolour(color);
        }
        state.step(LATER + 0.15);
        let before = state.bands(100.0, b);
        state.recolour(c);
        // What can be seen already stays as it is.
        let after = state.bands(100.0, c);
        for place in 0..100 {
            let place = place as f32 + 0.5;
            assert_eq!(before.at(place), after.at(place), "{place}");
        }
        state.step(LATER + 0.05);
        let all: Vec<_> = state.bands(100.0, c).between(0.0, 100.0).collect();
        let colors: Vec<_> = all.iter().map(|(_, _, color)| *color).collect();
        assert_eq!(colors, [c, b, a]);
    }

    #[test]
    fn a_message_sets_off_when_the_button_has_sunk() {
        let mut state = at_rest();
        state.send(1, 1500.0);
        let [message] = state.running[..] else {
            panic!("{:?}", state.running);
        };
        assert_eq!((message.size(), message.way()), (0.0, 0.0));
        // The button takes this long for most of its way.
        state.step(GLIDE);
        assert!(state.running[0].size() > 0.5);
        assert_eq!(state.running[0].way(), 0.0);
        state.step(SETS_OFF);
        assert!(state.running[0].way() > 0.0);
        assert!(state.is_moving());
        state.step(1.5);
        assert!(state.running.is_empty() && !state.is_moving());
    }

    #[test]
    fn an_eye_can_follow_a_message() {
        // From a small window to one that is as large as it gets.
        for length in [900.0, 1500.0, 2200.0] {
            let mut message = Sent::after(None, length).unwrap();
            let mut fastest = 0.0_f32;
            while !message.has_arrived() {
                let before = message.way();
                message.age += 0.01;
                fastest = fastest.max((message.way() - before) * length / 0.01);
            }
            assert!(fastest < 1600.0, "{length}: {fastest}");
            assert!(message.age < 3.0);
        }
    }

    #[test]
    fn messages_keep_a_distance() {
        let mut state = at_rest();
        state.send(2, 1500.0);
        assert_eq!(state.running.len(), 2);
        for _ in 0..20 {
            state.step(0.05);
        }
        let [first, second] = state.running[..] else {
            panic!("{:?}", state.running);
        };
        assert!(first.way() > second.way() + 0.05);
        // Whoever sends one after the other sees some of them, but not for minutes.
        for sent in 3..60 {
            state.send(sent, 1500.0);
        }
        assert!(state.running.len() < 8, "{}", state.running.len());
        let last = state.running.last().unwrap();
        assert!(last.age > -2.0, "{last:?}");
    }

    #[test]
    fn a_message_stays_in_its_own_conversation() {
        let now = Instant::now();
        let connection = |key, sent| Connection {
            key,
            sent,
            ..Connection::default()
        };
        let mut state = at_rest();
        state.catch_up(connection(1, 7), now);
        assert_eq!(state.running, [], "all of that was somewhere else");
        state.send(8, 1500.0);
        assert_eq!(state.running.len(), 1);
        state.catch_up(connection(2, 8), now);
        assert_eq!(state.running, []);
    }

    #[test]
    fn only_voices_make_the_line_swing() {
        assert!(sway(0.2, 7.0) <= 0.0);
        assert!((sway(1.0, 7.0) - 7.0).abs() < 1e-6);
    }

    #[test]
    fn it_passes_everybody_and_comes_back() {
        let everybody = |rows: Vec<f32>| Contact::Everybody { rows, count: 9 };
        let rows = everybody(vec![300.0, 480.0, 660.0]);
        let corners = corners(&rows, WINDOW);
        assert_eq!(corners.len(), 8);
        let line = Path::through(&corners, BEND);
        assert!(line.length() > 3.0 * 700.0);
        let nobody = everybody(Vec::new());
        assert_eq!(super::corners(&nobody, WINDOW), []);
    }
}
