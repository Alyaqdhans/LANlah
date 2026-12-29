//! Something that stands on a line of its own, for instance a file.
//!
//! As long as it is only on its way, the line is long and becomes solid as far as it has
//! come. Once it is there, the line draws in until it is just as long as what stands on it.
//! What can be done about it stands at the other end of the line, like everywhere.

use iced::advanced::layout::{Layout, Limits, Node};
use iced::advanced::widget::{Operation, Tree, Widget, tree};
use iced::advanced::{Clipboard, Shell, mouse, overlay, renderer};
use iced::{Color, Event, Length, Point, Rectangle, Size, Theme, Vector, window};

use super::motion::{GLIDE, Pace, Spring};
use super::wire::{Path, Pen, THIN, WIDTH};
use super::{Element, Ui};
use crate::render::Renderer;

/// How long the line usually is while something is on its way.
const LONG: f32 = 340.0;
/// Room between something and its line.
const GAP: f32 = 4.0;
/// What there is below something, whether or not it has a line.
pub(crate) const UNDER: f32 = GAP + WIDTH;
/// Room between something and what can be done about it.
const APART: f32 = 18.0;
/// If something would have less room than this next to that, it goes below the line.
const LEAST: f32 = 140.0;

/// How firmly something stands.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum Footing {
    /// It is not here, so there is nothing to stand on.
    Nowhere,
    /// It is on its way, and so much of it has come, from 0 to 1.
    Partly(f32),
    /// It is here.
    Firm,
}

/// Something on a line.
pub(crate) struct Track<'a, Message> {
    /// What stands there, and perhaps what can be done about it.
    parts: Vec<Element<'a, Message>>,
    footing: Footing,
    rtl: bool,
    /// Whether it stands at the side where reading ends.
    is_at_end: bool,
    /// Length of the line while something is on its way, if there is room for it.
    long: f32,
    line: Color,
    faint: Color,
}

impl<'a, Message> Track<'a, Message> {
    pub(crate) fn new(
        ui: &Ui,
        content: impl Into<Element<'a, Message>>,
        footing: Footing,
        is_at_end: bool,
    ) -> Self {
        Self {
            parts: vec![content.into()],
            footing,
            rtl: ui.rtl(),
            is_at_end,
            long: LONG,
            line: ui.colors.line,
            faint: ui.colors.faint,
        }
    }

    /// Never makes the line longer than this, unless something longer stands on it.
    pub(crate) const fn within(mut self, long: f32) -> Self {
        self.long = long;
        self
    }

    /// Says what can be done about it. As long as there is something to do, there is a line, and
    /// it is as long as it is going to be while something is on its way. So nothing jumps then.
    pub(crate) fn ending(mut self, end: Option<Element<'a, Message>>) -> Self {
        self.parts.extend(end);
        self
    }

    /// How long the line should be below something of this width, and how much of it is solid.
    fn target(&self, width: f32, room: f32) -> (f32, f32) {
        let long = width.max(self.long).min(room);
        match self.footing {
            Footing::Nowhere if self.parts.len() > 1 => (long, 0.0),
            Footing::Nowhere => (0.0, 0.0),
            Footing::Partly(share) => (long, share.clamp(0.0, 1.0)),
            Footing::Firm => (width, 1.0),
        }
    }

    /// Whether it hangs from the right side.
    const fn is_right(&self) -> bool {
        self.rtl != self.is_at_end
    }
}

struct State {
    /// How long the line is.
    length: Spring,
    /// How much of it is solid.
    share: Spring,
    /// Whether it has ever been laid out.
    is_known: bool,
    /// How much there is below the line.
    below: f32,
    pace: Pace,
}

impl<Message> Widget<Message, Theme, Renderer> for Track<'_, Message> {
    fn tag(&self) -> tree::Tag {
        tree::Tag::of::<State>()
    }

    fn state(&self) -> tree::State {
        tree::State::new(State {
            length: Spring::at(0.0, GLIDE),
            share: Spring::at(0.0, GLIDE),
            is_known: false,
            below: 0.0,
            pace: Pace::default(),
        })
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
        let limits = limits.loose();
        let room = limits.max().width;
        let mut parts = self.parts.iter_mut().zip(&mut tree.children);
        let content = parts.next();
        let end = parts.next().map(|(end, tree)| {
            let end = end.as_widget_mut();
            end.layout(tree, renderer, &limits)
        });
        let taken = end.as_ref().map_or(0.0, |end| end.size().width + APART);
        let is_beside = end.is_none() || room - taken >= LEAST;
        let taken = if is_beside { taken } else { 0.0 };
        let left = limits.shrink(Size::new(taken, 0.0));
        let node = content.map_or_else(Node::default, |(content, tree)| {
            content.as_widget_mut().layout(tree, renderer, &left)
        });
        let size = node.size();
        let (length, share) = self.target(size.width + taken, room);
        let state = tree.state.downcast_mut::<State>();
        if state.is_known {
            state.length.aim(length);
            state.share.aim(share);
        } else {
            // Whatever comes into sight is the way it is.
            state.is_known = true;
            state.length.jump(length);
            state.share.jump(share);
        }
        let end_size = end.as_ref().map_or(Size::ZERO, Node::size);
        let width = (size.width + taken).max(length).max(end_size.width);
        let height = if is_beside {
            size.height.max(end_size.height)
        } else {
            size.height
        };
        state.below = if is_beside {
            0.0
        } else {
            GAP + end_size.height
        };
        // One of them hangs from the right side, and the other one from the left.
        let place = |size: Size, is_right: bool, y: f32| {
            Point::new(if is_right { width - size.width } else { 0.0 }, y)
        };
        let is_right = self.is_right();
        let first = place(size, is_right, (height - size.height) / 2.0);
        let end_place = if is_beside {
            place(end_size, !is_right, (height - end_size.height) / 2.0)
        } else {
            place(end_size, is_right, height + UNDER + GAP)
        };
        let all = Size::new(width, height + UNDER + state.below);
        let nodes = [node.move_to(first)].into_iter();
        let nodes = nodes.chain(end.map(|end| end.move_to(end_place)));
        Node::with_children(all, nodes.collect())
    }

    fn operate(
        &mut self,
        tree: &mut Tree,
        layout: Layout<'_>,
        renderer: &Renderer,
        operation: &mut dyn Operation,
    ) {
        let parts = self.parts.iter_mut().zip(&mut tree.children);
        for ((part, tree), layout) in parts.zip(layout.children()) {
            part.as_widget_mut()
                .operate(tree, layout, renderer, operation);
        }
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
        let parts = self.parts.iter_mut().zip(&mut tree.children);
        for ((part, tree), layout) in parts.zip(layout.children()) {
            part.as_widget_mut().update(
                tree, event, layout, cursor, renderer, clipboard, shell, viewport,
            );
        }
        if let Event::Window(window::Event::RedrawRequested(now)) = event {
            let state = tree.state.downcast_mut::<State>();
            if state.length.is_moving() || state.share.is_moving() {
                let seconds = state.pace.tick(*now);
                state.length.step(seconds);
                state.share.step(seconds);
                shell.request_redraw();
            } else {
                state.pace.rest();
            }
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
        let parts = self.parts.iter().zip(&tree.children);
        parts
            .zip(layout.children())
            .map(|((part, tree), layout)| {
                part.as_widget()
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
        let state = tree.state.downcast_ref::<State>();
        let bounds = layout.bounds();
        let length = state.length.value();
        if length > WIDTH {
            let left = if self.is_right() {
                bounds.x + bounds.width - length
            } else {
                bounds.x
            };
            let y = bounds.y + bounds.height - state.below - WIDTH / 2.0;
            let place = |x: f32| {
                let x = if self.rtl { length - x } else { x };
                Point::new(left + x, y)
            };
            let mut pen = Pen::new();
            let mut line = |from: f32, to: f32, width: f32, color| {
                let (from, to) = (from + width / 2.0, to - width / 2.0);
                if to > from {
                    pen.line(&Path::through(&[place(from), place(to)], 0.0), width, color);
                }
            };
            let share = state.share.value().clamp(0.0, 1.0);
            // At the very end it becomes thinner, because nobody has to look at it any more.
            let width = WIDTH + (THIN - WIDTH) * ((share - 0.9) * 10.0).clamp(0.0, 1.0);
            if share < 0.999 {
                line(0.0, length, THIN, self.faint);
            }
            line(0.0, length * share, width, self.line);
            pen.finish(renderer, *viewport);
        }
        let parts = self.parts.iter().zip(&tree.children);
        for ((part, tree), layout) in parts.zip(layout.children()) {
            part.as_widget()
                .draw(tree, renderer, theme, style, layout, cursor, viewport);
        }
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
            &mut self.parts,
            tree,
            layout,
            renderer,
            viewport,
            translation,
        )
    }
}

impl<'a, Message: 'a> From<Track<'a, Message>> for Element<'a, Message> {
    fn from(track: Track<'a, Message>) -> Self {
        Self::new(track)
    }
}
