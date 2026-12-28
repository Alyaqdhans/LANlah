//! Something that stands on a line of its own, for instance a file.
//!
//! As long as it is only on its way, the line is long and becomes solid as far as it has
//! come. Once it is there, the line draws in until it is just as long as what stands on it.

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
    content: Element<'a, Message>,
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
            content: content.into(),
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

    /// How long the line should be below something of this width, and how much of it is solid.
    fn target(&self, width: f32, room: f32) -> (f32, f32) {
        match self.footing {
            Footing::Nowhere => (0.0, 0.0),
            Footing::Partly(share) => (width.max(self.long).min(room), share.clamp(0.0, 1.0)),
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
            pace: Pace::default(),
        })
    }

    fn children(&self) -> Vec<Tree> {
        vec![Tree::new(&self.content)]
    }

    fn diff(&self, tree: &mut Tree) {
        tree.diff_children(std::slice::from_ref(&self.content));
    }

    fn size(&self) -> Size<Length> {
        Size::new(Length::Shrink, Length::Shrink)
    }

    fn layout(&mut self, tree: &mut Tree, renderer: &Renderer, limits: &Limits) -> Node {
        let content = self.content.as_widget_mut();
        let node = content.layout(&mut tree.children[0], renderer, &limits.loose());
        let size = node.size();
        let (length, share) = self.target(size.width, limits.max().width);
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
        let width = size.width.max(length);
        let x = if self.is_right() {
            width - size.width
        } else {
            0.0
        };
        let all = Size::new(width, size.height + UNDER);
        Node::with_children(all, vec![node.move_to(Point::new(x, 0.0))])
    }

    fn operate(
        &mut self,
        tree: &mut Tree,
        layout: Layout<'_>,
        renderer: &Renderer,
        operation: &mut dyn Operation,
    ) {
        let content = self.content.as_widget_mut();
        content.operate(&mut tree.children[0], layout.child(0), renderer, operation);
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
            layout.child(0),
            cursor,
            renderer,
            clipboard,
            shell,
            viewport,
        );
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
        self.content.as_widget().mouse_interaction(
            &tree.children[0],
            layout.child(0),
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
        let state = tree.state.downcast_ref::<State>();
        let bounds = layout.bounds();
        let length = state.length.value();
        if length > WIDTH {
            let left = if self.is_right() {
                bounds.x + bounds.width - length
            } else {
                bounds.x
            };
            let y = bounds.y + bounds.height - WIDTH / 2.0;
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
        self.content.as_widget().draw(
            &tree.children[0],
            renderer,
            theme,
            style,
            layout.child(0),
            cursor,
            viewport,
        );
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
            layout.child(0),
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
