//! A page that takes the place of another one.
//!
//! It comes from where its name stands in the list next to it: from below if that is further
//! down than the last one, and otherwise from above. So one always knows which way one has gone.

use iced::advanced::layout::{Layout, Limits, Node};
use iced::advanced::widget::{Operation, Tree, Widget, tree};
use iced::advanced::{Clipboard, Renderer as _, Shell, mouse, overlay, renderer};
use iced::{Event, Length, Rectangle, Size, Theme, Vector, window};

use super::Element;
use super::motion::{GLIDE, Pace, Spring};
use crate::render::Renderer;

/// How far it still has to go when it can be seen first.
const WAY: f32 = 48.0;

/// One of several pages.
pub(crate) struct Turn<'a, Message> {
    content: Element<'a, Message>,
    place: usize,
}

impl<'a, Message> Turn<'a, Message> {
    /// `place` is where its name stands in the list.
    pub(crate) fn new(content: impl Into<Element<'a, Message>>, place: usize) -> Self {
        Self {
            content: content.into(),
            place,
        }
    }
}

struct State {
    place: usize,
    /// How far it is from where it belongs.
    shift: Spring,
    pace: Pace,
}

impl State {
    /// Another page is shown now, or still the same.
    fn turn(&mut self, place: usize) {
        if place != self.place {
            // Whoever goes on before it has arrived sees it go on from there.
            let way = if place > self.place { WAY } else { -WAY };
            self.shift.jump(0.0);
            self.shift.displace(way);
            self.place = place;
        }
    }
}

impl<Message> Widget<Message, Theme, Renderer> for Turn<'_, Message> {
    fn tag(&self) -> tree::Tag {
        tree::Tag::of::<State>()
    }

    fn state(&self) -> tree::State {
        tree::State::new(State {
            place: self.place,
            shift: Spring::at(0.0, GLIDE),
            pace: Pace::default(),
        })
    }

    fn children(&self) -> Vec<Tree> {
        vec![Tree::new(&self.content)]
    }

    fn diff(&self, tree: &mut Tree) {
        tree.state.downcast_mut::<State>().turn(self.place);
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
        let state = tree.state.downcast_mut::<State>();
        if let Event::Window(window::Event::RedrawRequested(now)) = event {
            if state.shift.is_moving() {
                state.shift.step(state.pace.tick(*now));
                shell.request_redraw();
            } else {
                state.pace.rest();
            }
        }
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
        let shift = tree.state.downcast_ref::<State>().shift.value().round();
        let shift = Vector::new(0.0, shift);
        let draw = |renderer: &mut Renderer, viewport: &Rectangle| {
            self.content.as_widget().draw(
                &tree.children[0],
                renderer,
                theme,
                style,
                layout.child(0),
                cursor,
                viewport,
            );
        };
        if shift == Vector::ZERO {
            draw(renderer, viewport);
        } else if let Some(clip) = layout.bounds().intersection(viewport) {
            // It stays within its place.
            renderer.with_layer(clip, |renderer| {
                renderer.with_translation(shift, |renderer| draw(renderer, &(clip - shift)));
            });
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
        self.content.as_widget_mut().overlay(
            &mut tree.children[0],
            layout.child(0),
            renderer,
            viewport,
            translation,
        )
    }
}

impl<'a, Message: 'a> From<Turn<'a, Message>> for Element<'a, Message> {
    fn from(turn: Turn<'a, Message>) -> Self {
        Self::new(turn)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn it_comes_from_where_its_name_is() {
        let mut state = State {
            place: 3,
            shift: Spring::at(0.0, GLIDE),
            pace: Pace::default(),
        };
        state.turn(3);
        assert!(!state.shift.is_moving());
        state.turn(5);
        assert!(state.shift.value() > 0.0 && state.shift.is_moving());
        state.turn(1);
        assert!(state.shift.value() < 0.0);
        for _ in 0..60 {
            state.shift.step(1.0 / 60.0);
        }
        assert!(!state.shift.is_moving() && state.shift.value().abs() < f32::EPSILON);
    }
}
