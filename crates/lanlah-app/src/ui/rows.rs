//! A great many rows, of which only those in sight exist.
//!
//! All of them have the same height, so everybody knows where each of them would be. This is
//! the content of a [`List`](super::list::List), which scrolls it.

use std::collections::HashMap;
use std::ops::Range;

use iced::advanced::layout::{Layout, Limits, Node};
use iced::advanced::widget::{Operation, Tree, Widget, tree};
use iced::advanced::{Clipboard, Shell, mouse, renderer};
use iced::{Event, Length, Rectangle, Size, Theme, Vector};

use super::Element;
use super::list::Key;
use super::steer;
use crate::render::Renderer;

/// Rows beyond both ends of what is in sight. The keyboard can go there.
const MARGIN: usize = 4;

/// A row that exists at the moment.
struct Made<'a, Message> {
    index: usize,
    key: Key,
    element: Element<'a, Message>,
    node: Node,
}

/// Rows below each other.
pub(crate) struct Rows<'a, Message> {
    count: usize,
    height: f32,
    make: Box<dyn Fn(usize) -> (Key, Element<'a, Message>) + 'a>,
    made: Vec<Made<'a, Message>>,
}

impl<'a, Message> Rows<'a, Message> {
    /// `make` is asked for a row as soon as it comes into sight, and says how to recognise it
    /// later.
    pub(crate) fn new(
        count: usize,
        height: f32,
        make: impl Fn(usize) -> (Key, Element<'a, Message>) + 'a,
    ) -> Self {
        Self {
            count,
            height,
            make: Box::new(make),
            made: Vec::new(),
        }
    }

    /// The rows that can be seen, and some more.
    fn in_sight(&self, bounds: Rectangle, viewport: &Rectangle) -> Range<usize> {
        let Some(seen) = bounds.intersection(viewport) else {
            return 0..0;
        };
        let first = ((seen.y - bounds.y) / self.height).max(0.0) as usize;
        let last = ((seen.y + seen.height - bounds.y) / self.height).max(0.0) as usize;
        first.saturating_sub(MARGIN)..(last + 1 + MARGIN).min(self.count)
    }

    /// Makes the rows that are in sight, as far as they do not exist yet.
    fn arrange(&mut self, state: &mut State, renderer: &Renderer) {
        let sight = state.sight.start..state.sight.end.min(self.count);
        let mut known = std::mem::take(&mut state.trees);
        let mut before = std::mem::take(&mut self.made).into_iter().peekable();
        let limits = Limits::new(Size::ZERO, Size::new(state.width, self.height));
        for index in sight {
            while before.next_if(|made| made.index < index).is_some() {}
            if let Some(made) = before.next_if(|made| made.index == index)
                && let Some(tree) = known.remove(&made.key)
            {
                state.trees.insert(made.key, tree);
                self.made.push(made);
                continue;
            }
            let (key, mut element) = (self.make)(index);
            let mut tree = known.remove(&key).map_or_else(
                || Tree::new(&element),
                |mut tree| {
                    tree.diff(&element);
                    tree
                },
            );
            let node = element.as_widget_mut().layout(&mut tree, renderer, &limits);
            state.trees.insert(key, tree);
            self.made.push(Made {
                index,
                key,
                element,
                node,
            });
        }
    }
}

/// Where a row is in the window.
fn place(origin: Rectangle, height: f32, index: usize) -> Vector {
    Vector::new(origin.x, origin.y + index as f32 * height)
}

#[derive(Default)]
struct State {
    /// The rows that were made at last.
    sight: Range<usize>,
    width: f32,
    trees: HashMap<Key, Tree>,
}

impl<Message> Widget<Message, Theme, Renderer> for Rows<'_, Message> {
    fn tag(&self) -> tree::Tag {
        tree::Tag::of::<State>()
    }

    fn state(&self) -> tree::State {
        tree::State::new(State::default())
    }

    fn size(&self) -> Size<Length> {
        Size::new(Length::Fill, Length::Shrink)
    }

    fn layout(&mut self, tree: &mut Tree, renderer: &Renderer, limits: &Limits) -> Node {
        let state = tree.state.downcast_mut::<State>();
        state.width = limits.max().width;
        // Whatever was made for another width is of no use.
        self.made.clear();
        self.arrange(state, renderer);
        Node::new(Size::new(state.width, self.count as f32 * self.height))
    }

    fn operate(
        &mut self,
        tree: &mut Tree,
        layout: Layout<'_>,
        renderer: &Renderer,
        operation: &mut dyn Operation,
    ) {
        let state = tree.state.downcast_mut::<State>();
        let bounds = layout.bounds();
        operation.traverse(&mut |operation| {
            for made in &mut self.made {
                let Some(tree) = state.trees.get_mut(&made.key) else {
                    continue;
                };
                let layout =
                    Layout::with_offset(place(bounds, self.height, made.index), &made.node);
                steer::row(operation, layout.bounds(), made.key, |operation| {
                    let element = made.element.as_widget_mut();
                    element.operate(tree, layout, renderer, operation);
                });
            }
        });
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
        let state = tree.state.downcast_mut::<State>();
        let bounds = layout.bounds();
        let sight = self.in_sight(bounds, viewport);
        if sight != state.sight {
            state.sight = sight;
            self.arrange(state, renderer);
            shell.request_redraw();
        }
        for made in &mut self.made {
            if let Some(tree) = state.trees.get_mut(&made.key) {
                made.element.as_widget_mut().update(
                    tree,
                    event,
                    Layout::with_offset(place(bounds, self.height, made.index), &made.node),
                    cursor,
                    renderer,
                    clipboard,
                    shell,
                    viewport,
                );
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
        let state = tree.state.downcast_ref::<State>();
        let bounds = layout.bounds();
        let rows = self.made.iter().filter_map(|made| {
            let layout = Layout::with_offset(place(bounds, self.height, made.index), &made.node);
            let tree = state.trees.get(&made.key)?;
            let element = made.element.as_widget();
            cursor
                .is_over(layout.bounds())
                .then(|| element.mouse_interaction(tree, layout, cursor, viewport, renderer))
        });
        rows.max().unwrap_or_default()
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
        for made in &self.made {
            let layout = Layout::with_offset(place(bounds, self.height, made.index), &made.node);
            if let Some(tree) = state.trees.get(&made.key)
                && layout.bounds().intersects(viewport)
            {
                let element = made.element.as_widget();
                element.draw(tree, renderer, theme, style, layout, cursor, viewport);
            }
        }
    }
}

impl<'a, Message: 'a> From<Rows<'a, Message>> for Element<'a, Message> {
    fn from(rows: Rows<'a, Message>) -> Self {
        Self::new(rows)
    }
}

#[cfg(test)]
mod tests {
    use iced::widget::Space;

    use super::*;

    fn rows(count: usize) -> Rows<'static, ()> {
        Rows::new(count, 30.0, |index| (index as Key, Space::new().into()))
    }

    #[test]
    fn only_what_is_in_sight_exists() {
        let window = Rectangle {
            x: 0.0,
            y: 100.0,
            width: 300.0,
            height: 200.0,
        };
        let sight = |count, scrolled: f32| {
            let rows = rows(count);
            let bounds = Rectangle {
                y: window.y - scrolled,
                height: count as f32 * 30.0,
                ..window
            };
            rows.in_sight(bounds, &window)
        };
        assert_eq!(sight(3, 0.0), 0..3);
        assert_eq!(sight(1000, 0.0), 0..11);
        assert_eq!(sight(1000, 3000.0), 96..111);
        assert_eq!(sight(1000, 29_800.0), 989..1000);
        assert_eq!(sight(0, 0.0), 0..0);
        // Somewhere else in a list that is scrolled itself.
        assert_eq!(sight(10, 900.0), 0..0);
    }
}
