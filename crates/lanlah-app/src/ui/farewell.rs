//! A page that goes back into its line as soon as somebody has done what it was there for.

use std::cell::RefCell;

use iced::advanced::layout::{Layout, Limits, Node};
use iced::advanced::widget::{Operation, Tree, Widget, tree};
use iced::advanced::{Clipboard, Renderer as _, Shell, mouse, overlay, renderer};
use iced::{Color, Event, Length, Rectangle, Size, Theme, Vector};

use super::Element;
use super::{ghosts, opening};
use crate::render::{Afterimage, Renderer};

/// How long all of it takes to go, in seconds.
const SINK: f32 = 0.26;
/// How much is still there when the line begins to go as well.
const LAST: f32 = 0.42;

/// A column in which everything stands on a line. The line is the last thing but one.
pub(crate) struct Farewell<'a, Message> {
    content: Element<'a, Message>,
    line: Color,
    rtl: bool,
}

impl<'a, Message> Farewell<'a, Message> {
    /// `rtl` is the direction of the interface.
    pub(crate) fn new(content: impl Into<Element<'a, Message>>, line: Color, rtl: bool) -> Self {
        Self {
            content: content.into(),
            line,
            rtl,
        }
    }
}

#[derive(Default)]
struct State {
    /// What it looked like the last time, and its line.
    seen: RefCell<Option<(Seen, Afterimage)>>,
}

#[derive(Clone, Copy)]
struct Seen {
    line: Rectangle,
    color: Color,
    rtl: bool,
}

impl Drop for State {
    fn drop(&mut self) {
        let Some((seen, image)) = self.seen.take() else {
            return;
        };
        // Only an empty window has room for it. Without an entrance, the next page is there
        // already.
        if !opening::is_on() {
            return;
        }
        ghosts::leave_within(SINK, 1.0, move |renderer, viewport, share| {
            // Everything goes down behind the line.
            let above = Rectangle {
                height: (seen.line.y - viewport.y).max(0.0),
                ..*viewport
            };
            let shift = Vector::new(0.0, (above.height * (1.0 - share)).round());
            renderer.with_layer(above, |renderer| {
                renderer.with_translation(shift, |renderer| {
                    renderer.recall(&image, &(above - shift));
                });
            });
            // It goes last, on to where reading ends, or something would be cut off by nothing.
            let left = ((share - ghosts::GONE) / (LAST - ghosts::GONE)).clamp(0.0, 1.0);
            let width = seen.line.width * left * (2.0 - left);
            let line = renderer::Quad {
                bounds: Rectangle {
                    x: if seen.rtl {
                        seen.line.x
                    } else {
                        seen.line.x + seen.line.width - width
                    },
                    width,
                    ..seen.line
                },
                ..renderer::Quad::default()
            };
            renderer.fill_quad(line, seen.color);
        });
    }
}

impl<Message> Widget<Message, Theme, Renderer> for Farewell<'_, Message> {
    fn tag(&self) -> tree::Tag {
        tree::Tag::of::<State>()
    }

    fn state(&self) -> tree::State {
        tree::State::new(State::default())
    }

    fn children(&self) -> Vec<Tree> {
        vec![Tree::new(&self.content)]
    }

    fn diff(&self, tree: &mut Tree) {
        tree.diff_children(std::slice::from_ref(&self.content));
    }

    fn size(&self) -> Size<Length> {
        self.content.as_widget().size()
    }

    fn layout(&mut self, tree: &mut Tree, renderer: &Renderer, limits: &Limits) -> Node {
        let content = self.content.as_widget_mut();
        let node = content.layout(&mut tree.children[0], renderer, limits);
        Node::with_children(node.size(), vec![node])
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
        let content = self.content.as_widget();
        let layout = layout.child(0);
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
        let column = layout.child(0);
        let image = renderer.remember(|renderer| {
            self.content.as_widget().draw(
                &tree.children[0],
                renderer,
                theme,
                style,
                column,
                cursor,
                viewport,
            );
        });
        let state = tree.state.downcast_ref::<State>();
        let line = column.children().nth_back(1);
        let line = line.and_then(|around| around.children().next());
        let seen = line.map(|line| Seen {
            line: line.bounds(),
            color: self.line,
            rtl: self.rtl,
        });
        state.seen.replace(seen.map(|seen| (seen, image)));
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

impl<'a, Message: 'a> From<Farewell<'a, Message>> for Element<'a, Message> {
    fn from(farewell: Farewell<'a, Message>) -> Self {
        Self::new(farewell)
    }
}
