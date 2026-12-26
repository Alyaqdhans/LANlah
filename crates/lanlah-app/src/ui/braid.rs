//! The end of a chain as a thread that is woven between people.
//!
//! Everybody has a row, and what they have written is a knot in it. The thread leads from
//! each knot to the newest ones by others that it names. Where two people have written at the
//! same time it splits, and it comes together again as soon as somebody has seen both.

use iced::advanced::layout::{self, Layout};
use iced::advanced::widget::{Tree, Widget, tree};
use iced::advanced::{Clipboard, Shell, mouse, renderer};
use iced::{Color, Event, Length, Point, Rectangle, Size, Theme, window};

use super::motion::{Pace, Spring};
use super::wire::{Path, Pen, THIN};
use super::{Element, Ui};
use crate::render::Renderer;

/// Height of a row.
pub(crate) const ROW: f32 = 26.0;
/// Radius of a knot.
const KNOT: f32 = 4.0;
/// How close two knots can be to each other.
const CLOSE: f32 = 13.0;
/// How far they are apart at most.
const FAR: f32 = 26.0;
/// Units between two points of a bend.
const SPACING: f32 = 2.5;
/// How long the thread takes to be woven, in seconds.
const WEAVE: f32 = 0.7;

/// Something that somebody has written.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Knot {
    /// Whose row it is in.
    pub(crate) row: usize,
    /// The positions of those that it names.
    pub(crate) names: Vec<usize>,
}

/// How many of the newest knots fit, and how far they are apart.
fn spread(width: f32, count: usize) -> (usize, f32) {
    let room = (width - 2.0 * KNOT).max(0.0);
    let fitting = ((room / CLOSE) as usize + 1).min(count);
    let apart = room / fitting.saturating_sub(1).max(1) as f32;
    (fitting, apart.min(FAR))
}

/// The end of a chain, oldest knot first.
pub(crate) struct Braid {
    knots: Vec<Knot>,
    rows: usize,
    rtl: bool,
    line: Color,
    ink: Color,
    faint: Color,
    sheet: Color,
}

impl Braid {
    /// Has `rows` rows, on a background of the colour `sheet`.
    pub(crate) const fn new(ui: &Ui, knots: Vec<Knot>, rows: usize, sheet: Color) -> Self {
        Self {
            knots,
            rows,
            rtl: ui.rtl(),
            line: ui.colors.line,
            ink: ui.colors.ink,
            faint: ui.colors.faint,
            sheet,
        }
    }

    fn weave(&self, bounds: Rectangle, woven: f32) -> Pen {
        let (shown, apart) = spread(bounds.width, self.knots.len());
        let first = self.knots.len() - shown;
        // The newest one is always at the end.
        let place = |x: f32, row: usize| {
            let x = if self.rtl { x } else { bounds.width - x };
            Point::new(bounds.x + x, bounds.y + (row as f32 + 0.5) * ROW)
        };
        let at = |index: usize| KNOT + (self.knots.len() - 1 - index) as f32 * apart;
        // It appears from the oldest knot on.
        let front = first as f32 + woven * shown as f32;
        let mut pen = Pen::new();
        for row in 0..self.rows {
            let ends = [place(0.0, row), place(bounds.width, row)];
            pen.strip(&Path::through(&ends, 0.0), 1.0, self.faint);
        }
        let shown = || self.knots.iter().enumerate().skip(first);
        for (index, knot) in shown().take_while(|(index, _)| *index as f32 <= front) {
            for name in knot.names.iter().filter(|name| **name >= first) {
                let (from, to) = (at(*name), at(index));
                let (up, down) = (self.knots[*name].row, knot.row);
                let rise = up.abs_diff(down) as f32 * ROW;
                let steps = ((from - to).max(rise) / SPACING).ceil().max(1.0) as usize;
                let points: Vec<Point> = (0..=steps)
                    .map(|step| {
                        let share = step as f32 / steps as f32;
                        let bend = share * share * (3.0 - 2.0 * share);
                        let (a, b) = (place(from, up), place(to, down));
                        Point::new(a.x + (b.x - a.x) * share, a.y + (b.y - a.y) * bend)
                    })
                    .collect();
                // In the own row there is a line already, which only becomes stronger.
                pen.strip(&Path::through(&points, 0.0), THIN, self.line);
            }
        }
        for (index, knot) in shown().take_while(|(index, _)| *index as f32 <= front) {
            let middle = place(at(index), knot.row);
            pen.dot(middle, KNOT + 1.5, self.sheet);
            pen.dot(middle, KNOT, self.ink);
        }
        pen
    }
}

struct State {
    woven: Spring,
    pace: Pace,
}

impl<Message> Widget<Message, Theme, Renderer> for Braid {
    fn tag(&self) -> tree::Tag {
        tree::Tag::of::<State>()
    }

    fn state(&self) -> tree::State {
        let mut woven = Spring::at(0.0, WEAVE);
        woven.aim(1.0);
        tree::State::new(State {
            woven,
            pace: Pace::default(),
        })
    }

    fn size(&self) -> Size<Length> {
        let height = self.rows as f32 * ROW;
        Size::new(Length::Fill, Length::Fixed(height))
    }

    fn layout(&mut self, _: &mut Tree, _: &Renderer, limits: &layout::Limits) -> layout::Node {
        layout::atomic(limits, Length::Fill, self.rows as f32 * ROW)
    }

    fn update(
        &mut self,
        tree: &mut Tree,
        event: &Event,
        _layout: Layout<'_>,
        _cursor: mouse::Cursor,
        _renderer: &Renderer,
        _clipboard: &mut dyn Clipboard,
        shell: &mut Shell<'_, Message>,
        _viewport: &Rectangle,
    ) {
        if let Event::Window(window::Event::RedrawRequested(now)) = event {
            let state = tree.state.downcast_mut::<State>();
            if state.woven.is_moving() {
                state.woven.step(state.pace.tick(*now));
                shell.request_redraw();
            } else {
                state.pace.rest();
            }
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
        if let Some(clip) = bounds.expand(KNOT).intersection(viewport)
            && !self.knots.is_empty()
        {
            let woven = tree.state.downcast_ref::<State>().woven.value();
            self.weave(bounds, woven).finish(renderer, clip);
        }
    }
}

impl<'a, Message: 'a> From<Braid> for Element<'a, Message> {
    fn from(braid: Braid) -> Self {
        Self::new(braid)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn knots_stay_apart_and_within_their_rows() {
        for width in [40.0, 200.0, 428.0] {
            for count in [1, 2, 9, 36] {
                let (shown, apart) = spread(width, count);
                assert!(shown >= 1 && shown <= count);
                assert!(shown == 1 || apart >= CLOSE - 0.01, "{width} {count}");
                assert!(apart * (shown - 1) as f32 <= width, "{width} {count}");
            }
        }
    }
}
