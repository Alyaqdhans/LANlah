//! A whole film as small pictures on a line, and the part of it that somebody wants to have.
//!
//! The line rises at both ends of the part, and whatever is outside of it fades. Both ends can be
//! moved. The beginning only goes where the film can begin, because nothing is encoded again, and
//! the large picture always shows what the part begins or ends with.
//!
//! In a long film, everything is too close together to be exact. So whoever holds an end still gets
//! closer to it, until they let go. The wheel does the same.

use std::cell::RefCell;
use std::sync::Arc;
use std::time::Duration;

use iced::advanced::layout::{Layout, Limits, Node};
use iced::advanced::widget::{Operation, Tree, Widget, tree};
use iced::advanced::{Clipboard, Renderer as _, Shell, mouse, renderer};
use iced::keyboard::key::Named;
use iced::keyboard::{self, Key};
use iced::time::Instant;
use iced::{Event, Length, Point, Rectangle, Size, Theme, window};
use lanlah_engine::{FilmKey, FilmPreview, FilmState, Planes, Screening};

use super::film;
use super::hint::{Paint, Place};
use super::i18n;
use super::motion::{GLIDE, PRESS, Pace, Spring};
use super::reel;
use super::steer::{self, Kind};
use super::theme::Colors;
use super::wire::{Path, Pen, THIN, WIDTH};
use super::{Element, Ui};
use crate::render::Renderer;

/// Height of the small pictures, and the room above and below them.
const HIGH: f32 = 54.0;
const ABOVE: f32 = 16.0;
const BELOW: f32 = 14.0;
/// Room at both sides, so that the ends can go all the way.
const SIDE: f32 = 12.0;
/// Radius of what can be held, and how close to an end the pointer has to be.
const BALL: f32 = 6.5;
const NEAR: f32 = 13.0;
const BEND: f32 = 9.0;
/// The shortest part, in microseconds.
pub(crate) const SHORTEST: i64 = 400_000;
/// How far an arrow moves the end, in microseconds.
const NUDGE: i64 = 200_000;
/// So long an end has to be held still until everything around it comes closer.
const STILL: Duration = Duration::from_millis(420);
/// How many times closer that is, and how little of the film can be seen at least, in microseconds.
const CLOSER: f32 = 6.0;
const CLOSEST: f32 = 12_000_000.0;
/// Marks for the places where the film can begin need so much room.
const APART: f32 = 9.0;

/// What is held.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Hold {
    Begin,
    End,
    /// A place in between, just to look at it.
    Look,
}

/// A film, and a part of it.
pub(crate) struct Shears<'a, Message> {
    key: u64,
    screening: Option<Arc<Screening>>,
    preview: Option<Arc<FilmPreview>>,
    /// How long the film is, in microseconds.
    length: i64,
    /// From when to when the part goes.
    part: (i64, i64),
    on_mark: Box<dyn Fn(i64, i64) -> Message + 'a>,
    colors: Colors,
}

impl<'a, Message> Shears<'a, Message> {
    pub(crate) fn new(
        ui: &Ui,
        key: u64,
        length: i64,
        part: (i64, i64),
        on_mark: impl Fn(i64, i64) -> Message + 'a,
    ) -> Self {
        Self {
            key,
            screening: None,
            preview: None,
            length: length.max(1),
            part,
            on_mark: Box::new(on_mark),
            colors: ui.colors,
        }
    }

    /// The film itself, as soon as it is open.
    pub(crate) fn screening(mut self, screening: Option<Arc<Screening>>) -> Self {
        self.screening = screening;
        self
    }

    /// What it looks like.
    pub(crate) fn preview(mut self, preview: Option<Arc<FilmPreview>>) -> Self {
        self.preview = preview;
        self
    }
}

/// The stretch of the film that can be seen.
#[derive(Clone, Copy, Debug, PartialEq)]
struct View {
    from: f64,
    /// Microseconds for a unit of the width.
    pace: f64,
    /// Where it begins on the screen.
    left: f32,
}

impl View {
    /// So many times closer than usual, so that a time is at its place, if the edges allow that.
    fn new(strip: Rectangle, length: i64, closer: f32, (time, x): (f64, f32)) -> Self {
        let span = length as f64 / f64::from(closer.max(1.0));
        let pace = span / f64::from(strip.width.max(1.0));
        let from = time - f64::from(x - strip.x) * pace;
        Self {
            from: from.clamp(0.0, (length as f64 - span).max(0.0)),
            pace,
            left: strip.x,
        }
    }

    fn x(&self, time: i64) -> f32 {
        self.left + ((time as f64 - self.from) / self.pace) as f32
    }

    fn time(&self, x: f32) -> i64 {
        (self.from + f64::from(x - self.left) * self.pace) as i64
    }
}

/// A small picture on the line, with its number.
type Slot = Option<(usize, Arc<Planes>)>;

struct State {
    held: Option<Hold>,
    over: Option<Hold>,
    /// Where the pointer has held still, and since when.
    rests: Option<(f32, Instant)>,
    /// The place where the film can begin that was chosen last.
    begin: Option<i64>,
    /// The beginning is only known for sure once its picture is seen.
    settles: bool,
    /// How close everything is, as a logarithm, and how close it was before something was held.
    close: Spring,
    usual: f32,
    /// What does not move while it comes closer: a time and its place.
    fixed: (f64, f32),
    /// How large both ends are.
    grown: [Spring; 2],
    plate: Spring,
    pace: Pace,
    tiles: RefCell<Vec<Slot>>,
}

impl State {
    fn springs(&mut self) -> [&mut Spring; 4] {
        let [begin, end] = &mut self.grown;
        [&mut self.close, begin, end, &mut self.plate]
    }
}

/// The one of these places that is closest to a time.
fn closest(keys: &[FilmKey], time: i64) -> Option<i64> {
    let next = keys.partition_point(|key| key.time <= time);
    let before = next.checked_sub(1).map(|place| keys[place].time);
    let after = keys.get(next).map(|key| key.time);
    match (before, after) {
        (Some(before), Some(after)) => Some(if after - time < time - before {
            after
        } else {
            before
        }),
        (before, after) => before.or(after),
    }
}

/// A time to the tenth of a second.
pub(crate) fn exactly(time: i64) -> String {
    let tenths = time.max(0).cast_unsigned() / 100_000;
    let whole = i18n::duration(tenths / 10);
    let mark = '\u{2069}';
    let text = whole.trim_end_matches(mark);
    format!("{text}.{}{mark}", tenths % 10)
}

impl<Message> Shears<'_, Message> {
    /// Where the small pictures are.
    fn strip(bounds: Rectangle) -> Rectangle {
        let corner = Point::new(bounds.x + SIDE, bounds.y + ABOVE);
        Rectangle::new(
            corner,
            Size::new((bounds.width - 2.0 * SIDE).max(1.0), HIGH),
        )
    }

    fn view(&self, state: &State, strip: Rectangle) -> View {
        View::new(strip, self.length, state.close.value().exp(), state.fixed)
    }

    /// The most that it can come closer, as a logarithm.
    fn most(&self) -> f32 {
        (self.length as f32 / CLOSEST).max(1.0).ln()
    }

    /// What is at a place.
    fn target(&self, view: View, strip: Rectangle, at: Point) -> Option<Hold> {
        let reach = strip.expand(ABOVE);
        if !reach.contains(at) {
            return None;
        }
        let far = |time| (view.x(time) - at.x).abs();
        let (begin, end) = (far(self.part.0), far(self.part.1));
        if begin.min(end) > NEAR {
            return strip.contains(at).then_some(Hold::Look);
        }
        // If they are in the same place, the one that has somewhere to go is better.
        let is_end = if (begin - end).abs() < 1.0 {
            at.x >= view.x(self.part.1)
        } else {
            end < begin
        };
        Some(if is_end { Hold::End } else { Hold::Begin })
    }

    /// The beginning goes to a place where the film can begin.
    fn begin_at(&self, state: &mut State, time: i64, shell: &mut Shell<'_, Message>) {
        let Some(screening) = &self.screening else {
            return;
        };
        let end = self.part.1;
        let keys = screening.keys();
        let keys = &keys[..keys.partition_point(|key| key.time <= end - SHORTEST)];
        let time = time.clamp(0, (end - SHORTEST).max(0));
        let time = closest(keys, time).unwrap_or(time);
        if state.begin != Some(time) {
            state.begin = Some(time);
            state.settles = true;
            screening.seek(time);
            shell.publish((self.on_mark)(time, end));
        }
    }

    fn end_at(&self, time: i64, shell: &mut Shell<'_, Message>) {
        let begin = self.part.0;
        let time = time.clamp((begin + SHORTEST).min(self.length), self.length);
        if time != self.part.1
            && let Some(screening) = &self.screening
        {
            screening.seek(time);
            shell.publish((self.on_mark)(begin, time));
        }
    }

    /// Something that is held goes to another place.
    fn drag(&self, state: &mut State, hold: Hold, time: i64, shell: &mut Shell<'_, Message>) {
        match hold {
            Hold::Begin => self.begin_at(state, time, shell),
            Hold::End => self.end_at(time, shell),
            Hold::Look => {
                if let Some(screening) = &self.screening {
                    screening.seek(time.clamp(self.part.0, self.part.1));
                }
            }
        }
    }

    /// Nothing is held any more.
    fn let_go(&self, hold: Hold, time: i64) {
        let Some(screening) = &self.screening else {
            return;
        };
        match hold {
            // It goes on by itself once its picture is there.
            Hold::Begin => {}
            // This is the last picture that belongs to the part.
            Hold::End => screening.go((self.part.1 - 50_000).max(self.part.0)),
            Hold::Look => screening.go(time.clamp(self.part.0, self.part.1)),
        }
    }

    /// Looks at what the film has become in the meantime.
    fn follow_film(&self, state: &mut State, film: &FilmState, shell: &mut Shell<'_, Message>) {
        let Some(screening) = &self.screening else {
            return;
        };
        let (begin, end) = self.part;
        if state.settles && film.is_shown {
            // Some files say that it can begin a little earlier than it does.
            if film.is_sought && film.seen != begin && film.seen < end - SHORTEST / 2 {
                shell.publish((self.on_mark)(film.seen, end));
            }
            if state.held != Some(Hold::Begin) {
                state.settles = false;
                screening.go(film.seen);
            }
        }
        if state.held.is_none() && film.is_playing && film.time >= end {
            screening.play(false);
            screening.go(begin);
        }
    }

    /// Everything that moves by itself.
    fn move_on(&self, state: &mut State, strip: Rectangle, now: Instant) {
        if let (Some(hold), Some((x, since))) = (state.held, state.rests)
            && hold != Hold::Look
            && now.duration_since(since) >= STILL
        {
            let view = self.view(state, strip);
            state.fixed = (view.time(x) as f64, x);
            let close = (state.close.target() + CLOSER.ln()).min(self.most());
            state.close.aim(close);
            state.rests = None;
        }
        let is =
            |hold| state.held == Some(hold) || state.held.is_none() && state.over == Some(hold);
        let sizes = [is(Hold::Begin), is(Hold::End)];
        for (spring, is_large) in state.grown.iter_mut().zip(sizes) {
            spring.aim(if is_large { 1.0 } else { 0.0 });
        }
        let has_plate = sizes.contains(&true) || state.held.is_some();
        state.plate.aim(if has_plate { 1.0 } else { 0.0 });
        if state.springs().iter().any(|spring| spring.is_moving()) {
            let seconds = state.pace.tick(now);
            for spring in state.springs() {
                spring.step(seconds);
            }
        } else {
            state.pace.rest();
        }
    }

    // --- Drawing ------------------------------------------------------------------------------

    fn draw_strip(&self, state: &State, renderer: &mut Renderer, strip: Rectangle, view: View) {
        let quad = |bounds| renderer::Quad {
            bounds,
            ..renderer::Quad::default()
        };
        let Some(preview) = &self.preview else {
            return renderer.fill_quad(quad(strip), self.colors.hover);
        };
        let size = preview.tile(0).map_or(Size::new(16.0, 9.0), |tile| {
            let size = tile.size();
            Size::new(size.width as f32, size.height as f32)
        });
        let width = (HIGH * size.width / size.height).clamp(HIGH / 2.0, HIGH * 3.0);
        let count = (strip.width / width).ceil() as usize;
        let mut tiles = state.tiles.borrow_mut();
        tiles.resize(count, None);
        renderer.with_layer(strip, |renderer| {
            for (place, slot) in tiles.iter_mut().enumerate() {
                let left = strip.x + place as f32 * width;
                let time = view.time(left + width / 2.0).clamp(0, self.length);
                let Some(number) = preview.closest((time / 1000) as u32) else {
                    continue;
                };
                if slot.as_ref().is_none_or(|(known, _)| *known != number) {
                    *slot = preview.tile(number).map(|tile| (number, tile));
                }
                if let Some((_, tile)) = slot {
                    let bounds = Rectangle::new(Point::new(left, strip.y), Size::new(width, HIGH));
                    let key = self.key.wrapping_add(1 + place as u64);
                    film::project(renderer, bounds, key, Arc::clone(tile));
                }
            }
        });
        let fog = self.colors.sheet.scale_alpha(0.76);
        let (begin, end) = (view.x(self.part.0), view.x(self.part.1));
        renderer.with_layer(strip, |renderer| {
            let right = strip.x + strip.width;
            for (from, to) in [(strip.x, begin.min(right)), (end.max(strip.x), right)] {
                if to > from {
                    let corner = Point::new(from, strip.y);
                    renderer.fill_quad(
                        quad(Rectangle::new(corner, Size::new(to - from, HIGH))),
                        fog,
                    );
                }
            }
        });
    }

    /// The line, which rises around the part.
    fn draw_line(&self, state: &State, pen: &mut Pen, strip: Rectangle, view: View) {
        let colors = &self.colors;
        let y = strip.y + HIGH + WIDTH;
        let flat =
            |from: f32, to: f32| Path::through(&[Point::new(from, y), Point::new(to, y)], 0.0);
        pen.line(&flat(strip.x, strip.x + strip.width), THIN, colors.faint);
        if state.grown[0].value() > 0.01
            && let Some(screening) = &self.screening
        {
            let color = colors.muted.scale_alpha(state.grown[0].value());
            let keys = screening.keys();
            let edges = [strip.x, strip.x + strip.width].map(|x| view.time(x));
            let [first, last] = edges.map(|edge| keys.partition_point(|key| key.time < edge));
            let seen = &keys[first..last];
            // If it can begin nearly everywhere, nobody has to be told.
            let is_dense = seen.len() as f32 * APART > strip.width;
            for key in seen.iter().filter(|_| !is_dense) {
                let x = view.x(key.time);
                let mark = [Point::new(x, y + 4.0), Point::new(x, y + 8.0)];
                pen.line(&Path::through(&mark, 0.0), 1.2, color);
            }
        }
        let top = strip.y - ABOVE + BALL + 2.0;
        let (begin, end) = self.edges(strip, view);
        let way = [
            Point::new(begin, top),
            Point::new(begin, y),
            Point::new(end, y),
            Point::new(end, top),
        ];
        pen.line(&Path::through(&way, BEND), WIDTH, colors.line);
        for (x, grown) in [begin, end].into_iter().zip(state.grown) {
            pen.dot(Point::new(x, top), BALL + 2.0 * grown.value(), colors.line);
        }
        // Where the film is at the moment.
        if state.held.is_none_or(|held| held == Hold::Look)
            && let Some(screening) = &self.screening
        {
            let x = view
                .x(screening.state().time)
                .clamp(strip.x, strip.x + strip.width);
            let way = [Point::new(x, strip.y), Point::new(x, strip.y + HIGH)];
            pen.line(&Path::through(&way, 0.0), THIN + 1.0, colors.sheet);
            pen.line(&Path::through(&way, 0.0), THIN, colors.ink);
        }
    }

    /// Where the line rises: just outside of the part, so that nothing of that is hidden.
    fn edges(&self, strip: Rectangle, view: View) -> (f32, f32) {
        let within = |x: f32| x.clamp(strip.x - WIDTH, strip.x + strip.width + WIDTH);
        let begin = within(view.x(self.part.0) - WIDTH / 2.0);
        let end = within(view.x(self.part.1) + WIDTH / 2.0);
        (begin, end.max(begin + WIDTH))
    }

    /// The time of whatever is held or can be.
    fn draw_plate(
        &self,
        state: &State,
        renderer: &mut Renderer,
        bounds: Rectangle,
        view: View,
        viewport: Rectangle,
    ) {
        let strip = Self::strip(bounds);
        let share = state.plate.value();
        let (begin, end) = self.edges(strip, view);
        let hold = state.held.or(state.over);
        let (time, x) = match hold {
            Some(Hold::Begin) => (self.part.0, begin),
            Some(Hold::End) => (self.part.1, end),
            _ => {
                let time = self.screening.as_ref().map_or(0, |film| film.state().time);
                (time, view.x(time))
            }
        };
        let size = Size::new(66.0, 26.0);
        let at = Point::new(x, strip.y - ABOVE - 2.0);
        let paint = Paint::of(&self.colors);
        let place = Place::above(at, size, bounds);
        if let Some((clip, seen)) = place.draw(renderer, &paint, share, viewport) {
            let ink = paint.ink.scale_alpha(seen);
            renderer.with_layer(clip, |renderer| {
                let middle = place.body.center();
                reel::write(renderer, exactly(time), size.width, middle, ink, clip);
            });
        }
    }
}

impl<Message> Widget<Message, Theme, Renderer> for Shears<'_, Message> {
    fn tag(&self) -> tree::Tag {
        tree::Tag::of::<State>()
    }

    fn state(&self) -> tree::State {
        tree::State::new(State {
            held: None,
            over: None,
            rests: None,
            begin: None,
            settles: false,
            close: Spring::at(0.0, GLIDE),
            usual: 0.0,
            fixed: (0.0, 0.0),
            grown: [Spring::at(0.0, PRESS); 2],
            plate: Spring::at(0.0, PRESS),
            pace: Pace::resting(),
            tiles: RefCell::default(),
        })
    }

    fn size(&self) -> Size<Length> {
        Size::new(Length::Fill, Length::Shrink)
    }

    fn layout(&mut self, _tree: &mut Tree, _renderer: &Renderer, limits: &Limits) -> Node {
        Node::new(Size::new(limits.max().width, ABOVE + HIGH + BELOW))
    }

    fn operate(
        &mut self,
        tree: &mut Tree,
        layout: Layout<'_>,
        _renderer: &Renderer,
        operation: &mut dyn Operation,
    ) {
        let strip = Self::strip(layout.bounds());
        let view = self.view(tree.state.downcast_ref(), strip);
        let (begin, end) = self.edges(strip, view);
        for x in [begin, end] {
            let corner = Point::new(x - NEAR, strip.y - ABOVE);
            let size = Size::new(2.0 * NEAR, HIGH + ABOVE);
            steer::stop(operation, Rectangle::new(corner, size), Kind::Slide);
        }
    }

    fn update(
        &mut self,
        tree: &mut Tree,
        event: &Event,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        _renderer: &Renderer,
        _clipboard: &mut dyn Clipboard,
        shell: &mut Shell<'_, Message>,
        _viewport: &Rectangle,
    ) {
        let state = tree.state.downcast_mut::<State>();
        let strip = Self::strip(layout.bounds());
        let view = self.view(state, strip);
        match event {
            Event::Mouse(mouse::Event::CursorMoved { .. }) => {
                let Some(at) = cursor.land().position() else {
                    return;
                };
                if let Some(hold) = state.held {
                    if state.rests.is_none_or(|(x, _)| (x - at.x).abs() > 2.0) {
                        state.rests = Some((at.x, Instant::now()));
                    }
                    self.drag(state, hold, view.time(at.x), shell);
                    shell.capture_event();
                    return shell.request_redraw();
                }
                let over = cursor
                    .position()
                    .and_then(|at| self.target(view, strip, at));
                if state.over != over {
                    state.over = over;
                    shell.request_redraw();
                }
            }
            Event::Mouse(mouse::Event::ButtonPressed(mouse::Button::Left)) => {
                let at = cursor.position();
                let hold = at.and_then(|at| self.target(view, strip, at));
                let (Some(at), Some(hold)) = (at, hold) else {
                    return;
                };
                state.held = Some(hold);
                state.usual = state.close.target();
                state.rests = Some((at.x, Instant::now()));
                state.begin = None;
                if hold == Hold::Look {
                    self.drag(state, hold, view.time(at.x), shell);
                }
                shell.capture_event();
                shell.request_redraw();
            }
            Event::Mouse(mouse::Event::ButtonReleased(mouse::Button::Left)) => {
                let Some(hold) = state.held.take() else {
                    return;
                };
                let time = cursor.land().position().map_or(0, |at| view.time(at.x));
                self.let_go(hold, time);
                state.rests = None;
                if state.close.target() > state.usual {
                    let own = if hold == Hold::End {
                        self.part.1
                    } else {
                        self.part.0
                    };
                    state.fixed = (own as f64, view.x(own));
                    state.close.aim(state.usual);
                }
                shell.capture_event();
                shell.request_redraw();
            }
            Event::Mouse(mouse::Event::WheelScrolled { delta }) => {
                let Some(at) = cursor
                    .position()
                    .filter(|at| strip.expand(ABOVE).contains(*at))
                else {
                    return;
                };
                let lines = match delta {
                    mouse::ScrollDelta::Lines { y, .. } => *y,
                    mouse::ScrollDelta::Pixels { y, .. } => y / 60.0,
                };
                state.fixed = (view.time(at.x) as f64, at.x);
                let close = state.close.target() + lines.clamp(-4.0, 4.0) * 0.3;
                state.close.aim(close.clamp(0.0, self.most()));
                shell.capture_event();
                shell.request_redraw();
            }
            Event::Keyboard(keyboard::Event::KeyPressed {
                key: Key::Named(key @ (Named::ArrowLeft | Named::ArrowRight)),
                ..
            }) if steer::leads() => {
                let at = cursor.position();
                let hold = at.and_then(|at| self.target(view, strip, at));
                self.step(state, hold, *key == Named::ArrowLeft, shell);
            }
            Event::Window(window::Event::RedrawRequested(now)) => {
                if let Some(screening) = &self.screening {
                    self.follow_film(state, &screening.state(), shell);
                }
                self.move_on(state, strip, *now);
                let waits = state.held.is_some() && state.rests.is_some();
                if waits || state.springs().iter().any(|spring| spring.is_moving()) {
                    shell.request_redraw();
                }
            }
            _ => {}
        }
    }

    fn mouse_interaction(
        &self,
        tree: &Tree,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        _viewport: &Rectangle,
        _renderer: &Renderer,
    ) -> mouse::Interaction {
        let state = tree.state.downcast_ref::<State>();
        let strip = Self::strip(layout.bounds());
        let at = cursor.position();
        let over = at.and_then(|at| self.target(self.view(state, strip), strip, at));
        match state.held.or(over) {
            Some(Hold::Begin | Hold::End) => mouse::Interaction::ResizingHorizontally,
            Some(Hold::Look) => mouse::Interaction::Pointer,
            None => mouse::Interaction::None,
        }
    }

    fn draw(
        &self,
        tree: &Tree,
        renderer: &mut Renderer,
        _theme: &Theme,
        _style: &renderer::Style,
        layout: Layout<'_>,
        _cursor: mouse::Cursor,
        viewport: &Rectangle,
    ) {
        let state = tree.state.downcast_ref::<State>();
        let bounds = layout.bounds();
        let strip = Self::strip(bounds);
        let view = self.view(state, strip);
        self.draw_strip(state, renderer, strip, view);
        renderer.with_layer(*viewport, |renderer| {
            let mut pen = Pen::new();
            self.draw_line(state, &mut pen, strip, view);
            pen.finish(renderer, *viewport);
        });
        if state.plate.value() >= 0.01 {
            self.draw_plate(state, renderer, bounds, view, *viewport);
        }
    }
}

impl<Message> Shears<'_, Message> {
    /// An arrow key moves one of the ends a little.
    fn step(
        &self,
        state: &mut State,
        hold: Option<Hold>,
        is_back: bool,
        shell: &mut Shell<'_, Message>,
    ) {
        match hold {
            Some(Hold::Begin) => {
                if let Some(time) = self.neighbour(is_back) {
                    self.begin_at(state, time, shell);
                }
            }
            Some(Hold::End) => {
                let by = if is_back { -NUDGE } else { NUDGE };
                self.end_at(self.part.1 + by, shell);
            }
            _ => return,
        }
        shell.capture_event();
        shell.request_redraw();
    }

    /// The place before or after the beginning where the film can begin as well.
    fn neighbour(&self, is_before: bool) -> Option<i64> {
        let keys = self.screening.as_ref()?.keys();
        let begin = self.part.0;
        // It may begin a few pictures after the place that it says.
        let here = keys
            .partition_point(|key| key.time <= begin)
            .checked_sub(1)?;
        let place = if is_before {
            here.checked_sub(1)?
        } else {
            here + 1
        };
        keys.get(place).map(|key| key.time)
    }
}

impl<'a, Message: 'a> From<Shears<'a, Message>> for Element<'a, Message> {
    fn from(shears: Shears<'a, Message>) -> Self {
        Self::new(shears)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const STRIP: Rectangle = Rectangle {
        x: 20.0,
        y: 0.0,
        width: 1000.0,
        height: HIGH,
    };

    #[test]
    fn what_is_looked_at_stays_where_it_is() {
        let length = 7_200_000_000;
        let whole = View::new(STRIP, length, 1.0, (0.0, 20.0));
        assert_eq!((whole.time(20.0), whole.time(1020.0)), (0, length));
        for x in [20.0, 300.0, 1020.0] {
            let time = whole.time(x);
            for closer in [1.5, 6.0, 100.0] {
                let near = View::new(STRIP, length, closer, (time as f64, x));
                assert!((near.x(time) - x).abs() < 0.01, "{x} at {closer}");
                assert!(near.time(20.0) >= 0 && near.time(1020.0) <= length + 1);
            }
        }
        // At the edges, it can only come as close as there is something to see.
        let edge = View::new(STRIP, length, 10.0, (0.0, 520.0));
        assert_eq!(edge.time(20.0), 0);
    }

    #[test]
    fn a_part_begins_where_the_film_can() {
        let keys = [0, 2_000, 5_000].map(|time| FilmKey { time, offset: 0 });
        let to = |time| closest(&keys, time);
        assert_eq!(
            [-5, 900, 1_100, 3_400, 9_000].map(to),
            [0, 0, 2_000, 2_000, 5_000].map(Some)
        );
        assert_eq!(closest(&[], 7), None);
    }

    #[test]
    fn times_are_exact_enough() {
        let bare = |time| exactly(time).replace(['\u{2066}', '\u{2068}', '\u{2069}'], "");
        assert_eq!(bare(62_340_000), "1:02.3");
        assert_eq!(bare(-5), "0:00.0");
        assert_eq!(bare(3_600_000_000), "1:00:00.0");
    }
}
