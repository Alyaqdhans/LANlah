//! The entrance of LANlah: an empty window, and one line that draws everything else.
//!
//! At first there is only the user. Next to their name a pen is put down and leaves a dot, as
//! at the beginning of every letter. From there the line is written in one stroke, and whatever
//! belongs to it comes out of it where it has passed: what stands on the line rises, what hangs
//! below it comes down, and what is next to it comes out sideways.
//!
//! Nothing waits for any of that. Everything has its place from the first moment and works
//! there, it is only drawn somewhere else. A key or a press ends it at once.

use std::cell::{Cell, RefCell};

use iced::advanced::layout::{Layout, Limits, Node};
use iced::advanced::widget::{Operation, Tree, Widget};
use iced::advanced::{Clipboard, Renderer as _, Shell, mouse, overlay, renderer};
use iced::time::Instant;
use iced::{Color, Event, Length, Point, Rectangle, Size, Theme, Vector, keyboard, touch, window};

use super::Element;
use super::bond::Gap;
use super::motion::{self, Pace};
use super::switchboard::{Socket, beginning};
use super::wire::{BEND, Path, Pen, WIDTH};
use crate::render::Renderer;
use crate::splash::{self, Flight};

/// How long there is nobody but the user, in seconds. The system is still busy with showing the
/// window during most of that.
const EMPTY: f32 = 0.24;
/// How long they take to come.
const BEGIN: f32 = 0.36;
/// How long there is only the dot next to them.
const DOT: f32 = 0.15;
/// How long there is nothing at all, where the line comes from outside.
const NOTHING: f32 = 0.16;
/// How much of a line has to be there before a page comes out of it.
const ENOUGH: f32 = 0.86;
/// How much later the end of a line follows that only passes by.
const PASSES: f32 = 0.3;
/// How long somebody may take to find out where the line leads.
const PATIENCE: f32 = 0.6;
/// How long the ball of the logo may take to set off.
const LOST: f32 = 1.5;
/// The longest step between two pictures. On a slow computer it has fewer of them, and is over
/// in time.
const LONGEST: f32 = 0.2;
/// How long the pen takes for a line of this length.
const STROKE: f32 = 0.86;
const USUAL: f32 = 1500.0;
/// How long something takes to come out of the line.
const RISE: f32 = 0.52;
/// When the last thing has come to rest, after the pen has.
const REST: f32 = 0.62;
/// Half the size of the dot.
const NIB: f32 = 6.5;
/// How much thicker the line is where it has just been written, and how soon it is not.
const WET: f32 = 6.0;
const DRY: f32 = 0.1;
/// How far the pen has to be away for the full thickness, because it ends in a point.
const POINT: f32 = 26.0;
/// How many times faster everything is when somebody only goes from one page to another.
const HASTE: f32 = 2.6;
/// The furthest something comes out sideways.
const ASIDE: f32 = 340.0;
/// How much later the lower end of a sheet follows its upper one, so that it stretches.
const LAG: f32 = 0.07;

thread_local! {
    static ENTRANCE: RefCell<Entrance> = RefCell::new(Entrance::default());
    /// Whether there has been a window since the start.
    static WAS_OPEN: Cell<bool> = const { Cell::new(false) };
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
enum Phase {
    /// Everything is there.
    #[default]
    Over,
    /// It begins with the first picture of the window.
    Announced,
    Goes,
}

#[derive(Debug, Default)]
struct Entrance {
    phase: Phase,
    /// Seconds since the first picture.
    time: f32,
    pace: Pace,
    /// Whether it is only about the page next to the list.
    is_turn: bool,
    /// Whether anybody has said lately where the line leads.
    is_drawn: bool,
    course: Course,
    /// When the pen sets off.
    begin: f32,
    /// Whether the ball of the logo brings the dot, so that it does not have to come by itself.
    is_brought: bool,
    /// The way of the line in the window.
    corners: Vec<Point>,
    path: Path,
}

/// Where the line comes from, and whether it stays.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum Course {
    /// It begins next to the user, with a dot.
    #[default]
    Stays,
    /// It comes from outside of the window.
    Outside,
    /// It begins next to the user and leaves the window again.
    Passes,
}

/// How something belongs to the line.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Way {
    /// It is where the line begins, and there before anything else.
    Begins,
    /// It stands on it.
    Stands,
    /// It hangs below it.
    Hangs,
    /// It is next to where the line leads up or down.
    Beside,
    /// It stands on it if there is a line below, and is next to it otherwise.
    Near,
    /// It comes out of a line that everything else on its page comes out of as well.
    Rises,
    /// It steps onto that line when everything else is there.
    Steps,
}

/// Where something is drawn that has not arrived yet.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Place {
    /// How far it is from where it belongs.
    pub(crate) shift: Vector,
    /// Where it can be seen, which is on its side of the line.
    pub(crate) clip: Rectangle,
}

/// Not to be seen yet.
const HIDDEN: Place = Place {
    shift: Vector::ZERO,
    clip: Rectangle {
        x: 0.0,
        y: 0.0,
        width: 0.0,
        height: 0.0,
    },
};

impl Place {
    /// Nothing, if it is where it belongs.
    fn unless_there(self) -> Option<Self> {
        let is_there = self.shift.x.abs() < 0.3 && self.shift.y.abs() < 0.3;
        (!is_there || self == HIDDEN).then_some(self)
    }
}

/// Whether this is the first window since the start. Only the first one who asks hears that.
pub(crate) fn is_first() -> bool {
    !WAS_OPEN.replace(true)
}

/// Lets the window that comes next open like that.
pub(crate) fn announce() {
    if motion::is_allowed() {
        ENTRANCE.with_borrow_mut(|entrance| entrance.phase = Phase::Announced);
    }
}

/// Lets a page come out of its line, because somebody has gone there from another one. Everything
/// else stays as it is. Returns false if nothing like that happens.
pub(crate) fn turn() -> bool {
    motion::is_allowed()
        && ENTRANCE.with_borrow_mut(|entrance| {
            // While the window opens, all of it does so already.
            let is_free = entrance.phase == Phase::Over || entrance.is_turn;
            if is_free {
                *entrance = Entrance {
                    phase: Phase::Goes,
                    begin: DOT,
                    is_turn: true,
                    ..Entrance::default()
                };
            }
            is_free
        })
}

/// Whether the window is still being drawn.
pub(crate) fn is_on() -> bool {
    ENTRANCE.with_borrow(|entrance| entrance.phase != Phase::Over)
}

/// Whoever has something to do does not have to wait for anything: a key or a press ends it, and
/// does what it always does. Only Escape does nothing else, and then this returns true.
pub(crate) fn heed<Message>(event: &Event, shell: &mut Shell<'_, Message>) -> bool {
    let is_escape = matches!(
        event,
        Event::Keyboard(keyboard::Event::KeyPressed {
            key: keyboard::Key::Named(keyboard::key::Named::Escape),
            ..
        })
    );
    let is_busy = matches!(
        event,
        Event::Mouse(mouse::Event::ButtonPressed(_) | mouse::Event::WheelScrolled { .. })
            | Event::Keyboard(keyboard::Event::KeyPressed { .. })
            | Event::Touch(touch::Event::FingerPressed { .. })
    );
    // Between two pages, nothing has to be ended. Everything works meanwhile.
    let is_opening = ENTRANCE.with_borrow(|entrance| !entrance.is_turn);
    if !is_busy || !is_on() || !is_opening {
        return false;
    }
    ENTRANCE.with_borrow_mut(|entrance| *entrance = Entrance::default());
    splash::end();
    shell.request_redraw();
    if is_escape {
        shell.capture_event();
    }
    is_escape
}

/// Goes on along these corners. Returns whether there is more to come.
pub(crate) fn go_on(now: Instant, course: Course, corners: Vec<Point>) -> bool {
    ENTRANCE.with_borrow_mut(|entrance| entrance.go_on(now, course, corners))
}

/// Shows everything if there is no line in the window that could draw it. Or it would stay empty.
pub(crate) fn check<Message>(shell: &mut Shell<'_, Message>) {
    ENTRANCE.with_borrow_mut(|entrance| {
        let is_drawn = std::mem::take(&mut entrance.is_drawn);
        if entrance.phase != Phase::Over && !is_drawn {
            *entrance = Entrance::default();
            shell.request_redraw();
        }
    });
}

/// Writes the line, as far as it is. It can have broken already because nobody is there.
pub(super) fn write(pen: &mut Pen, color: Color, gap: Option<&Gap>) {
    ENTRANCE.with_borrow(|entrance| entrance.write(pen, color, gap));
}

/// Whether all of the line is there, while other things still come out of it.
pub(super) fn has_written() -> bool {
    ENTRANCE.with_borrow(|entrance| {
        entrance.phase == Phase::Goes && !entrance.corners.is_empty() && entrance.is_written()
    })
}

/// Where something is drawn that belongs to the line like this, unless it has arrived.
pub(crate) fn place(area: Rectangle, way: Way) -> Option<Place> {
    ENTRANCE.with_borrow(|entrance| match entrance.phase {
        Phase::Over => None,
        Phase::Announced => Some(HIDDEN),
        // The list is there all the time.
        Phase::Goes if entrance.is_turn && matches!(way, Way::Begins | Way::Near) => None,
        Phase::Goes => entrance.find(area, way).map_or_else(
            // There is no line next to it, so it comes when all of it has been written.
            || (!entrance.is_written()).then_some(HIDDEN),
            Place::unless_there,
        ),
    })
}

/// How far a spring without a bounce has come after some seconds, from 0 to 1.
fn pull(seconds: f32, response: f32) -> f32 {
    if seconds <= 0.0 {
        return 0.0;
    }
    let way = std::f32::consts::TAU / response * seconds;
    1.0 - (1.0 + way) * (-way).exp()
}

/// How far the pen has come at a share of its time: it sets off slowly, is quick around the
/// bends and takes its time at the end, where it meets people.
fn stroke(share: f32) -> f32 {
    let share = share.clamp(0.0, 1.0);
    // A cubic curve from (0, 0) to (1, 1), pulled by these two points.
    let (x1, y1, x2, y2) = (0.56, 0.0, 0.3, 1.0);
    let along = |a: f32, b: f32, t: f32| {
        let rest = 1.0 - t;
        3.0 * a * t * rest * rest + 3.0 * b * t * t * rest + t * t * t
    };
    let (mut low, mut high) = (0.0, 1.0);
    for _ in 0..20 {
        let middle = f32::midpoint(low, high);
        if along(x1, x2, middle) < share {
            low = middle;
        } else {
            high = middle;
        }
    }
    along(y1, y2, f32::midpoint(low, high))
}

/// A straight part of the line, and how far it is to where it begins.
struct Straight {
    from: Point,
    to: Point,
    start: f32,
}

impl Entrance {
    fn go_on(&mut self, now: Instant, course: Course, corners: Vec<Point>) -> bool {
        let haste = if self.is_turn { HASTE } else { 1.0 };
        self.time += self.pace.tick_within(now, LONGEST) * haste;
        // Nobody knows yet where it leads.
        let is_lost = corners.len() < 2;
        if self.phase == Phase::Over || !motion::is_allowed() || (is_lost && self.time > PATIENCE) {
            *self = Self::default();
            return false;
        }
        self.is_drawn = true;
        if is_lost {
            return true;
        }
        if self.phase == Phase::Announced {
            self.begin = match splash::flight(corners[0]) {
                Flight::None => match course {
                    Course::Stays | Course::Passes => EMPTY + DOT,
                    Course::Outside => NOTHING,
                },
                // The ball of the logo has to see the window before it sets off.
                Flight::Waits if self.time < LOST => return true,
                Flight::Waits => EMPTY + DOT,
                Flight::Lands(left) => {
                    self.is_brought = true;
                    left.as_secs_f32()
                }
            };
            self.phase = Phase::Goes;
            self.time = 0.0;
        }
        self.course = course;
        self.path = Path::through(&corners, BEND);
        self.corners = corners;
        if self.time > self.begin + self.duration() + REST {
            *self = Self::default();
            return false;
        }
        true
    }

    /// How long the pen takes. A longer line is written faster, but not that much.
    fn duration(&self) -> f32 {
        STROKE * (self.path.length() / USUAL).max(0.4).sqrt()
    }

    /// Where the pen is, counted from where the line begins.
    fn tip(&self) -> f32 {
        self.reached(self.time)
    }

    /// The same at another time.
    fn reached(&self, time: f32) -> f32 {
        self.path.length() * stroke((time - self.begin) / self.duration())
    }

    /// Seconds since the pen has passed a place. Below zero, it is still on its way there.
    fn since(&self, distance: f32) -> f32 {
        let wanted = distance / self.path.length().max(1.0);
        let (mut low, mut high) = (0.0, 1.0);
        for _ in 0..16 {
            let middle = f32::midpoint(low, high);
            if stroke(middle) < wanted {
                low = middle;
            } else {
                high = middle;
            }
        }
        self.time - self.begin - self.duration() * low
    }

    fn write(&self, pen: &mut Pen, color: Color, gap: Option<&Gap>) {
        if self.phase != Phase::Goes {
            return;
        }
        let tip = self.tip();
        let is_done = tip >= self.path.length() - 0.5;
        let end = match self.course {
            Course::Passes => self.reached(self.time - PASSES),
            Course::Stays | Course::Outside => 0.0,
        };
        if self.time > self.begin {
            // Fresh ink is thicker, and the pen has a point.
            let thickness = |distance: f32| {
                let fresh = WET * (-self.since(distance).max(0.0) / DRY).exp();
                let point = if is_done {
                    1.0
                } else {
                    ((tip - distance + 3.0) / POINT).min(1.0)
                };
                WIDTH + fresh * point
            };
            if let Some(gap) = gap {
                for (start, part) in gap.parts(&self.path, tip) {
                    pen.stroke(&part, color, |distance| thickness(start + distance));
                }
            } else {
                let part = self.path.part(end, tip).fine(6.0);
                pen.stroke(&part, color, |distance| thickness(end + distance));
            }
        }
        let begun = self.time - self.begin;
        let come = if self.is_brought {
            // Until then, it is a ball.
            f32::from(u8::from(begun >= 0.0))
        } else {
            pull(begun + DOT, 0.17)
        };
        let size = come * (1.0 - pull(begun - 0.02, 0.3));
        if let Some(&start) = self.corners.first()
            && size > 0.02
        {
            pen.nib(start, NIB * size, color);
        }
    }

    fn straights(&self) -> impl Iterator<Item = Straight> {
        let mut start = 0.0;
        self.corners.windows(2).map(move |pair| {
            let (from, to) = (pair[0], pair[1]);
            let straight = Straight { from, to, start };
            start += from.distance(to);
            straight
        })
    }

    /// The closest level part of the line that something stands on, or hangs from.
    fn level(&self, area: Rectangle, stands: bool) -> Option<Straight> {
        let edge = if stands { area.y + area.height } else { area.y };
        let ahead = |y: f32| if stands { y - edge } else { edge - y };
        // A page can go on below the line it stands on.
        let slack = if stands { 40.0 } else { 6.0 };
        self.straights()
            .filter(|straight| is_level(straight) && spans(straight, area))
            .filter(|straight| ahead(straight.from.y) > -slack)
            .min_by(|a, b| ahead(a.from.y).total_cmp(&ahead(b.from.y)))
    }

    /// Whether the pen has arrived.
    fn is_written(&self) -> bool {
        self.time > self.begin + self.duration()
    }

    /// Where something is now that belongs to the line like this.
    fn find(&self, area: Rectangle, way: Way) -> Option<Place> {
        if way == Way::Begins {
            let left = 1.0 - pull(self.time - 0.03, BEGIN);
            let shift = Vector::new(0.0, area.height * left);
            return Some(Place { shift, clip: area });
        }
        let way = match way {
            Way::Near if self.level(area, true).is_some() => Way::Stands,
            Way::Near => Way::Beside,
            way => way,
        };
        let all = Rectangle::new(Point::new(-1e5, -1e5), Size::new(2e5, 2e5));
        // Corners are longer than bends, so all distances are a little too long.
        let whole: f32 = self
            .corners
            .windows(2)
            .map(|pair| pair[0].distance(pair[1]))
            .sum();
        let scale = self.path.length() / whole.max(1.0);
        let half = WIDTH / 2.0;
        let (since, shift, clip) = if way == Way::Beside {
            // The closest part that leads up or down.
            let middle = area.center();
            let apart = |straight: &Straight| {
                let x = straight.from.x;
                let across = (area.x - x).max(x - area.x - area.width).max(0.0);
                let (top, bottom) = order(straight.from.y, straight.to.y);
                across + (top - middle.y).max(middle.y - bottom).max(0.0)
            };
            let straight = self
                .straights()
                .filter(|straight| !is_level(straight))
                .min_by(|a, b| apart(a).total_cmp(&apart(b)))?;
            let (top, bottom) = order(straight.from.y, straight.to.y);
            let y = middle.y.clamp(top, bottom);
            let x = straight.from.x;
            let since = self.since((straight.start + (straight.from.y - y).abs()) * scale);
            if middle.x < x {
                let clip = Rectangle {
                    width: x - half - all.x,
                    ..all
                };
                (since, Vector::new((x - area.x).min(ASIDE), 0.0), clip)
            } else {
                let clip = Rectangle { x: x + half, ..all };
                let way = (area.x + area.width - x).min(ASIDE);
                (since, Vector::new(-way, 0.0), clip)
            }
        } else {
            let stands = way != Way::Hangs;
            let straight = self.level(area, stands)?;
            let y = straight.from.y;
            // Everything between two lines moves as one sheet, so that nothing passes anything.
            // What hangs below a line mirrors what stands on it.
            let before = self
                .straights()
                .filter(|other| is_level(other) && spans(other, area) && other.from.y < y - 1.0)
                .map(|other| other.from.y)
                .fold(0.0, f32::max);
            // Whoever steps onto it only needs a little.
            let far = if way == Way::Steps {
                area.height
            } else {
                y - before
            };
            // Whatever the pen meets first comes first.
            let is_forth = straight.from.x <= straight.to.x;
            let near = if is_forth {
                area.x
            } else {
                area.x + area.width
            };
            let along = if is_forth {
                near - straight.from.x
            } else {
                straight.from.x - near
            };
            let length = straight.from.distance(straight.to);
            let along = match way {
                Way::Steps => length,
                Way::Rises => length * ENOUGH,
                _ => along.clamp(0.0, length),
            };
            let depth = ((area.y - before) / far.max(1.0)).clamp(0.0, 1.0);
            let lag = LAG * if stands { depth } else { 1.0 };
            let since = self.since((straight.start + along) * scale) - lag;
            if stands {
                let clip = Rectangle {
                    height: y - half - all.y,
                    ..all
                };
                (since, Vector::new(0.0, far), clip)
            } else {
                let clip = Rectangle { y: y + half, ..all };
                (since, Vector::new(0.0, -far), clip)
            }
        };
        if since <= 0.0 {
            return Some(HIDDEN);
        }
        let shift = shift * (1.0 - pull(since, RISE));
        Some(Place { shift, clip })
    }
}

fn is_level(straight: &Straight) -> bool {
    (straight.from.y - straight.to.y).abs() < 0.5
}

/// Whether something lies above or below a part of the line.
fn spans(straight: &Straight, area: Rectangle) -> bool {
    let (left, right) = order(straight.from.x, straight.to.x);
    left < area.x + area.width - 1.0 && right > area.x + 1.0
}

/// The smaller one first.
fn order(a: f32, b: f32) -> (f32, f32) {
    if a < b { (a, b) } else { (b, a) }
}

/// Something that comes out of the line while the window opens.
pub(crate) struct Emerge<'a, Message> {
    content: Element<'a, Message>,
    way: Way,
    /// Whether it is only seen where it belongs, like a list whose end is above something else.
    is_kept: bool,
    /// Tells where the line is while it goes somewhere else.
    socket: Option<Socket>,
}

impl<'a, Message> Emerge<'a, Message> {
    pub(crate) fn new(way: Way, content: impl Into<Element<'a, Message>>) -> Self {
        Self {
            content: content.into(),
            way,
            is_kept: false,
            socket: None,
        }
    }

    /// Lets the line uncover it like a blind when it goes somewhere else, instead of passing
    /// through it.
    pub(crate) fn uncovered(mut self, socket: &Socket) -> Self {
        self.socket = Some(socket.clone());
        self
    }

    /// Where it is drawn, if that is not where it belongs, or not all of it can be seen.
    fn place(&self, area: Rectangle, viewport: &Rectangle) -> Option<Place> {
        if is_on() {
            return place(area, self.way).map(|place| Place {
                clip: if self.is_kept {
                    place.clip.intersection(&area).unwrap_or_default()
                } else {
                    place.clip
                },
                ..place
            });
        }
        let stands = self.way == Way::Stands;
        let y = self.socket.as_ref()?.passes(stands)?;
        let bottom = viewport.y + viewport.height;
        let (from, to) = if stands {
            (viewport.y, y - WIDTH / 2.0)
        } else {
            (y + WIDTH / 2.0, bottom)
        };
        let clip = Rectangle {
            y: from,
            height: (to - from).max(0.0),
            ..*viewport
        };
        let shift = Vector::ZERO;
        Some(Place { shift, clip })
    }

    /// Lets it only be seen within its own edges.
    pub(crate) const fn kept(mut self) -> Self {
        self.is_kept = true;
        self
    }
}

impl<Message> Widget<Message, Theme, Renderer> for Emerge<'_, Message> {
    fn children(&self) -> Vec<Tree> {
        vec![Tree::new(&self.content)]
    }

    fn diff(&self, tree: &mut Tree) {
        tree.diff_children(std::slice::from_ref(&self.content));
    }

    fn size(&self) -> Size<Length> {
        self.content.as_widget().size()
    }

    fn layout(&mut self, tree: &mut Tree, renderer: &Renderer, limits: &Limits) -> Node {
        self.content
            .as_widget_mut()
            .layout(&mut tree.children[0], renderer, limits)
    }

    fn operate(
        &mut self,
        tree: &mut Tree,
        layout: Layout<'_>,
        renderer: &Renderer,
        operation: &mut dyn Operation,
    ) {
        self.content
            .as_widget_mut()
            .operate(&mut tree.children[0], layout, renderer, operation);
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
        self.content.as_widget_mut().update(
            &mut tree.children[0],
            event,
            layout,
            cursor,
            renderer,
            clipboard,
            shell,
            viewport,
        );
    }

    fn mouse_interaction(
        &self,
        tree: &Tree,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        viewport: &Rectangle,
        renderer: &Renderer,
    ) -> mouse::Interaction {
        self.content.as_widget().mouse_interaction(
            &tree.children[0],
            layout,
            cursor,
            viewport,
            renderer,
        )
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
        let place = self.place(layout.bounds(), viewport);
        draw_at(place, renderer, viewport, |renderer, viewport| {
            self.content.as_widget().draw(
                &tree.children[0],
                renderer,
                theme,
                style,
                layout,
                cursor,
                viewport,
            );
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
        self.content.as_widget_mut().overlay(
            &mut tree.children[0],
            layout,
            renderer,
            viewport,
            translation,
        )
    }
}

impl<'a, Message: 'a> From<Emerge<'a, Message>> for Element<'a, Message> {
    fn from(emerge: Emerge<'a, Message>) -> Self {
        Self::new(emerge)
    }
}

/// A line that is only there for itself, where there is no list next to a page.
pub(crate) struct Thread {
    color: Color,
    rtl: bool,
    course: Course,
}

impl Thread {
    /// Leads across a page, and everything stands on it. It comes from outside, where everybody
    /// else is.
    pub(crate) const fn inlet(color: Color, rtl: bool) -> Self {
        Self {
            color,
            rtl,
            course: Course::Outside,
        }
    }

    /// Lies above a list that has no line, and draws it when the window opens.
    pub(crate) const fn passing(color: Color, rtl: bool) -> Self {
        Self {
            color,
            rtl,
            course: Course::Passes,
        }
    }

    /// Where it leads in this area.
    fn corners(&self, area: Rectangle) -> Vec<Point> {
        let [from, to] = if self.course == Course::Outside {
            // Its beginning is out of sight.
            let y = area.height / 2.0;
            [Point::new(-2.0 * NIB, y), Point::new(area.width, y)]
        } else {
            let from = beginning(area.size());
            [from, Point::new(area.width + POINT, from.y)]
        };
        let place = |point: Point| {
            let x = if self.rtl {
                area.width - point.x
            } else {
                point.x
            };
            Point::new(area.x + x, area.y + point.y)
        };
        vec![place(from), place(to)]
    }
}

impl<Message> Widget<Message, Theme, Renderer> for Thread {
    fn size(&self) -> Size<Length> {
        let height = match self.course {
            Course::Outside => Length::Fixed(WIDTH),
            Course::Stays | Course::Passes => Length::Fill,
        };
        Size::new(Length::Fill, height)
    }

    fn layout(&mut self, _tree: &mut Tree, _renderer: &Renderer, limits: &Limits) -> Node {
        let height = Widget::<Message, Theme, Renderer>::size(self).height;
        Node::new(limits.resolve(Length::Fill, height, Size::ZERO))
    }

    fn update(
        &mut self,
        _tree: &mut Tree,
        event: &Event,
        layout: Layout<'_>,
        _cursor: mouse::Cursor,
        _renderer: &Renderer,
        _clipboard: &mut dyn Clipboard,
        shell: &mut Shell<'_, Message>,
        _viewport: &Rectangle,
    ) {
        if let Event::Window(window::Event::RedrawRequested(now)) = event
            && is_on()
            && go_on(*now, self.course, self.corners(layout.bounds()))
        {
            shell.request_redraw();
        }
    }

    fn draw(
        &self,
        _tree: &Tree,
        renderer: &mut Renderer,
        _theme: &Theme,
        _style: &renderer::Style,
        layout: Layout<'_>,
        _cursor: mouse::Cursor,
        viewport: &Rectangle,
    ) {
        if is_on() {
            let mut pen = Pen::new();
            write(&mut pen, self.color, None);
            pen.finish(renderer, *viewport);
        } else if self.course == Course::Outside {
            let line = renderer::Quad {
                bounds: layout.bounds(),
                ..renderer::Quad::default()
            };
            renderer.fill_quad(line, self.color);
        }
    }
}

impl<'a, Message: 'a> From<Thread> for Element<'a, Message> {
    fn from(thread: Thread) -> Self {
        Self::new(thread)
    }
}

/// Draws something where it is for now.
pub(crate) fn draw_at(
    place: Option<Place>,
    renderer: &mut Renderer,
    viewport: &Rectangle,
    draw: impl FnOnce(&mut Renderer, &Rectangle),
) {
    let Some(Place { shift, clip }) = place else {
        draw(renderer, viewport);
        return;
    };
    let Some(clip) = clip.intersection(viewport) else {
        return;
    };
    let shift = Vector::new(shift.x.round(), shift.y.round());
    renderer.with_layer(clip, |renderer| {
        renderer.with_translation(shift, |renderer| draw(renderer, &(clip - shift)));
    });
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use super::*;

    /// From the user, up between the two sides, and along a row of people.
    fn corners() -> Vec<Point> {
        vec![
            Point::new(78.0, 706.0),
            Point::new(332.0, 706.0),
            Point::new(332.0, 350.0),
            Point::new(1108.0, 350.0),
        ]
    }

    fn at(seconds: f32) -> Entrance {
        let mut entrance = Entrance {
            phase: Phase::Goes,
            time: seconds,
            begin: EMPTY + DOT,
            ..Entrance::default()
        };
        entrance.corners = corners();
        entrance.path = Path::through(&entrance.corners, BEND);
        entrance
    }

    #[test]
    fn the_pen_goes_from_one_end_to_the_other_and_never_back() {
        let mut before = 0.0;
        for step in 0..=100 {
            let now = stroke(step as f32 / 100.0);
            assert!(now >= before - 1e-4, "{step}");
            before = now;
        }
        assert!(stroke(0.0) < 1e-3 && stroke(1.0) > 0.999);
    }

    #[test]
    fn it_knows_when_the_pen_was_somewhere() {
        for seconds in [0.5, 0.7, 0.9, 1.1] {
            let entrance = at(seconds);
            assert!(entrance.since(entrance.tip()).abs() < 0.01, "{seconds}");
            assert!(entrance.since(entrance.tip() + 50.0) < 0.0);
        }
    }

    #[test]
    fn between_two_pages_it_is_over_soon_and_the_list_stays() {
        assert!(turn());
        let area = Rectangle::new(Point::new(0.0, 80.0), Size::new(300.0, 500.0));
        assert_eq!(place(area, Way::Near), None);
        assert_eq!(place(area, Way::Stands), Some(HIDDEN));
        let mut now = Instant::now();
        let mut pictures = 0;
        while go_on(now, Course::Stays, corners()) {
            now += Duration::from_millis(16);
            pictures += 1;
            if pictures == 15 {
                // Somebody goes back again in the middle of it.
                assert!(turn());
            }
        }
        assert!(!is_on());
        assert!((35..=75).contains(&pictures), "{pictures}");
    }

    #[test]
    fn the_window_is_empty_at_first() {
        let person = Rectangle::new(Point::new(368.0, 250.0), Size::new(170.0, 100.0));
        let name = Rectangle::new(Point::new(368.0, 356.0), Size::new(170.0, 20.0));
        for (area, way) in [
            (person, Way::Stands),
            (name, Way::Hangs),
            (person, Way::Beside),
        ] {
            assert_eq!(at(0.05).find(area, way), Some(HIDDEN), "{way:?}");
        }
        // Nothing hangs from a line that is not there.
        assert_eq!(at(0.05).find(person, Way::Hangs), None);
    }

    #[test]
    fn people_rise_one_after_the_other() {
        let person = |number: f32| {
            Rectangle::new(
                Point::new(368.0 + 176.0 * number, 250.0),
                Size::new(170.0, 98.0),
            )
        };
        let entrance = at(0.95);
        let height = |number: f32| {
            entrance
                .find(person(number), Way::Stands)
                .map_or(0.0, |place| place.shift.y)
        };
        assert!(height(0.0) < height(1.0) && height(1.0) < height(2.0));
        // Nobody can be seen below the line.
        let place = entrance.find(person(1.0), Way::Stands).unwrap();
        assert!(place.clip.y + place.clip.height < 350.0);
    }

    #[test]
    fn the_list_comes_out_on_its_own_side() {
        let entrance = at(0.85);
        let row = Rectangle::new(Point::new(0.0, 540.0), Size::new(312.0, 60.0));
        let place = entrance.find(row, Way::Beside).unwrap();
        assert!(place.shift.x > 0.0 && place.clip.x + place.clip.width < 332.0);
        let absent = Rectangle::new(Point::new(368.0, 540.0), Size::new(600.0, 60.0));
        let place = entrance.find(absent, Way::Beside).unwrap();
        assert!(place.shift.x < 0.0 && place.clip.x > 332.0);
    }

    #[test]
    fn whoever_steps_onto_the_line_comes_last() {
        let letter = Rectangle::new(Point::new(368.0, 250.0), Size::new(90.0, 98.0));
        let end = EMPTY + DOT + at(0.0).duration();
        assert_eq!(at(end - 0.1).find(letter, Way::Steps), Some(HIDDEN));
        let place = at(end + 0.2).find(letter, Way::Steps).unwrap();
        assert!((1.0..98.0).contains(&place.shift.y), "{place:?}");
        // By then, everything else on such a page is on its way already.
        let title = Rectangle::new(Point::new(368.0, 120.0), Size::new(600.0, 60.0));
        let place = at(end).find(title, Way::Rises).unwrap();
        assert!((1.0..350.0).contains(&place.shift.y), "{place:?}");
    }

    #[test]
    fn a_slow_computer_does_not_take_longer() {
        let mut entrance = Entrance {
            phase: Phase::Announced,
            ..Entrance::default()
        };
        let start = Instant::now();
        let mut now = start;
        while entrance.go_on(now, Course::Stays, corners()) {
            now += Duration::from_millis(180);
        }
        let took = now - start;
        assert!(took < Duration::from_millis(2100), "{took:?}");
    }

    #[test]
    fn a_line_that_leads_nowhere_does_not_keep_the_window_empty() {
        let mut entrance = Entrance {
            phase: Phase::Announced,
            ..Entrance::default()
        };
        let mut now = Instant::now();
        let mut pictures = 0;
        while entrance.go_on(now, Course::Stays, Vec::new()) {
            now += Duration::from_millis(16);
            pictures += 1;
            assert!(pictures < 60, "it stays empty");
        }
        assert_eq!(entrance.phase, Phase::Over);
    }

    #[test]
    fn a_line_that_passes_by_is_gone_in_the_end() {
        let mut entrance = at(EMPTY + DOT + 0.2);
        entrance.course = Course::Passes;
        assert!(entrance.reached(entrance.time - PASSES) < entrance.tip());
        entrance.time = entrance.begin + entrance.duration() + REST;
        let gone = entrance.reached(entrance.time - PASSES);
        assert!(gone >= entrance.path.length() - 0.5, "{gone}");
    }

    #[test]
    fn everything_arrives_and_then_it_is_over() {
        let mut entrance = Entrance {
            phase: Phase::Announced,
            ..Entrance::default()
        };
        let mut now = Instant::now();
        let mut pictures = 0;
        while entrance.go_on(now, Course::Stays, corners()) {
            now += Duration::from_millis(16);
            pictures += 1;
            assert!(pictures < 200, "it never ends");
        }
        assert_eq!(entrance.phase, Phase::Over);
        // It is short.
        assert!((90..130).contains(&pictures), "{pictures}");
        let last = at(EMPTY + DOT + at(0.0).duration() + REST - 0.01);
        for x in [368.0, 544.0, 896.0] {
            let person = Rectangle::new(Point::new(x, 250.0), Size::new(170.0, 98.0));
            let shift = last.find(person, Way::Stands).map(|place| place.shift.y);
            assert!(shift.is_none_or(|shift| shift < 3.0), "{shift:?}");
        }
    }
}
