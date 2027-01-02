//! Two things to press that belong together, such as a button and the arrow that opens its menu.
//!
//! When the pointer comes to one of them, both light up. So one sees what belongs to what, and the one
//! under the pointer is a little brighter.

use iced::advanced::layout::{Layout, Limits, Node};
use iced::advanced::widget::{Operation, Tree, Widget, tree};
use iced::advanced::{Clipboard, Renderer as _, Shell, mouse, overlay, renderer};
use iced::{Color, Event, Length, Rectangle, Size, Theme, Vector, window};

use super::Element;
use super::motion::{PRESS, Pace, Spring};
use crate::render::Renderer;

/// Something on a surface that appears below all of it.
pub(crate) struct Twin<'a, Message> {
    content: Element<'a, Message>,
    surface: Color,
    /// Whether it is lit without the pointer as well, because its menu is open.
    is_on: bool,
}

impl<'a, Message> Twin<'a, Message> {
    pub(crate) fn new(content: impl Into<Element<'a, Message>>, surface: Color) -> Self {
        Self {
            content: content.into(),
            surface,
            is_on: false,
        }
    }

    pub(crate) const fn lit(mut self, is_on: bool) -> Self {
        self.is_on = is_on;
        self
    }
}

struct State {
    /// How much of the surface is there, from 0 to 1.
    glow: Spring,
    pace: Pace,
}

impl<Message> Widget<Message, Theme, Renderer> for Twin<'_, Message> {
    fn tag(&self) -> tree::Tag {
        tree::Tag::of::<State>()
    }

    fn state(&self) -> tree::State {
        tree::State::new(State {
            glow: Spring::at(0.0, PRESS),
            pace: Pace::resting(),
        })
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
        let state = tree.state.downcast_mut::<State>();
        let is_lit = self.is_on || cursor.is_over(layout.bounds());
        state.glow.aim(if is_lit { 1.0 } else { 0.0 });
        if !state.glow.is_moving() {
            state.pace.rest();
            return;
        }
        if let Event::Window(window::Event::RedrawRequested(now)) = event {
            state.glow.step(state.pace.tick(*now));
        }
        shell.request_redraw();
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
        let glow = tree.state.downcast_ref::<State>().glow.value();
        if glow > 0.01 {
            let surface = renderer::Quad {
                bounds: layout.bounds(),
                ..renderer::Quad::default()
            };
            renderer.fill_quad(surface, self.surface.scale_alpha(glow.min(1.0)));
        }
        let content = self.content.as_widget();
        let (tree, layout) = (&tree.children[0], layout.child(0));
        content.draw(tree, renderer, theme, style, layout, cursor, viewport);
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

impl<'a, Message: 'a> From<Twin<'a, Message>> for Element<'a, Message> {
    fn from(twin: Twin<'a, Message>) -> Self {
        Self::new(twin)
    }
}
