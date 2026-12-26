//! The line as a curve: how long packets took lately.
//!
//! The higher it runs, the longer they took. A quiet line is a quiet connection. The haze
//! above it reaches up to the slowest packet, and where something got lost, a mark stands
//! below it.

use std::sync::Arc;

use iced::advanced::layout::{self, Layout};
use iced::advanced::widget::{Tree, Widget, tree};
use iced::advanced::{Clipboard, Shell, mouse, renderer};
use iced::{Color, Event, Length, Point, Rectangle, Size, Theme, window};
use lanlah_engine::{Past, Record, Second};

use super::motion::{GLIDE, Pace, Spring, keep_creeping};
use super::wire::{Path, Pen};
use super::{Element, Ui};
use crate::render::Renderer;

/// What the upper edge can stand for, in milliseconds.
const TOPS: [f32; 10] = [
    10.0, 20.0, 50.0, 100.0, 200.0, 500.0, 1000.0, 2000.0, 5000.0, 10_000.0,
];
/// Seconds without any packet that do not cut the line. While nothing is sent, there is one
/// every other second.
const PATIENCE: f32 = 4.5;
/// Room between the newest value and the edge.
const REST: f32 = 3.0;
/// Units between two points of a curve.
const SPACING: f32 = 3.0;
/// Share of lost bytes above which there is a mark, and the one at which it is as high as
/// it gets.
const LOSS: (f64, f64) = (0.002, 0.2);

/// What the upper edge should stand for, in milliseconds, so that the last `span` seconds fit
/// below it.
pub(crate) fn top(past: &Past, span: usize) -> f32 {
    let recent = &past.seconds[past.seconds.len().saturating_sub(span)..];
    let highest = recent.iter().filter_map(Second::round_trip).max();
    let highest = highest.unwrap_or_default().as_secs_f32() * 1000.0;
    let fits = |top: &&f32| **top >= 1.2 * highest;
    *TOPS.iter().find(fits).unwrap_or(&TOPS[TOPS.len() - 1])
}

/// A second of the curve.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Mark {
    /// Seconds ago.
    age: f32,
    /// Milliseconds there and back.
    trip: f32,
    /// The same for the slowest packet.
    worst: f32,
}

/// The seconds in which something was measured, as rows without a gap.
fn rows(past: &Past, span: f32) -> Vec<Vec<Mark>> {
    let mut rows: Vec<Vec<Mark>> = Vec::new();
    for (index, second) in past.seconds.iter().rev().enumerate() {
        // The newest value stays at the edge while its second goes by.
        let age = if index == 0 {
            0.0
        } else {
            past.passed + index as f32 - 0.5
        };
        let is_outside = rows
            .last()
            .and_then(|row| row.last())
            .is_some_and(|mark| mark.age > span);
        if is_outside {
            break;
        }
        let Some(trip) = second.round_trip() else {
            continue;
        };
        let mark = Mark {
            age,
            trip: trip.as_secs_f32() * 1000.0,
            worst: second.worst().max(trip).as_secs_f32() * 1000.0,
        };
        match rows.last_mut() {
            Some(row) if row.last().is_some_and(|m| age - m.age < PATIENCE) => row.push(mark),
            _ => rows.push(vec![mark]),
        }
    }
    rows
}

/// Leads softly from one value to the next, without going any higher or lower.
fn between(from: f32, to: f32, share: f32) -> f32 {
    from + (to - from) * share * share * (3.0 - 2.0 * share)
}

/// How long packets took lately, as a curve.
pub(crate) struct Trace {
    record: Arc<Record>,
    /// Seconds from one side to the other.
    span: usize,
    /// Milliseconds at the upper edge.
    top: f32,
    height: f32,
    width: Length,
    thickness: f32,
    is_live: bool,
    rtl: bool,
    color: Color,
    bad: Color,
}

impl Trace {
    /// Shows the last `span` seconds. The upper edge stands for `top` milliseconds.
    pub(crate) fn new(ui: &Ui, record: &Arc<Record>, span: usize, top: f32) -> Self {
        Self {
            record: Arc::clone(record),
            span,
            top,
            height: 24.0,
            width: Length::Fill,
            thickness: 2.0,
            is_live: false,
            rtl: ui.rtl(),
            color: ui.colors.line,
            bad: ui.colors.bad,
        }
    }

    pub(crate) const fn height(mut self, height: f32) -> Self {
        self.height = height;
        self
    }

    pub(crate) fn width(mut self, width: impl Into<Length>) -> Self {
        self.width = width.into();
        self
    }

    pub(crate) const fn thickness(mut self, thickness: f32) -> Self {
        self.thickness = thickness;
        self
    }

    /// Keeps moving instead of waiting for the next time that everything is drawn.
    pub(crate) const fn live(mut self) -> Self {
        self.is_live = true;
        self
    }

    fn trace(&self, past: &Past, top: f32, bounds: Rectangle) -> Pen {
        let span = self.span as f32;
        let scale = (bounds.width - REST) / span;
        let base = bounds.y + bounds.height - self.thickness;
        let reach = bounds.height - 2.0 * self.thickness;
        let place = |age: f32, value: f32| {
            let x = REST + age * scale;
            let x = if self.rtl { x } else { bounds.width - x };
            Point::new(bounds.x + x, base - (value / top).min(1.0) * reach)
        };
        let mut pen = Pen::new();
        for (index, second) in past.seconds.iter().rev().take(self.span + 1).enumerate() {
            let loss = second.loss();
            if loss > LOSS.0 {
                let share = (loss / LOSS.1).min(1.0) as f32;
                let foot = place((past.passed + index as f32 - 0.5).max(0.0), 0.0);
                let foot = Point::new(foot.x, bounds.y + bounds.height);
                let head = Point::new(foot.x, foot.y - 4.0 - share * 0.4 * bounds.height);
                let mark = Path::through(&[foot, head], 0.0);
                pen.strip(&mark, self.thickness, self.bad);
            }
        }
        for row in rows(past, span) {
            let (mut usual, mut worst) = (Vec::new(), Vec::new());
            for pair in row.windows(2) {
                let (from, to) = (pair[0], pair[1]);
                let steps = ((to.age - from.age) * scale / SPACING).ceil().max(1.0) as usize;
                for step in 0..steps {
                    let share = step as f32 / steps as f32;
                    let age = from.age + (to.age - from.age) * share;
                    usual.push(place(age, between(from.trip, to.trip, share)));
                    worst.push(place(age, between(from.worst, to.worst, share)));
                }
            }
            if let Some(last) = row.last() {
                usual.push(place(last.age, last.trip));
                worst.push(place(last.age, last.worst));
            }
            pen.haze(&worst, &usual, self.color.scale_alpha(0.16));
            pen.line(&Path::through(&usual, 0.0), self.thickness, self.color);
        }
        pen
    }
}

struct State {
    top: Spring,
    pace: Pace,
}

impl<Message> Widget<Message, Theme, Renderer> for Trace {
    fn tag(&self) -> tree::Tag {
        tree::Tag::of::<State>()
    }

    fn state(&self) -> tree::State {
        tree::State::new(State {
            top: Spring::at(self.top, GLIDE),
            pace: Pace::default(),
        })
    }

    fn size(&self) -> Size<Length> {
        Size::new(self.width, Length::Fixed(self.height))
    }

    fn layout(&mut self, _: &mut Tree, _: &Renderer, limits: &layout::Limits) -> layout::Node {
        layout::atomic(limits, self.width, self.height)
    }

    fn update(
        &mut self,
        tree: &mut Tree,
        event: &Event,
        layout: Layout<'_>,
        _cursor: mouse::Cursor,
        _renderer: &Renderer,
        _clipboard: &mut dyn Clipboard,
        shell: &mut Shell<'_, Message>,
        viewport: &Rectangle,
    ) {
        let Event::Window(window::Event::RedrawRequested(now)) = event else {
            return;
        };
        let state = tree.state.downcast_mut::<State>();
        if !state.top.aims_at(self.top) {
            state.top.aim(self.top);
        }
        state.top.step(state.pace.tick(*now));
        if state.top.is_moving() {
            shell.request_redraw();
        } else if self.is_live && layout.bounds().intersects(viewport) {
            keep_creeping(shell, *now);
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
        let bounds = layout.bounds();
        if let Some(clip) = bounds.intersection(viewport) {
            let top = tree.state.downcast_ref::<State>().top.value();
            let pen = self.trace(&self.record.read(), top, bounds);
            pen.finish(renderer, clip);
        }
    }
}

impl<'a, Message: 'a> From<Trace> for Element<'a, Message> {
    fn from(trace: Trace) -> Self {
        Self::new(trace)
    }
}
