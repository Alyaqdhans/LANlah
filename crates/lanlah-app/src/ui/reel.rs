//! A film, and the line that is its time.
//!
//! Like everything that was sent, a film stands on a line. What was seen of it is solid, and what is
//! here already is a little stronger than the rest. A ball stands where the film is: as long as it
//! rests, there is room for a sign in it, and while it plays, it gets small and rolls along.
//!
//! Time goes from left to right, no matter how somebody writes.

use std::cell::RefCell;
use std::iter;
use std::sync::Arc;

use iced::advanced::layout::{Layout, Limits, Node};
use iced::advanced::text::{self, Renderer as _, Text};
use iced::advanced::widget::{Operation, Tree, Widget, tree};
use iced::advanced::{Clipboard, Renderer as _, Shell, mouse, renderer};
use iced::keyboard::key::Named;
use iced::keyboard::{self, Key};
use iced::{
    Color, Event, Length, Pixels, Point, Rectangle, Size, Theme, Vector, alignment, window,
};
use lanlah_engine::pictures::Picture;
use lanlah_engine::{FilmPreview, FilmState, Planes, Screening};

use super::film;
use super::hint::{Paint, Place};
use super::i18n::{self, Phrase};
use super::motion::{GLIDE, PRESS, Pace, Spring, keep_swinging};
use super::press::{self, Look};
use super::steer::{self, Kind};
use super::theme::{SANS, mix, size};
use super::wire::{Path, Pen, THIN, WIDTH};
use super::{Element, Ui};
use crate::render::Renderer;

/// Radius of the ball while it rolls, and with a sign in it.
const BEAD: f32 = 6.5;
const BALL: f32 = 20.0;
/// Room below the picture that belongs to the line.
const UNDER: f32 = 9.0;
/// How far from the line it can still be pressed.
const NEAR: f32 = 9.0;
/// The shortest line that is long enough to find a place in a film.
pub(crate) const SHORTEST: f32 = 260.0;
/// The longest side of a small picture, and the room around it.
const TILE: f32 = 144.0;
const EDGE: f32 = 4.0;
/// Room for the time below it, and the least width for that.
const FOOT: f32 = 21.0;
const NARROWEST: f32 = 46.0;
/// How far an arrow goes, in microseconds.
pub(super) const STEP: i64 = 5_000_000;
/// How long a film may look for its next picture before that can be seen, in milliseconds. Nobody
/// needs to hear about everything.
const PATIENCE: u128 = 400;

/// Something that the user does with a film.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum Touch {
    /// Opens it, from a time on in microseconds.
    Open(i64),
    /// Goes on, or stands still.
    Toggle,
    /// Lets it fill the screen, or puts it back.
    Fill,
    /// Turns its sound off, or on again.
    Silence,
    /// Asks for everything that can be done with it, at a place.
    Menu(Point),
}

/// A film on its line, or only the line.
pub(crate) struct Reel<'a, Message> {
    key: u64,
    /// How large the picture is, unless there is only the line.
    picture: Option<Size>,
    blur: Option<Arc<Picture>>,
    preview: Option<Arc<FilmPreview>>,
    screening: Option<Arc<Screening>>,
    /// How long it is, in microseconds, as its sender says.
    length: i64,
    /// How much of it is here as a file, from 0 to 1.
    here: f32,
    /// Where somebody goes on with it, in microseconds.
    start: i64,
    /// Whether something else is in front of it.
    is_covered: bool,
    /// What stands there instead of the picture, because that is seen somewhere else.
    apart: Option<&'static str>,
    on_touch: Box<dyn Fn(Touch) -> Message + 'a>,
    /// What it is called if somebody looks for it.
    name: &'static str,
    colors: Colors,
    /// The colours of what floats above the line.
    paint: Paint,
}

struct Colors {
    line: Color,
    on_line: Color,
    faint: Color,
    /// What is here but was not seen yet.
    ready: Color,
    muted: Color,
    ground: Color,
}

impl<'a, Message> Reel<'a, Message> {
    /// Only the line of a film, as wide as there is room.
    pub(crate) fn line(ui: &Ui, key: u64, on_touch: impl Fn(Touch) -> Message + 'a) -> Self {
        let colors = &ui.colors;
        Self {
            key,
            picture: None,
            blur: None,
            preview: None,
            screening: None,
            length: 0,
            here: 0.0,
            start: 0,
            is_covered: false,
            apart: None,
            on_touch: Box::new(on_touch),
            name: ui.say(Phrase::PlayFilm),
            colors: Colors {
                line: colors.line,
                on_line: colors.on_line,
                faint: colors.faint,
                ready: mix(colors.faint, colors.ink, 0.35),
                muted: colors.muted,
                ground: colors.hover,
            },
            paint: Paint::of(colors),
        }
    }

    /// Puts the film onto it, in this size if there is enough room.
    pub(crate) fn picture(mut self, size: Size, blur: Option<Arc<Picture>>) -> Self {
        self.picture = Some(size);
        self.blur = blur;
        self
    }

    /// Shows what it looks like before it is open.
    pub(crate) fn preview(mut self, preview: Option<Arc<FilmPreview>>) -> Self {
        self.preview = preview;
        self
    }

    /// Shows the film itself.
    pub(crate) fn screening(mut self, screening: Option<Arc<Screening>>) -> Self {
        self.screening = screening;
        self
    }

    /// Says how long it is, in milliseconds, and how much of it is here, from 0 to 1.
    pub(crate) const fn about(mut self, length: u64, here: f32) -> Self {
        self.length = length.cast_signed().saturating_mul(1000);
        self.here = here;
        self
    }

    /// Says where somebody goes on with it, in microseconds.
    pub(crate) const fn from(mut self, start: i64) -> Self {
        self.start = start;
        self
    }

    /// Nobody looks at it if something else is in front.
    pub(crate) const fn covered(mut self, is_covered: bool) -> Self {
        self.is_covered = is_covered;
        self
    }

    /// Says that the picture is seen somewhere else. The line still belongs to it.
    pub(crate) const fn apart(mut self, words: Option<&'static str>) -> Self {
        self.apart = words;
        self
    }

    /// How long it is, as far as that is known.
    fn length(&self, film: Option<&FilmState>) -> i64 {
        let contents = film.and_then(|film| film.contents.as_ref());
        let known = contents.and_then(|contents| contents.duration);
        known.unwrap_or(self.length).max(1)
    }

    /// Where the picture is.
    fn stage(&self, bounds: Rectangle) -> Option<Rectangle> {
        let size = self.picture?;
        let height = (bounds.height - UNDER).max(1.0);
        let width = (size.width * height / size.height.max(1.0)).min(bounds.width);
        Some(Rectangle::new(bounds.position(), Size::new(width, height)))
    }

    /// Where the line is.
    fn line_at(bounds: Rectangle, is_alone: bool) -> f32 {
        if is_alone {
            bounds.y + bounds.height - NEAR
        } else {
            bounds.y + bounds.height - UNDER + WIDTH / 2.0
        }
    }

    /// Where the line can be pressed.
    fn around_line(&self, bounds: Rectangle) -> Rectangle {
        let y = Self::line_at(bounds, self.picture.is_none());
        let corner = Point::new(bounds.x, y - NEAR);
        Rectangle::new(corner, Size::new(bounds.width, 2.0 * NEAR))
    }

    /// The place of a share of the film on the line, and the other way round.
    fn along(bounds: Rectangle, share: f32) -> f32 {
        bounds.x + BEAD + (bounds.width - 2.0 * BEAD) * share.clamp(0.0, 1.0)
    }

    fn share_at(bounds: Rectangle, x: f32) -> f32 {
        ((x - bounds.x - BEAD) / (bounds.width - 2.0 * BEAD).max(1.0)).clamp(0.0, 1.0)
    }

    /// The middle of the ball and its radius. A large one stands on the line, and a small one sits
    /// on it like a bead. It never reaches beyond the ends of the line.
    fn ball(bounds: Rectangle, y: f32, share: f32, grown: f32) -> (Point, f32) {
        let radius = BEAD + (BALL - BEAD) * grown;
        let x = Self::along(bounds, share);
        let x = x.clamp(
            bounds.x + radius,
            (bounds.x + bounds.width - radius).max(bounds.x + radius),
        );
        (Point::new(x, y - (radius - BEAD)), radius)
    }
}

/// What the pointer is on.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
enum Target {
    #[default]
    Nothing,
    Picture,
    Ball,
    /// This share of the line.
    Line(f32),
}

struct State {
    target: Target,
    /// The share of the line where the ball is held.
    held: Option<f32>,
    /// From 0 for a bead to 1 for a ball with a sign.
    grown: Spring,
    /// How much of the line is solid.
    done: Spring,
    /// How much there is to see of what floats above the line.
    plate: Spring,
    /// Where that was last, as a share of the line.
    above: f32,
    /// How much of the picture has taken the place of its colours.
    shown: Option<Spring>,
    /// Since when it is waiting for what comes next.
    waits: Option<iced::time::Instant>,
    last_click: Option<mouse::Click>,
    pace: Pace,
    /// The small picture that was cut out last.
    tile: RefCell<Option<(usize, Arc<Planes>)>>,
}

impl State {
    fn is_moving(&self) -> bool {
        let springs = [
            Some(self.grown),
            Some(self.done),
            Some(self.plate),
            self.shown,
        ];
        springs
            .into_iter()
            .flatten()
            .any(|spring| spring.is_moving())
    }

    /// A small picture from about this time.
    fn tile(&self, preview: &FilmPreview, millis: u32) -> Option<Arc<Planes>> {
        let number = preview.closest(millis)?;
        let mut tile = self.tile.borrow_mut();
        if tile.as_ref().is_none_or(|(known, _)| *known != number) {
            *tile = Some((number, preview.tile(number)?));
        }
        tile.as_ref().map(|(_, planes)| Arc::clone(planes))
    }
}

impl<Message> Reel<'_, Message> {
    /// What is at a place.
    fn target(
        &self,
        state: &State,
        bounds: Rectangle,
        at: Point,
        film: Option<&FilmState>,
    ) -> Target {
        let y = Self::line_at(bounds, self.picture.is_none());
        let share = self.place(state, film);
        let (middle, radius) = Self::ball(bounds, y, share, state.grown.value());
        if radius > BEAD * 2.0 && middle.distance(at) <= radius + 2.0 {
            return Target::Ball;
        }
        if self.around_line(bounds).contains(at) {
            return Target::Line(Self::share_at(bounds, at.x));
        }
        let stage = self.stage(bounds);
        if stage.is_some_and(|stage| stage.contains(at)) {
            Target::Picture
        } else {
            Target::Nothing
        }
    }

    /// Where the film is, as a share of it.
    fn place(&self, state: &State, film: Option<&FilmState>) -> f32 {
        state.held.unwrap_or_else(|| {
            let time = film.map_or(self.start, |film| film.time);
            (time as f64 / self.length(film) as f64) as f32
        })
    }

    /// Whether the line says what was seen. Before that, it is a file like any other, and the line
    /// says how much of it is here.
    const fn has_begun(&self, film: Option<&FilmState>) -> bool {
        film.is_some() || self.start > 0
    }

    /// Goes on with everything that moves.
    fn follow(&self, state: &mut State, film: Option<&FilmState>, now: iced::time::Instant) {
        let is_playing = film.is_some_and(|film| film.is_playing);
        let is_near = matches!(state.target, Target::Picture | Target::Ball);
        // While it plays, there is only a sign if somebody may want to press it.
        let has_sign = self.picture.is_some() && state.held.is_none() && (!is_playing || is_near);
        state.grown.aim(if has_sign { 1.0 } else { 0.0 });
        let place = self.place(state, film);
        let done = if self.has_begun(film) {
            place
        } else {
            self.here
        };
        if film.is_some() && (state.done.value() - done).abs() < 0.02 || state.held.is_some() {
            // So small a step is the film itself.
            state.done.jump(done);
        } else {
            state.done.aim(done);
        }
        let above = state.held.or(match state.target {
            Target::Line(share) => Some(share),
            _ => None,
        });
        state.above = above.unwrap_or(state.above);
        state.plate.aim(if above.is_some() { 1.0 } else { 0.0 });
        let is_waiting = film.is_some_and(|film| film.is_waiting && film.trouble.is_none());
        state.waits = is_waiting.then(|| state.waits.unwrap_or(now));
        if let Some(shown) = &mut state.shown {
            shown.aim(1.0);
        }
        if state.is_moving() {
            let seconds = state.pace.tick(now);
            let springs = [&mut state.grown, &mut state.done, &mut state.plate];
            for spring in springs.into_iter().chain(&mut state.shown) {
                spring.step(seconds);
            }
        } else {
            state.pace.rest();
        }
    }

    /// The user looks for a place.
    fn seek(&self, film: &FilmState, share: f32) {
        if let Some(screening) = &self.screening {
            screening.seek((f64::from(share) * self.length(Some(film)) as f64) as i64);
        }
    }

    /// Something was pressed.
    fn press(
        &self,
        state: &mut State,
        button: mouse::Button,
        at: Point,
        target: Target,
        film: Option<&FilmState>,
        shell: &mut Shell<'_, Message>,
    ) {
        if button == mouse::Button::Right {
            shell.publish((self.on_touch)(Touch::Menu(at)));
            return shell.capture_event();
        }
        if button != mouse::Button::Left {
            return;
        }
        shell.capture_event();
        if let Target::Line(share) = target {
            state.held = Some(share);
            state.target = target;
            if let Some(film) = film {
                self.seek(film, share);
            }
            return shell.request_redraw();
        }
        let click = mouse::Click::new(at, button, state.last_click);
        state.last_click = Some(click);
        let is_double = click.kind() == mouse::click::Kind::Double;
        let touch = match film {
            // The first press has changed something, and this changes it back.
            Some(_) if is_double && target == Target::Picture => {
                shell.publish((self.on_touch)(Touch::Toggle));
                Touch::Fill
            }
            Some(_) => Touch::Toggle,
            None => Touch::Open(self.start),
        };
        shell.publish((self.on_touch)(touch));
    }

    /// What is seen where the picture is.
    fn sheet(&self, state: &State, film: Option<&FilmState>) -> Option<film::Sheet> {
        let preview = self.preview.as_ref();
        let small = |share: f32| {
            let time = (f64::from(share) * self.length(film) as f64) as i64;
            let tile = state.tile(preview?, (time / 1000) as u32);
            Some((time, film::Sheet::from(tile?)))
        };
        let own = self
            .screening
            .as_ref()
            .and_then(|screening| screening.picture());
        if let Some(share) = state.held {
            // Until the film is there, a small picture says what is waiting.
            let small = small(share);
            let is_close =
                |time: i64| film.is_some_and(|film| (film.seen - time).abs() < 1_500_000);
            return match (own, small) {
                (Some(own), Some((time, _))) if is_close(time) => Some(own.into()),
                (_, Some((_, tile))) => Some(tile),
                (own, None) => own.map(Into::into),
            };
        }
        let poster = || Some(Arc::clone(preview?.poster.as_ref()?).into());
        own.map(Into::into).or_else(poster)
    }

    fn draw_picture(
        &self,
        state: &State,
        renderer: &mut Renderer,
        stage: Rectangle,
        film: Option<&FilmState>,
    ) {
        if let Some(words) = self.apart {
            let quad = renderer::Quad {
                bounds: stage,
                ..renderer::Quad::default()
            };
            renderer.fill_quad(quad, self.colors.ground);
            let (words, color) = (words.to_owned(), self.colors.muted);
            return write(renderer, words, stage.width, stage.center(), color, stage);
        }
        let sheet = self.sheet(state, film);
        let shown = match (&sheet, state.shown) {
            (Some(_), Some(shown)) => shown.value(),
            (Some(_), None) => 1.0,
            (None, _) => 0.0,
        };
        if let Some(sheet) = sheet {
            // What it looks like comes in other sizes than the film itself, so it has other
            // textures.
            let key = match &sheet {
                film::Sheet::Canvas(_) => self.key,
                film::Sheet::Planes(_) => !self.key,
            };
            film::project(renderer, stage, key, sheet);
        }
        if shown >= 1.0 {
            return;
        }
        if let Some(blur) = &self.blur {
            let look = Look {
                opacity: 1.0 - shown,
                ..Look::WHOLE
            };
            press::put(renderer, stage, blur, None, look);
        } else if shown <= 0.0 {
            let quad = renderer::Quad {
                bounds: stage,
                ..renderer::Quad::default()
            };
            renderer.fill_quad(quad, self.colors.ground);
        }
    }

    fn draw_line(&self, state: &State, pen: &mut Pen, bounds: Rectangle, film: Option<&FilmState>) {
        let colors = &self.colors;
        let y = Self::line_at(bounds, self.picture.is_none());
        let mut line = |from: f32, to: f32, width: f32, color: Color| {
            if to - from > width {
                let ends = [from + width / 2.0, to - width / 2.0].map(|x| Point::new(x, y));
                pen.line(&Path::through(&ends, 0.0), width, color);
            }
        };
        let at = |share: f32| Self::along(bounds, share);
        let (start, end) = (bounds.x, bounds.x + bounds.width);
        line(start, end, THIN, colors.faint);
        let rows = match &self.screening {
            Some(screening) => screening.here(),
            None if self.has_begun(film) => iter::once(0.0..self.here).collect(),
            None => Vec::new(),
        };
        for row in rows {
            let from = if row.start <= 0.0 {
                start
            } else {
                at(row.start)
            };
            let to = if row.end >= 1.0 { end } else { at(row.end) };
            line(from, to, THIN + 0.5, colors.ready);
        }
        let done = state.done.value();
        if done > 0.0 {
            let to = if done >= 0.999 { end } else { at(done) };
            line(start, to, WIDTH, colors.line);
        }
    }

    /// The ball, with a sign if it is large enough.
    fn draw_ball(
        &self,
        state: &State,
        pen: &mut Pen,
        bounds: Rectangle,
        film: Option<&FilmState>,
        now: iced::time::Instant,
    ) {
        let colors = &self.colors;
        let y = Self::line_at(bounds, self.picture.is_none());
        let grown = state.grown.value();
        let (middle, radius) = Self::ball(bounds, y, self.place(state, film), grown);
        if film.is_none() && self.picture.is_none() {
            return;
        }
        // While it has nothing to show, it breathes.
        let waited = state
            .waits
            .map(|since| now.saturating_duration_since(since));
        let swell = waited
            .filter(|waited| waited.as_millis() > PATIENCE)
            .map_or(0.0, |waited| {
                let phase = (waited.as_secs_f32() - 0.4) * std::f32::consts::TAU / 1.1;
                (1.0 - phase.cos()) * 0.5
            });
        if swell > 0.0 {
            let around = colors.line.scale_alpha(0.28);
            pen.ring(middle, radius, radius + 6.0 * swell, around);
        }
        pen.dot(middle, radius, colors.line);
        // The sign only appears once there is room for it.
        let share = ((grown - 0.55) / 0.45).clamp(0.0, 1.0);
        if share <= 0.0 {
            return;
        }
        let color = colors.on_line.scale_alpha(share);
        let scale = radius / BALL;
        let place = |x: f32, y: f32| Point::new(middle.x + x * scale, middle.y + y * scale);
        if film.is_some_and(|film| film.is_playing) {
            for x in [-4.0, 4.0] {
                let bar = Path::through(&[place(x, -5.0), place(x, 5.0)], 0.0);
                pen.line(&bar, 3.6 * scale, color);
            }
            return;
        }
        // It looks as if it was in the middle a little further to the right.
        let (top, bottom, tip) = (place(-4.5, -7.5), place(-4.5, 7.5), place(8.0, 0.0));
        let half = |from: Point, to: Point| {
            let steps = 8;
            (0..=steps)
                .map(|step| from + (to - from) * (step as f32 / steps as f32))
                .collect::<Vec<_>>()
        };
        pen.haze(&half(top, tip), &half(bottom, tip), color);
        let edge = Path::through(&[top, tip, bottom, top, tip], 0.0);
        pen.line(&edge, 1.6 * scale, color);
    }

    /// What floats above the line: a small picture of that place, and its time.
    fn draw_plate(
        &self,
        state: &State,
        renderer: &mut Renderer,
        bounds: Rectangle,
        film: Option<&FilmState>,
        viewport: &Rectangle,
    ) {
        let grown = state.plate.value();
        if grown < 0.01 {
            return;
        }
        let share = state.above;
        let time = (f64::from(share) * self.length(film) as f64) as i64;
        // Whoever holds the ball sees all of it in the large picture.
        let is_known = state.held.is_none() || self.picture.is_none() || self.apart.is_some();
        let preview = self.preview.as_ref().filter(|_| is_known);
        let tile = preview.and_then(|preview| state.tile(preview, (time / 1000) as u32));
        let size = tile.as_ref().map_or(Size::new(NARROWEST, 0.0), |tile| {
            let size = tile.size();
            let (width, height) = (size.width as f32, size.height as f32);
            let scale = TILE / width.max(height);
            Size::new((width * scale).max(NARROWEST), height * scale)
        });
        let all = Size::new(size.width + 2.0 * EDGE, size.height + EDGE + FOOT);
        let y = Self::line_at(bounds, self.picture.is_none()) - WIDTH / 2.0;
        let at = Point::new(Self::along(bounds, share), y);
        let place = Place::above(at, all, bounds);
        let Some((clip, seen)) = place.draw(renderer, &self.paint, grown, *viewport) else {
            return;
        };
        let body = place.body;
        renderer.with_layer(clip, |renderer| {
            if let Some(tile) = tile {
                let corner = body.position() + Vector::new(EDGE, EDGE);
                film::project(renderer, Rectangle::new(corner, size), !self.key ^ 1, tile);
            }
            let at = Point::new(body.center_x(), body.y + body.height - FOOT / 2.0);
            let time = i18n::duration(time.max(0).cast_unsigned() / 1_000_000);
            let ink = self.paint.ink.scale_alpha(seen);
            write(renderer, time, all.width, at, ink, clip);
        });
    }
}

/// Writes a few words around a place.
pub(super) fn write(
    renderer: &mut Renderer,
    words: String,
    width: f32,
    at: Point,
    color: Color,
    clip: Rectangle,
) {
    let text = Text {
        content: words,
        bounds: Size::new(width, FOOT),
        size: Pixels(size::SMALL),
        line_height: text::LineHeight::default(),
        font: SANS,
        align_x: text::Alignment::Center,
        align_y: alignment::Vertical::Center,
        shaping: text::Shaping::Advanced,
        wrapping: text::Wrapping::None,
    };
    renderer.fill_text(text, at, color, clip);
}

impl<Message> Widget<Message, Theme, Renderer> for Reel<'_, Message> {
    fn tag(&self) -> tree::Tag {
        tree::Tag::of::<State>()
    }

    fn state(&self) -> tree::State {
        let is_open = self.screening.is_some();
        tree::State::new(State {
            target: Target::Nothing,
            held: None,
            grown: Spring::at(
                if is_open || self.picture.is_none() {
                    0.0
                } else {
                    1.0
                },
                GLIDE,
            ),
            done: Spring::at(if is_open { 0.0 } else { self.here }, GLIDE),
            plate: Spring::at(0.0, PRESS),
            above: 0.0,
            shown: None,
            waits: None,
            last_click: None,
            pace: Pace::default(),
            tile: RefCell::new(None),
        })
    }

    fn size(&self) -> Size<Length> {
        let width = if self.picture.is_some() {
            Length::Shrink
        } else {
            Length::Fill
        };
        Size::new(width, Length::Shrink)
    }

    fn layout(&mut self, _tree: &mut Tree, _renderer: &Renderer, limits: &Limits) -> Node {
        let room = limits.max();
        let Some(size) = self.picture else {
            return Node::new(Size::new(room.width, 2.0 * NEAR));
        };
        let scale = (room.width / size.width).min(1.0);
        let width = (size.width * scale).max(SHORTEST.min(room.width));
        Node::new(Size::new(width, (size.height * scale).max(1.0) + UNDER))
    }

    fn operate(
        &mut self,
        _tree: &mut Tree,
        layout: Layout<'_>,
        _renderer: &Renderer,
        operation: &mut dyn Operation,
    ) {
        let bounds = layout.bounds();
        if let Some(stage) = self.stage(bounds) {
            operation.text(None, stage, self.name);
            steer::stop(operation, stage, Kind::Press);
        }
        steer::stop(operation, self.around_line(bounds), Kind::Slide);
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
        viewport: &Rectangle,
    ) {
        let state = tree.state.downcast_mut::<State>();
        let bounds = layout.bounds();
        let film = self.screening.as_ref().map(|screening| screening.state());
        let film = film.as_ref();
        match event {
            Event::Mouse(mouse::Event::CursorMoved { .. }) => {
                if let Some(held) = &mut state.held {
                    let Some(at) = cursor.land().position() else {
                        return;
                    };
                    let share = Self::share_at(bounds, at.x);
                    if (*held - share).abs() * bounds.width >= 0.5 {
                        *held = share;
                        if let Some(film) = film {
                            self.seek(film, share);
                        }
                        shell.request_redraw();
                    }
                    shell.capture_event();
                    return;
                }
                let at = cursor.position().filter(|at| viewport.contains(*at));
                let target = at.map_or(Target::Nothing, |at| self.target(state, bounds, at, film));
                if state.target != target {
                    state.target = target;
                    shell.request_redraw();
                }
            }
            Event::Mouse(mouse::Event::CursorLeft) => {
                state.target = Target::Nothing;
                shell.request_redraw();
            }
            Event::Keyboard(keyboard::Event::KeyPressed {
                key: Key::Named(key @ (Named::ArrowLeft | Named::ArrowRight)),
                ..
            }) if steer::leads() && cursor.is_over(self.around_line(bounds)) => {
                if let Some((screening, film)) = self.screening.as_ref().zip(film) {
                    let is_back = *key == Named::ArrowLeft;
                    screening.go((film.time + if is_back { -STEP } else { STEP }).max(0));
                }
                shell.capture_event();
                shell.request_redraw();
            }
            Event::Mouse(mouse::Event::ButtonPressed(button)) => {
                let at = cursor.position().filter(|at| viewport.contains(*at));
                let target = at.map(|at| (at, self.target(state, bounds, at, film)));
                if let Some((at, target)) = target.filter(|(_, target)| *target != Target::Nothing)
                {
                    self.press(state, *button, at, target, film, shell);
                }
            }
            Event::Mouse(mouse::Event::ButtonReleased(mouse::Button::Left)) => {
                let Some(share) = state.held.take() else {
                    return;
                };
                shell.capture_event();
                let time = (f64::from(share) * self.length(film) as f64) as i64;
                if let Some(screening) = &self.screening {
                    screening.go(time);
                } else {
                    shell.publish((self.on_touch)(Touch::Open(time)));
                }
                shell.request_redraw();
            }
            Event::Window(window::Event::RedrawRequested(now)) => {
                if self.picture.is_some() {
                    let has_sheet = self.sheet(state, film).is_some();
                    // What was there before is simply there. Anything else takes the place of its
                    // colours.
                    let start = if has_sheet { 1.0 } else { 0.0 };
                    if state.shown.is_none() {
                        state.shown = Some(Spring::at(start, GLIDE));
                    } else if !has_sheet && let Some(shown) = &mut state.shown {
                        shown.jump(0.0);
                    }
                }
                self.follow(state, film, *now);
                if state.is_moving() {
                    shell.request_redraw();
                } else if state.waits.is_some() && bounds.intersects(viewport) {
                    keep_swinging(shell, *now);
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
        viewport: &Rectangle,
        _renderer: &Renderer,
    ) -> mouse::Interaction {
        let state = tree.state.downcast_ref::<State>();
        if state.held.is_some() {
            return mouse::Interaction::ResizingHorizontally;
        }
        let film = self.screening.as_ref().map(|screening| screening.state());
        let at = cursor.position().filter(|at| viewport.contains(*at));
        let target = at.map(|at| self.target(state, layout.bounds(), at, film.as_ref()));
        match target {
            Some(Target::Picture | Target::Ball | Target::Line(_)) => mouse::Interaction::Pointer,
            _ => mouse::Interaction::None,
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
        // What floats above the line can be larger than the picture.
        let around = bounds.expand(TILE);
        if !around.intersects(viewport) {
            return;
        }
        let film = self.screening.as_ref().map(|screening| screening.state());
        let film = film.as_ref();
        if let Some(stage) = self.stage(bounds).filter(|_| !self.is_covered) {
            self.draw_picture(state, renderer, stage, film);
        }
        let now = iced::time::Instant::now();
        renderer.with_layer(*viewport, |renderer| {
            let mut pen = Pen::new();
            self.draw_line(state, &mut pen, bounds, film);
            self.draw_ball(state, &mut pen, bounds, film, now);
            pen.finish(renderer, *viewport);
        });
        if state.plate.value() >= 0.01 {
            renderer.with_layer(*viewport, |renderer| {
                self.draw_plate(state, renderer, bounds, film, viewport);
            });
        }
    }
}

impl<'a, Message: 'a> From<Reel<'a, Message>> for Element<'a, Message> {
    fn from(reel: Reel<'a, Message>) -> Self {
        Self::new(reel)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    type Own = Reel<'static, ()>;

    const BOUNDS: Rectangle = Rectangle {
        x: 100.0,
        y: 50.0,
        width: 413.0,
        height: 200.0,
    };

    #[test]
    fn every_place_on_the_line_is_a_time_and_back() {
        for share in [0.0, 0.25, 0.5, 1.0] {
            let x = Own::along(BOUNDS, share);
            assert!((Own::share_at(BOUNDS, x) - share).abs() < 1e-4);
        }
        assert!(Own::share_at(BOUNDS, 0.0) <= 0.0);
        assert!(Own::share_at(BOUNDS, 9_000.0) >= 1.0);
    }

    #[test]
    fn the_ball_stands_on_the_line_and_never_falls_off() {
        let y = Own::line_at(BOUNDS, false);
        for share in [0.0, 0.01, 0.6, 1.0] {
            for grown in [0.0, 0.4, 1.0] {
                let (middle, radius) = Own::ball(BOUNDS, y, share, grown);
                assert!(middle.x - radius >= BOUNDS.x - 0.01);
                assert!(middle.x + radius <= BOUNDS.x + BOUNDS.width + 0.01);
                // Its lowest point is always the same.
                assert!((middle.y + radius - (y + BEAD)).abs() < 1e-3);
            }
        }
    }
}
