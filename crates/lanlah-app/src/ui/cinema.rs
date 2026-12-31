//! A show that fills everything.
//!
//! Nothing else is there, until the pointer moves. A moment later, the pointer
//! and what it was needed for are gone again.

use std::sync::Arc;
use std::time::Duration;

use iced::advanced::layout::{self, Layout};
use iced::advanced::widget::{Operation, Tree, Widget, tree};
use iced::advanced::{Clipboard, Renderer as _, Shell, mouse, overlay, renderer};
use iced::time::Instant;
use iced::{Color, Event, Length, Point, Rectangle, Size, Theme, Vector, window};
use lanlah_engine::Viewer;

use super::film;
use super::screens::Touch;
use super::{Element, Ui};
use crate::render::Renderer;

/// How long the controls stay after the pointer has moved.
const LINGER: Duration = Duration::from_millis(2200);
/// Distance of the controls from the edges.
const MARGIN: f32 = 24.0;

/// A show that fills everything.
pub(crate) struct Cinema<'a, Message> {
    key: u64,
    viewer: Arc<Viewer>,
    /// Appears while the pointer moves: something where reading starts, and
    /// something where it ends.
    controls: [Element<'a, Message>; 2],
    density: f32,
    on_touch: Box<dyn Fn(Touch) -> Message + 'a>,
    rtl: bool,
}

impl<'a, Message> Cinema<'a, Message> {
    pub(crate) fn new(
        ui: &Ui,
        key: u64,
        viewer: Arc<Viewer>,
        controls: [Element<'a, Message>; 2],
        density: f32,
        on_touch: impl Fn(Touch) -> Message + 'a,
    ) -> Self {
        Self {
            key,
            viewer,
            controls,
            density,
            on_touch: Box::new(on_touch),
            rtl: ui.rtl(),
        }
    }

    /// The largest place in the middle that has the shape of what is shown.
    fn place(&self, bounds: Rectangle) -> Rectangle {
        let size = film::fit(film::shape(&self.viewer), bounds.size(), self.density);
        // A black line of a pixel at the edge looks like a mistake. Nobody sees that a picture is a
        // pixel wider than it should be.
        let fill = |own: f32, room: f32| {
            let is_close = (room - own) * self.density < 2.5;
            if is_close { room } else { own }
        };
        let size = Size::new(
            fill(size.width, bounds.width),
            fill(size.height, bounds.height),
        );
        let corner = Point::new(
            bounds.x + (bounds.width - size.width) / 2.0,
            bounds.y + (bounds.height - size.height) / 2.0,
        );
        film::snap(Rectangle::new(corner, size), self.density)
    }
}

#[derive(Default)]
struct State {
    /// When the pointer moved last, and where it was.
    moved: Option<(Instant, Point)>,
    is_awake: bool,
    /// Whether others know that somebody looks at it closely.
    is_told: bool,
    last_click: Option<mouse::Click>,
}

impl<Message> Widget<Message, Theme, Renderer> for Cinema<'_, Message> {
    fn tag(&self) -> tree::Tag {
        tree::Tag::of::<State>()
    }

    fn state(&self) -> tree::State {
        tree::State::new(State::default())
    }

    fn children(&self) -> Vec<Tree> {
        self.controls.iter().map(Tree::new).collect()
    }

    fn diff(&self, tree: &mut Tree) {
        tree.diff_children(&self.controls);
    }

    fn size(&self) -> Size<Length> {
        Size::new(Length::Fill, Length::Fill)
    }

    fn layout(
        &mut self,
        tree: &mut Tree,
        renderer: &Renderer,
        limits: &layout::Limits,
    ) -> layout::Node {
        let size = limits.max();
        let room = layout::Limits::new(Size::ZERO, size);
        let trees = self.controls.iter_mut().zip(&mut tree.children);
        let nodes = trees
            .enumerate()
            .map(|(index, (control, tree))| {
                let node = control.as_widget_mut().layout(tree, renderer, &room);
                let own = node.size();
                let x = if (index == 0) == self.rtl {
                    size.width - own.width - MARGIN
                } else {
                    MARGIN
                };
                node.move_to(Point::new(x, size.height - own.height - MARGIN))
            })
            .collect();
        layout::Node::with_children(size, nodes)
    }

    fn operate(
        &mut self,
        tree: &mut Tree,
        layout: Layout<'_>,
        renderer: &Renderer,
        operation: &mut dyn Operation,
    ) {
        operation.container(None, layout.bounds());
        operation.traverse(&mut |operation| {
            let trees = self.controls.iter_mut().zip(&mut tree.children);
            for ((control, tree), layout) in trees.zip(layout.children()) {
                control
                    .as_widget_mut()
                    .operate(tree, layout, renderer, operation);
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
        let Tree {
            state, children, ..
        } = tree;
        let state = state.downcast_mut::<State>();
        let bounds = layout.bounds();
        if state.is_awake || matches!(event, Event::Window(_)) {
            let trees = self.controls.iter_mut().zip(children);
            for ((control, tree), layout) in trees.zip(layout.children()) {
                control.as_widget_mut().update(
                    tree, event, layout, cursor, renderer, clipboard, shell, viewport,
                );
            }
        }
        match event {
            Event::Mouse(mouse::Event::CursorMoved { position }) => {
                // Some systems report movement when a window appears.
                let has_moved = state
                    .moved
                    .is_none_or(|(_, at)| at.distance(*position) > 2.0);
                if has_moved {
                    state.moved = Some((Instant::now(), *position));
                    if !std::mem::replace(&mut state.is_awake, true) {
                        shell.request_redraw();
                    }
                }
            }
            Event::Mouse(mouse::Event::ButtonPressed(mouse::Button::Left))
                if !shell.is_event_captured() =>
            {
                let Some(at) = cursor.position_over(bounds) else {
                    return;
                };
                let click = mouse::Click::new(at, mouse::Button::Left, state.last_click);
                state.last_click = Some(click);
                if click.kind() == mouse::click::Kind::Double {
                    shell.publish((self.on_touch)(Touch::Fill(self.key)));
                }
                shell.capture_event();
            }
            Event::Window(window::Event::RedrawRequested(now)) => {
                if let Some((moved, _)) = state.moved.filter(|_| state.is_awake) {
                    // Nobody loses a button they are about to press.
                    let is_needed = layout
                        .children()
                        .any(|control| cursor.is_over(control.bounds()));
                    if now.saturating_duration_since(moved) < LINGER || is_needed {
                        shell.request_redraw_at(*now + LINGER / 4);
                    } else {
                        state.is_awake = false;
                        shell.request_redraw();
                    }
                }
                if !std::mem::replace(&mut state.is_told, true) {
                    let (key, is_large) = (self.key, true);
                    shell.publish((self.on_touch)(Touch::Look { key, is_large }));
                }
            }
            _ => {}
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
        if !tree.state.downcast_ref::<State>().is_awake {
            return mouse::Interaction::Hidden;
        }
        let trees = self.controls.iter().zip(&tree.children);
        trees
            .zip(layout.children())
            .map(|((control, tree), layout)| {
                control
                    .as_widget()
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
        let bounds = layout.bounds();
        renderer.fill_quad(
            renderer::Quad {
                bounds,
                ..renderer::Quad::default()
            },
            Color::BLACK,
        );
        film::show(renderer, self.place(bounds), self.key, &self.viewer, false);
        if !tree.state.downcast_ref::<State>().is_awake {
            return;
        }
        renderer.with_layer(bounds, |renderer| {
            let trees = self.controls.iter().zip(&tree.children);
            for ((control, tree), layout) in trees.zip(layout.children()) {
                control
                    .as_widget()
                    .draw(tree, renderer, theme, style, layout, cursor, viewport);
            }
        });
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
            &mut self.controls,
            tree,
            layout,
            renderer,
            viewport,
            translation,
        )
    }
}

impl<'a, Message: 'a> From<Cinema<'a, Message>> for Element<'a, Message> {
    fn from(cinema: Cinema<'a, Message>) -> Self {
        Self::new(cinema)
    }
}
