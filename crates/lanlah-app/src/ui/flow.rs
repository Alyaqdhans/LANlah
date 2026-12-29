//! Things next to each other in reading order, on as many lines as they need.

use iced::advanced::layout::{Layout, Limits, Node};
use iced::advanced::widget::{Operation, Tree, Widget, tree};
use iced::advanced::{Clipboard, Shell, mouse, overlay, renderer};
use iced::{Event, Length, Point, Rectangle, Size, Theme, Vector};

use super::{Element, Ui};
use crate::render::Renderer;

/// Things that stand on as many lines as they need.
pub(crate) struct Flow<'a, Message> {
    items: Vec<Element<'a, Message>>,
    /// Room between two things on a line, and between two lines.
    spacing: Size,
    /// Whether the first one is at the right.
    is_right: bool,
    /// How far down things are that are lower than others on the same line: 1 for the ground.
    down: f32,
}

impl<'a, Message> Flow<'a, Message> {
    pub(crate) fn new(ui: &Ui, items: Vec<Element<'a, Message>>, spacing: Size) -> Self {
        Self {
            items,
            spacing,
            is_right: ui.rtl(),
            down: 1.0,
        }
    }

    /// Puts things that are lower than others in the middle of their line, instead of letting
    /// all of them stand on the same ground.
    pub(crate) fn middle(mut self) -> Self {
        self.down = 0.5;
        self
    }
}

/// Finds a place for things of these sizes, and says how much room all of them take. `down` says
/// where on their line those are that are lower than others.
fn arrange(
    sizes: &[Size],
    room: f32,
    spacing: Size,
    is_right: bool,
    down: f32,
) -> (Vec<Point>, Size) {
    // Where every line begins, and how wide and high it is.
    let mut lines: Vec<(usize, Size)> = Vec::new();
    for (index, size) in sizes.iter().enumerate() {
        match lines.last_mut() {
            Some((_, line)) if line.width + spacing.width + size.width <= room + 0.5 => {
                line.width += spacing.width + size.width;
                line.height = line.height.max(size.height);
            }
            _ => lines.push((index, *size)),
        }
    }
    let width = lines.iter().map(|(_, line)| line.width).fold(0.0, f32::max);
    let mut places = Vec::with_capacity(sizes.len());
    let mut top = 0.0;
    for (number, (first, line)) in lines.iter().enumerate() {
        let end = lines.get(number + 1).map_or(sizes.len(), |(next, _)| *next);
        let mut x = 0.0;
        for size in &sizes[*first..end] {
            let left = if is_right { width - x - size.width } else { x };
            let below = ((line.height - size.height) * down).round();
            places.push(Point::new(left, top + below));
            x += size.width + spacing.width;
        }
        top += line.height + spacing.height;
    }
    let height = if lines.is_empty() {
        0.0
    } else {
        top - spacing.height
    };
    (places, Size::new(width, height))
}

impl<Message> Widget<Message, Theme, Renderer> for Flow<'_, Message> {
    fn tag(&self) -> tree::Tag {
        tree::Tag::stateless()
    }

    fn children(&self) -> Vec<Tree> {
        self.items.iter().map(Tree::new).collect()
    }

    fn diff(&self, tree: &mut Tree) {
        tree.diff_children(&self.items);
    }

    fn size(&self) -> Size<Length> {
        Size::new(Length::Shrink, Length::Shrink)
    }

    fn layout(&mut self, tree: &mut Tree, renderer: &Renderer, limits: &Limits) -> Node {
        let limits = limits.loose();
        let items = self.items.iter_mut().zip(&mut tree.children);
        let nodes = items.map(|(item, tree)| item.as_widget_mut().layout(tree, renderer, &limits));
        let nodes: Vec<Node> = nodes.collect();
        let sizes: Vec<Size> = nodes.iter().map(Node::size).collect();
        let room = limits.max().width;
        let (places, size) = arrange(&sizes, room, self.spacing, self.is_right, self.down);
        let nodes = nodes.into_iter().zip(places);
        let nodes = nodes.map(|(node, place)| node.move_to(place));
        Node::with_children(size, nodes.collect())
    }

    fn operate(
        &mut self,
        tree: &mut Tree,
        layout: Layout<'_>,
        renderer: &Renderer,
        operation: &mut dyn Operation,
    ) {
        let items = self.items.iter_mut().zip(&mut tree.children);
        for ((item, tree), layout) in items.zip(layout.children()) {
            item.as_widget_mut()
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
        let items = self.items.iter_mut().zip(&mut tree.children);
        for ((item, tree), layout) in items.zip(layout.children()) {
            item.as_widget_mut().update(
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
        let items = self.items.iter().zip(&tree.children);
        items
            .zip(layout.children())
            .map(|((item, tree), layout)| {
                item.as_widget()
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
        let items = self.items.iter().zip(&tree.children);
        for ((item, tree), layout) in items.zip(layout.children()) {
            item.as_widget()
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
            &mut self.items,
            tree,
            layout,
            renderer,
            viewport,
            translation,
        )
    }
}

impl<'a, Message: 'a> From<Flow<'a, Message>> for Element<'a, Message> {
    fn from(flow: Flow<'a, Message>) -> Self {
        Self::new(flow)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn whatever_does_not_fit_goes_to_the_next_line() {
        let sizes = [(40.0, 10.0), (50.0, 20.0), (30.0, 10.0), (200.0, 10.0)];
        let sizes = sizes.map(|(width, height)| Size::new(width, height));
        let spacing = Size::new(10.0, 5.0);
        let (places, all) = arrange(&sizes, 100.0, spacing, false, 1.0);
        let places: Vec<_> = places.iter().map(|place| (place.x, place.y)).collect();
        // The first two stand on the same ground.
        assert_eq!(places, [(0.0, 10.0), (50.0, 0.0), (0.0, 25.0), (0.0, 40.0)]);
        assert_eq!(all, Size::new(200.0, 50.0));

        let (places, _) = arrange(&sizes[..2], 100.0, spacing, true, 0.5);
        let places: Vec<_> = places.iter().map(|place| (place.x, place.y)).collect();
        assert_eq!(places, [(60.0, 5.0), (0.0, 0.0)]);
        let nothing = arrange(&[], 100.0, spacing, true, 1.0);
        assert_eq!(nothing, (Vec::new(), Size::ZERO));
    }
}
