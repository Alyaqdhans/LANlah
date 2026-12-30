//! What the user has said hangs on a small line of its own.
//!
//! It runs down beside the text and curls under the last message, a mirrored
//! copy of the line around the conversation.

use iced::advanced::layout::{Layout, Limits, Node};
use iced::advanced::widget::{Operation, Tree, Widget, tree};
use iced::advanced::{Clipboard, Shell, mouse, overlay, renderer};
use iced::{Color, Event, Length, Point, Rectangle, Size, Theme, Vector};

use super::wire::{Path, Pen};
use super::{Element, Ui};
use crate::render::Renderer;

/// Thickness of the line.
const WIDTH: f32 = 2.5;
/// Radius of the bend.
const BEND: f32 = 10.0;
/// Length of the part below the text.
const FOOT: f32 = 46.0;
/// Distance between the text and the line.
const GAP: f32 = 18.0;
/// Room for the part below the text.
const BELOW: f32 = 9.0;

/// One of several messages in a row.
pub(crate) struct Hook<'a, Message> {
    content: Element<'a, Message>,
    /// Space above the content that belongs to it.
    above: f32,
    is_first: bool,
    is_last: bool,
    line: Color,
    rtl: bool,
}

impl<'a, Message> Hook<'a, Message> {
    /// Puts `content` at the side where reading ends.
    pub(crate) fn new(
        ui: &Ui,
        content: impl Into<Element<'a, Message>>,
        above: f32,
        is_first: bool,
        is_last: bool,
    ) -> Self {
        Self {
            content: content.into(),
            above,
            is_first,
            is_last,
            line: ui.colors.line,
            rtl: ui.rtl(),
        }
    }

    fn below(&self) -> f32 {
        if self.is_last { BELOW + WIDTH } else { 0.0 }
    }
}

impl<Message> Widget<Message, Theme, Renderer> for Hook<'_, Message> {
    fn tag(&self) -> tree::Tag {
        tree::Tag::stateless()
    }

    fn children(&self) -> Vec<Tree> {
        vec![Tree::new(&self.content)]
    }

    fn diff(&self, tree: &mut Tree) {
        tree.diff_children(std::slice::from_ref(&self.content));
    }

    fn size(&self) -> Size<Length> {
        Size::new(Length::Fill, Length::Shrink)
    }

    fn layout(&mut self, tree: &mut Tree, renderer: &Renderer, limits: &Limits) -> Node {
        let width = limits.max().width;
        let room = Limits::new(Size::ZERO, Size::new((width - GAP).max(1.0), f32::INFINITY));
        let content = self.content.as_widget_mut();
        let node = content.layout(&mut tree.children[0], renderer, &room);
        let size = node.size();
        let x = if self.rtl {
            GAP
        } else {
            width - GAP - size.width
        };
        let height = self.above + size.height + self.below();
        Node::with_children(
            Size::new(width, height),
            vec![node.move_to(Point::new(x, self.above))],
        )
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
        self.content.as_widget().draw(
            &tree.children[0],
            renderer,
            theme,
            style,
            layout.child(0),
            cursor,
            viewport,
        );
        let bounds = layout.bounds();
        let half = WIDTH / 2.0;
        let (x, inwards) = if self.rtl {
            (bounds.x + half, 1.0)
        } else {
            (bounds.x + bounds.width - half, -1.0)
        };
        let top = if self.is_first {
            bounds.y + self.above + 4.0
        } else {
            bounds.y
        };
        let bottom = bounds.y + bounds.height;
        let mut pen = Pen::new();
        if self.is_last {
            let foot = bottom - half;
            let corners = [
                Point::new(x, top),
                Point::new(x, foot),
                Point::new(x + inwards * FOOT, foot),
            ];
            let path = Path::through(&corners, BEND);
            pen.strip(&path, WIDTH, self.line);
            pen.cap(corners[2], Vector::new(inwards, 0.0), half, self.line);
        } else {
            let corners = [Point::new(x, top), Point::new(x, bottom)];
            pen.strip(&Path::through(&corners, 0.0), WIDTH, self.line);
        }
        if self.is_first {
            pen.cap(Point::new(x, top), Vector::new(0.0, -1.0), half, self.line);
        }
        pen.finish(renderer, *viewport);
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

impl<'a, Message: 'a> From<Hook<'a, Message>> for Element<'a, Message> {
    fn from(hook: Hook<'a, Message>) -> Self {
        Self::new(hook)
    }
}
