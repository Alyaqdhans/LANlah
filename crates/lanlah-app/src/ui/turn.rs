//! A page that takes the place of another one.
//!
//! It comes from where its name stands in the list next to it: from below if that is further
//! down than the last one, and otherwise from above. So one always knows which way one has gone.
//! It becomes clear on the way, instead of being there all of a sudden.

use std::hash::Hash;

use iced::advanced::layout::{Layout, Limits, Node};
use iced::advanced::widget::{Operation, Tree, Widget, tree};
use iced::advanced::{Clipboard, Renderer as _, Shell, mouse, overlay, renderer};
use iced::{Color, Event, Length, Rectangle, Size, Theme, Vector, window};

use super::list::{Key, key_of};
use super::motion::{GLIDE, Pace, Spring};
use super::{Element, Ui};
use crate::render::Renderer;

/// How far it still has to go when it can be seen first.
const WAY: f32 = 48.0;

/// One of several pages.
pub(crate) struct Turn<'a, Message> {
    content: Element<'a, Message>,
    key: Key,
    place: usize,
    way: f32,
    arrives: bool,
    sheet: Color,
}

impl<'a, Message> Turn<'a, Message> {
    /// `key` says which page it is, and `place` where its name stands in the list.
    pub(crate) fn new(
        ui: &Ui,
        content: impl Into<Element<'a, Message>>,
        key: impl Hash,
        place: usize,
    ) -> Self {
        Self {
            content: content.into(),
            key: key_of(key),
            place,
            way: WAY,
            arrives: false,
            sheet: ui.colors.sheet,
        }
    }

    /// It has come from below as well if something else was there before, and not a page.
    pub(crate) const fn arriving(mut self) -> Self {
        self.arrives = true;
        self
    }

    /// It stays where it is, because people in it stand on the line.
    pub(crate) const fn still(mut self) -> Self {
        self.way = 0.0;
        self
    }

    /// Says what is behind it, unless that is the sheet of the window.
    pub(crate) const fn on(mut self, sheet: Color) -> Self {
        self.sheet = sheet;
        self
    }
}

struct State {
    key: Key,
    place: usize,
    /// How much of its way is left: 1 for a page from below, and -1 for one from above.
    left: Spring,
    pace: Pace,
}

impl State {
    fn new(key: Key, place: usize, arrives: bool) -> Self {
        let mut left = Spring::at(0.0, GLIDE);
        if arrives {
            left.displace(1.0);
        }
        Self {
            key,
            place,
            left,
            pace: Pace::default(),
        }
    }

    /// Another page is shown now, or still the same. Says whether it is another one.
    fn turn(&mut self, key: Key, place: usize) -> bool {
        let before = std::mem::replace(&mut self.place, place);
        let is_new = std::mem::replace(&mut self.key, key) != key;
        if is_new {
            // Whoever goes on before it has arrived sees it go on from there.
            self.left.jump(0.0);
            self.left.displace(if place >= before { 1.0 } else { -1.0 });
        }
        is_new
    }

    /// How much of the sheet still lies above it.
    fn haze(&self) -> f32 {
        self.left.value().abs().min(1.0)
    }
}

impl<Message> Widget<Message, Theme, Renderer> for Turn<'_, Message> {
    fn tag(&self) -> tree::Tag {
        tree::Tag::of::<State>()
    }

    fn state(&self) -> tree::State {
        tree::State::new(State::new(self.key, self.place, self.arrives))
    }

    fn children(&self) -> Vec<Tree> {
        vec![Tree::new(&self.content)]
    }

    fn diff(&self, tree: &mut Tree) {
        let state = tree.state.downcast_mut::<State>();
        if state.turn(self.key, self.place) {
            // Nothing in it is the same as in the last one, even if it looks like that.
            tree.children = self.children();
        } else {
            tree.diff_children(std::slice::from_ref(&self.content));
        }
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
            if state.left.is_moving() {
                state.left.step(state.pace.tick(*now));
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
        let state = tree.state.downcast_ref::<State>();
        let shift = Vector::new(0.0, (state.left.value() * self.way).round());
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
        if !state.left.is_moving() {
            draw(renderer, viewport);
        } else if let Some(clip) = layout.bounds().intersection(viewport) {
            // It stays within its place.
            renderer.with_layer(clip, |renderer| {
                renderer.with_translation(shift, |renderer| draw(renderer, &(clip - shift)));
            });
            // Texts are in front of everything else that is in the same layer.
            renderer.with_layer(clip, |renderer| {
                let haze = renderer::Quad {
                    bounds: clip,
                    ..renderer::Quad::default()
                };
                renderer.fill_quad(haze, self.sheet.scale_alpha(state.haze()));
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
        let mut state = State::new(30, 3, false);
        assert!(!state.turn(30, 3) && !state.left.is_moving());
        assert!(state.turn(50, 5));
        assert!(state.left.value() > 0.0 && state.left.is_moving());
        assert!(state.turn(10, 1));
        assert!(state.left.value() < 0.0);
        for _ in 0..60 {
            state.left.step(1.0 / 60.0);
        }
        assert!(!state.left.is_moving() && state.haze() < f32::EPSILON);
        // Its name can go somewhere else without it.
        assert!(!state.turn(10, 7) && !state.left.is_moving());
        assert!(state.turn(20, 6) && state.left.value() < 0.0);
        // The first one of all is only on its way if something else was there before.
        assert!(!State::new(1, 1, false).left.is_moving());
        assert!(State::new(1, 1, true).left.is_moving());
    }
}
