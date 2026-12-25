//! Things next to each other in reading order.

use iced::advanced::layout::{Layout, Limits, Node};
use iced::advanced::widget::{Operation, Tree, Widget, tree};
use iced::advanced::{Clipboard, Shell, mouse, overlay, renderer};
use iced::alignment::Vertical;
use iced::{Center, Event, Length, Padding, Pixels, Point, Rectangle, Size, Theme, Vector};

use super::Element;
use crate::render::Renderer;

type Inner<'a, Message> = iced::widget::Row<'a, Message, Theme, Renderer>;

/// A row that is laid out from left to right and then mirrored if the interface
/// runs the other way.
///
/// Changing the order of the items instead would also change which of them gives
/// way when there is little room, and mix up their states when one is added.
pub(crate) struct Row<'a, Message> {
    inner: Inner<'a, Message>,
    is_mirrored: bool,
}

impl<'a, Message: 'a> Row<'a, Message> {
    /// Puts items next to each other, centred on a common line.
    pub(super) fn new(items: Vec<Element<'a, Message>>, is_mirrored: bool) -> Self {
        Self {
            inner: Inner::with_children(items).align_y(Center),
            is_mirrored,
        }
    }

    /// Leaves room between the items.
    pub(crate) fn spacing(mut self, amount: impl Into<Pixels>) -> Self {
        self.inner = self.inner.spacing(amount);
        self
    }

    /// Leaves room around the items.
    pub(crate) fn padding(mut self, padding: impl Into<Padding>) -> Self {
        let mut padding = padding.into();
        if self.is_mirrored {
            std::mem::swap(&mut padding.left, &mut padding.right);
        }
        self.inner = self.inner.padding(padding);
        self
    }

    /// Aligns items of different heights.
    pub(crate) fn align_y(mut self, align: impl Into<Vertical>) -> Self {
        self.inner = self.inner.align_y(align);
        self
    }

    /// Changes the height.
    pub(crate) fn height(mut self, height: impl Into<Length>) -> Self {
        self.inner = self.inner.height(height);
        self
    }

    fn inner(&self) -> &dyn Widget<Message, Theme, Renderer> {
        &self.inner
    }
}

/// Swaps left and right within a node.
fn mirror(node: &Node) -> Node {
    let width = node.size().width;
    let children = node.children().iter().map(|child| {
        let bounds = child.bounds();
        let left = width - bounds.x - bounds.width;
        child.clone().move_to(Point::new(left, bounds.y))
    });
    Node::with_children(node.size(), children.collect())
}

impl<Message> Widget<Message, Theme, Renderer> for Row<'_, Message> {
    fn tag(&self) -> tree::Tag {
        self.inner().tag()
    }

    fn state(&self) -> tree::State {
        self.inner().state()
    }

    fn children(&self) -> Vec<Tree> {
        self.inner().children()
    }

    fn diff(&self, tree: &mut Tree) {
        self.inner().diff(tree);
    }

    fn size(&self) -> Size<Length> {
        self.inner().size()
    }

    fn layout(&mut self, tree: &mut Tree, renderer: &Renderer, limits: &Limits) -> Node {
        let node = self.inner.layout(tree, renderer, limits);
        if self.is_mirrored {
            mirror(&node)
        } else {
            node
        }
    }

    fn operate(
        &mut self,
        tree: &mut Tree,
        layout: Layout<'_>,
        renderer: &Renderer,
        operation: &mut dyn Operation,
    ) {
        self.inner.operate(tree, layout, renderer, operation);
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
        self.inner.update(
            tree, event, layout, cursor, renderer, clipboard, shell, viewport,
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
        self.inner()
            .mouse_interaction(tree, layout, cursor, viewport, renderer)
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
        self.inner()
            .draw(tree, renderer, theme, style, layout, cursor, viewport);
    }

    fn overlay<'b>(
        &'b mut self,
        tree: &'b mut Tree,
        layout: Layout<'b>,
        renderer: &Renderer,
        viewport: &Rectangle,
        translation: Vector,
    ) -> Option<overlay::Element<'b, Message, Theme, Renderer>> {
        self.inner
            .overlay(tree, layout, renderer, viewport, translation)
    }
}

impl<'a, Message: 'a> From<Row<'a, Message>> for Element<'a, Message> {
    fn from(row: Row<'a, Message>) -> Self {
        Self::new(row)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mirroring_keeps_sizes_and_swaps_sides() {
        let item = |x: f32, width: f32| Node::new(Size::new(width, 10.0)).move_to((x, 3.0));
        let node = Node::with_children(
            Size::new(100.0, 20.0),
            vec![item(5.0, 20.0), item(30.0, 60.0)],
        );
        let mirrored = mirror(&node);
        let bounds: Vec<_> = mirrored.children().iter().map(Node::bounds).collect();
        assert_eq!(
            bounds[0],
            Rectangle::new(Point::new(75.0, 3.0), Size::new(20.0, 10.0))
        );
        assert_eq!(
            bounds[1],
            Rectangle::new(Point::new(10.0, 3.0), Size::new(60.0, 10.0))
        );
        assert_eq!(mirrored.size(), node.size());
    }
}
