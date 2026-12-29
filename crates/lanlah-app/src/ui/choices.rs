//! A few choices next to each other. The chosen one stands on the line.
//!
//! When another one is chosen, the line glides there. The end in front runs
//! ahead and the other one follows, so it stretches on its way.

use iced::advanced::layout::{Layout, Limits, Node};
use iced::advanced::widget::{Operation, Tree, Widget, tree};
use iced::advanced::{Clipboard, Renderer as _, Shell, mouse, overlay, renderer};
use iced::{Color, Event, Length, Rectangle, Size, Theme, Vector, border, window};

use super::Element;
use super::motion::{GLIDE, Pace, Spring};
use super::wire::WIDTH;
use crate::render::Renderer;

/// The end of the line that runs ahead.
const AHEAD: f32 = 0.22;

/// Things of which one is chosen, on one line or on several.
pub(crate) struct Choices<'a, Message> {
    items: Element<'a, Message>,
    chosen: Option<usize>,
    line: Color,
}

impl<'a, Message> Choices<'a, Message> {
    /// Draws the line below the item at the position `chosen` in a row or a flow.
    pub(crate) fn new(
        items: impl Into<Element<'a, Message>>,
        chosen: Option<usize>,
        line: Color,
    ) -> Self {
        Self {
            items: items.into(),
            chosen,
            line,
        }
    }
}

struct State {
    items: Tree,
    /// Both ends of the line, from the left.
    ends: Option<(Spring, Spring)>,
    /// Where the chosen one stands, from the top.
    ground: f32,
    pace: Pace,
}

impl<'a, Message: 'a> Widget<Message, Theme, Renderer> for Choices<'a, Message> {
    fn tag(&self) -> tree::Tag {
        tree::Tag::of::<State>()
    }

    fn state(&self) -> tree::State {
        tree::State::new(State {
            items: Tree::new(&self.items),
            ends: None,
            ground: 0.0,
            pace: Pace::default(),
        })
    }

    fn diff(&self, tree: &mut Tree) {
        let state = tree.state.downcast_mut::<State>();
        state.items.diff(&self.items);
    }

    fn size(&self) -> Size<Length> {
        self.items.as_widget().size()
    }

    fn layout(&mut self, tree: &mut Tree, renderer: &Renderer, limits: &Limits) -> Node {
        let state = tree.state.downcast_mut::<State>();
        let items = self.items.as_widget_mut();
        let node = items.layout(&mut state.items, renderer, limits);
        let chosen = self.chosen.and_then(|index| node.children().get(index));
        state.ends = chosen.map(|item| {
            let item = item.bounds();
            state.ground = item.y + item.height;
            let (left, right) = (item.x, item.x + item.width);
            let Some((mut first, mut last)) = state.ends else {
                return (Spring::at(left, GLIDE), Spring::at(right, GLIDE));
            };
            if !first.aims_at(left) || !last.aims_at(right) {
                let goes_right = left > first.value();
                let mut start = Spring::at(first.value(), if goes_right { GLIDE } else { AHEAD });
                let mut end = Spring::at(last.value(), if goes_right { AHEAD } else { GLIDE });
                start.aim(left);
                end.aim(right);
                (first, last) = (start, end);
            }
            (first, last)
        });
        let size = node.size();
        Node::with_children(size, vec![node])
    }

    fn operate(
        &mut self,
        tree: &mut Tree,
        layout: Layout<'_>,
        renderer: &Renderer,
        operation: &mut dyn Operation,
    ) {
        let state = tree.state.downcast_mut::<State>();
        self.items
            .as_widget_mut()
            .operate(&mut state.items, layout.child(0), renderer, operation);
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
        self.items.as_widget_mut().update(
            &mut state.items,
            event,
            layout.child(0),
            cursor,
            renderer,
            clipboard,
            shell,
            viewport,
        );
        if let Event::Window(window::Event::RedrawRequested(now)) = event
            && let Some((first, last)) = &mut state.ends
        {
            if first.is_moving() || last.is_moving() {
                let seconds = state.pace.tick(*now);
                first.step(seconds);
                last.step(seconds);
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
        let state = tree.state.downcast_ref::<State>();
        self.items.as_widget().mouse_interaction(
            &state.items,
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
        self.items.as_widget().draw(
            &state.items,
            renderer,
            theme,
            style,
            layout.child(0),
            cursor,
            viewport,
        );
        if let Some((first, last)) = &state.ends {
            let bounds = layout.bounds();
            let line = Rectangle {
                x: bounds.x + first.value(),
                y: bounds.y + state.ground - WIDTH,
                width: (last.value() - first.value()).max(WIDTH),
                height: WIDTH,
            };
            renderer.fill_quad(
                renderer::Quad {
                    bounds: line,
                    border: border::rounded(WIDTH / 2.0),
                    ..renderer::Quad::default()
                },
                self.line,
            );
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
        let state = tree.state.downcast_mut::<State>();
        self.items.as_widget_mut().overlay(
            &mut state.items,
            layout.child(0),
            renderer,
            viewport,
            translation,
        )
    }
}

impl<'a, Message: 'a> From<Choices<'a, Message>> for Element<'a, Message> {
    fn from(choices: Choices<'a, Message>) -> Self {
        Self::new(choices)
    }
}
