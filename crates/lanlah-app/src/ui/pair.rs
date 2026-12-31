//! Two things next to or above each other, of which only the first one gives way.
//!
//! A row lets whatever comes last give way. For the size of a file behind its name, that is
//! the wrong one, and so it is for the buttons at the end of a dialog.

use iced::advanced::layout::{Layout, Limits, Node};
use iced::advanced::widget::{Operation, Tree, Widget, tree};
use iced::advanced::{Clipboard, Shell, mouse, overlay, renderer};
use iced::{Event, Length, Point, Rectangle, Size, Theme, Vector};

use super::{Element, Ui};
use crate::render::Renderer;

/// Something that can be shortened, followed by something that cannot.
pub(crate) struct Pair<'a, Message> {
    parts: [Element<'a, Message>; 2],
    spacing: f32,
    is_mirrored: bool,
    /// Whether the first one is above the second one.
    is_upright: bool,
}

impl<'a, Message> Pair<'a, Message> {
    pub(crate) fn new(
        ui: &Ui,
        first: impl Into<Element<'a, Message>>,
        second: impl Into<Element<'a, Message>>,
        spacing: f32,
    ) -> Self {
        Self {
            parts: [first.into(), second.into()],
            spacing,
            is_mirrored: ui.rtl(),
            is_upright: false,
        }
    }

    /// Puts `first` above `second`, which is never cut off in a small window.
    pub(crate) fn above(
        first: impl Into<Element<'a, Message>>,
        second: impl Into<Element<'a, Message>>,
    ) -> Self {
        Self {
            parts: [first.into(), second.into()],
            spacing: 0.0,
            is_mirrored: false,
            is_upright: true,
        }
    }
}

impl<Message> Widget<Message, Theme, Renderer> for Pair<'_, Message> {
    fn tag(&self) -> tree::Tag {
        tree::Tag::stateless()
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
        let [first, second] = &mut self.parts;
        let (one, other) = tree.children.split_at_mut(1);
        let second = second
            .as_widget_mut()
            .layout(&mut other[0], renderer, &limits);
        let taken = if self.is_upright {
            Size::new(0.0, second.size().height + self.spacing)
        } else {
            Size::new(second.size().width + self.spacing, 0.0)
        };
        let first = first
            .as_widget_mut()
            .layout(&mut one[0], renderer, &limits.shrink(taken));
        let (one, other) = (first.size(), second.size());
        if self.is_upright {
            let top = one.height + self.spacing;
            let size = Size::new(one.width.max(other.width), top + other.height);
            return Node::with_children(size, vec![first, second.move_to(Point::new(0.0, top))]);
        }
        let height = one.height.max(other.height);
        let width = one.width + self.spacing + other.width;
        let (x, after) = if self.is_mirrored {
            (other.width + self.spacing, 0.0)
        } else {
            (0.0, one.width + self.spacing)
        };
        let first = first.move_to(Point::new(x, (height - one.height) / 2.0));
        let second = second.move_to(Point::new(after, (height - other.height) / 2.0));
        Node::with_children(Size::new(width, height), vec![first, second])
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

impl<'a, Message: 'a> From<Pair<'a, Message>> for Element<'a, Message> {
    fn from(pair: Pair<'a, Message>) -> Self {
        Self::new(pair)
    }
}
