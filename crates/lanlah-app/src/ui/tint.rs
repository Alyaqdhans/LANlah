//! A letter that takes on another colour.
//!
//! A gust blows it across: every part of the letter has its own moment, so the front is ragged,
//! and fine threads of the line fly past. When it is over, the colour fades.

use std::f32::consts::PI;

use iced::advanced::layout::{Layout, Limits, Node};
use iced::advanced::widget::{Operation, Tree, Widget, tree};
use iced::advanced::{Clipboard, Renderer as _, Shell, mouse, overlay, renderer};
use iced::{Color, Event, Length, Point, Rectangle, Size, Theme, Vector, window};

use super::Element;
use super::motion::{self, Pace, gently};
use super::theme::mix;
use super::wire::{Path, Pen};
use crate::render::Renderer;

/// How long a gust takes, and how long the colour takes to fade.
const GUST: f32 = 1.25;
const FADE: f32 = 0.45;
/// The parts of a letter that a gust reaches one after the other, from top to bottom.
const PARTS: usize = 18;
/// How much of its time the last part waits.
const LATEST: f32 = 0.42;
/// The threads that fly past.
const THREADS: usize = 7;

/// Something whose text has another colour as long as `is_on` holds. In the end, it has the one of
/// what is around it, so that it can answer the pointer.
pub(crate) struct Tint<'a, Message> {
    content: Element<'a, Message>,
    /// The colour from before, and the other one.
    colors: [Color; 2],
    is_on: bool,
    rtl: bool,
}

impl<'a, Message> Tint<'a, Message> {
    pub(crate) fn new(
        content: impl Into<Element<'a, Message>>,
        colors: [Color; 2],
        is_on: bool,
        rtl: bool,
    ) -> Self {
        Self {
            content: content.into(),
            colors,
            is_on,
            rtl,
        }
    }

    const fn goal(&self) -> f32 {
        if self.is_on { 1.0 } else { 0.0 }
    }
}

struct State {
    /// How far the gust is, or how much of the colour is left.
    level: f32,
    pace: Pace,
}

impl<Message> Widget<Message, Theme, Renderer> for Tint<'_, Message> {
    fn tag(&self) -> tree::Tag {
        tree::Tag::of::<State>()
    }

    fn state(&self) -> tree::State {
        // Whoever comes later finds it the way it is.
        tree::State::new(State {
            level: self.goal(),
            pace: Pace::default(),
        })
    }

    fn children(&self) -> Vec<Tree> {
        vec![Tree::new(&self.content)]
    }

    fn diff(&self, tree: &mut Tree) {
        tree.diff_children(&[&self.content]);
    }

    fn size(&self) -> Size<Length> {
        self.content.as_widget().size()
    }

    fn layout(&mut self, tree: &mut Tree, renderer: &Renderer, limits: &Limits) -> Node {
        let content = self.content.as_widget_mut();
        content.layout(&mut tree.children[0], renderer, limits)
    }

    fn operate(
        &mut self,
        tree: &mut Tree,
        layout: Layout<'_>,
        renderer: &Renderer,
        operation: &mut dyn Operation,
    ) {
        let content = self.content.as_widget_mut();
        content.operate(&mut tree.children[0], layout, renderer, operation);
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
        if let Event::Window(window::Event::RedrawRequested(now)) = event {
            let state = tree.state.downcast_mut::<State>();
            let goal = self.goal();
            if !motion::is_allowed() {
                state.level = goal;
            }
            if (state.level - goal).abs() > f32::EPSILON {
                let seconds = state.pace.tick(*now);
                state.level = if self.is_on {
                    (state.level + seconds / GUST).min(1.0)
                } else {
                    (state.level - seconds / FADE).max(0.0)
                };
                shell.request_redraw();
            } else {
                state.pace.rest();
            }
        }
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
        let content = self.content.as_widget();
        content.mouse_interaction(&tree.children[0], layout, cursor, viewport, renderer)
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
        let level = tree.state.downcast_ref::<State>().level;
        let draw = |renderer: &mut Renderer, text_color: Color| {
            let content = self.content.as_widget();
            content.draw(
                &tree.children[0],
                renderer,
                theme,
                &renderer::Style { text_color },
                layout,
                cursor,
                viewport,
            );
        };
        let [plain, tinted] = self.colors;
        if !self.is_on || level >= 1.0 {
            let left = if self.is_on { 0.0 } else { gently(level) };
            draw(renderer, mix(style.text_color, tinted, left));
            return;
        }
        let place = layout.bounds();
        for part in 0..PARTS {
            let [before, behind] = split(place, part, level, self.rtl);
            for (area, color) in [(before, plain), (behind, style.text_color)] {
                if let Some(area) = area.intersection(viewport).filter(|area| area.width > 0.0) {
                    renderer.with_layer(area, |renderer| draw(renderer, color));
                }
            }
        }
        renderer.with_layer(*viewport, |renderer| {
            let mut pen = Pen::new();
            for thread in 0..THREADS {
                blow(&mut pen, place, thread, level, self.rtl, tinted);
            }
            pen.finish(renderer, *viewport);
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
        let content = self.content.as_widget_mut();
        content.overlay(
            &mut tree.children[0],
            layout,
            renderer,
            viewport,
            translation,
        )
    }
}

/// Something between 0 and 1 that looks like chance, and is always the same for the same number.
fn whim(number: usize) -> f32 {
    ((number as f32 * 12.989 + 4.1).sin() * 43_758.547).rem_euclid(1.0)
}

/// Splits one part of a letter where the gust is: what it has not reached yet, and what it has.
fn split(place: Rectangle, part: usize, level: f32, rtl: bool) -> [Rectangle; 2] {
    // Whole pixels, so that nothing is missing in between.
    let edge = |part: usize| (place.y + place.height * part as f32 / PARTS as f32).round();
    let (top, bottom) = (edge(part), edge(part + 1));
    // Neighbours are close to each other, but nobody is where the next one is.
    let wave = (part as f32 / PARTS as f32 * 2.0 * PI + 0.6)
        .sin()
        .midpoint(1.0);
    let wait = LATEST * (0.6 * wave + 0.4 * whim(part));
    let share = gently((level * (1.0 + LATEST) - wait).clamp(0.0, 1.0));
    // Letters may reach over the sides of their place.
    let (left, width) = (place.x - place.width * 0.2, place.width * 1.4);
    let reached = (width * share).round();
    let height = bottom - top;
    let from = |x: f32, width: f32| Rectangle::new(Point::new(x, top), Size::new(width, height));
    if rtl {
        let front = left + width - reached;
        [from(left, front - left), from(front, reached)]
    } else {
        [from(left + reached, width - reached), from(left, reached)]
    }
}

/// Draws one of the threads that fly past.
fn blow(pen: &mut Pen, place: Rectangle, thread: usize, level: f32, rtl: bool, color: Color) {
    let [height, start, length, bend] = [1, 2, 3, 4].map(|which| whim(thread * 7 + which));
    let share = (level * 1.35 - start * 0.45) / 0.9;
    if !(0.0..=1.0).contains(&share) {
        return;
    }
    let length = place.width.max(30.0) * (0.7 + 1.1 * length);
    // It comes from in front of the letter and is gone far behind it.
    let way = place.width * 1.6 + length * 2.0;
    let head = place.x - place.width * 0.4 + way * gently(share);
    let y = place.y + place.height * (0.04 + 0.9 * height);
    let points: Vec<Point> = (0..=14)
        .map(|step| {
            let along = step as f32 / 14.0;
            let x = head - length * (1.0 - along);
            let sway = ((x - place.x) / 34.0 + bend * 6.0).sin() * (2.0 + 5.0 * bend);
            let x = if rtl {
                2.0 * place.x + place.width - x
            } else {
                x
            };
            Point::new(x, y + sway)
        })
        .collect();
    let path = Path::through(&points, 4.0);
    let all = path.length().max(1.0);
    let seen = (share * PI).sin();
    pen.stroke(&path, color.scale_alpha(0.75 * seen), |distance| {
        // Thin where it begins and ends.
        0.4 + 1.5 * (distance / all * PI).sin()
    });
}

impl<'a, Message: 'a> From<Tint<'a, Message>> for Element<'a, Message> {
    fn from(tint: Tint<'a, Message>) -> Self {
        Self::new(tint)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_gust_reaches_everything_once_and_leaves_no_gap() {
        let place = Rectangle::new(Point::new(40.0, 20.0), Size::new(50.0, 101.0));
        for rtl in [false, true] {
            for part in 0..PARTS {
                let mut last = -1.0;
                for step in 0..=20 {
                    let [before, behind] = split(place, part, step as f32 / 20.0, rtl);
                    assert!((before.width + behind.width - 70.0).abs() < 0.01);
                    assert!(behind.width >= last);
                    last = behind.width;
                }
                assert!((last - 70.0).abs() < 0.01, "part {part} is not reached");
                assert!(split(place, part, 0.0, rtl)[1].width < 0.01);
            }
        }
        let heights = (0..PARTS).map(|part| split(place, part, 0.5, false)[0].height);
        assert!((heights.sum::<f32>() - 101.0).abs() < 0.01);
    }
}
