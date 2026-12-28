//! Saves drawing.
//!
//! While somebody shows something, every window is asked for a new picture many times
//! a second, also those that have nothing to do with it. To draw all of them takes
//! power, and on a slow computer the window that does show something has to wait for
//! the others. So the outermost widget of a window keeps track of whether anything can
//! have changed. When it has not, what is on the screen stays there.

use std::cell::{Cell, RefCell};
use std::sync::Arc;
use std::time::{Duration, Instant};

use iced::advanced::layout::{Layout, Limits, Node};
use iced::advanced::widget::tree::{self, Tree};
use iced::advanced::widget::{Operation, Widget};
use iced::advanced::{Clipboard, Shell, mouse, overlay, renderer};
use iced::window::{self, RedrawRequest};
use iced::{Event, Length, Rectangle, Size, Theme, Vector};
use lanlah_engine::Planes;

use super::{Element, film, opening};
use crate::render::{self, Renderer};

/// A window is drawn after this time in any case. Not every system remembers what a
/// window looked like after another one has covered it.
const REST: Duration = Duration::from_millis(200);

/// The outermost widget of a window.
pub(crate) struct Easel<'a, Message> {
    content: Element<'a, Message>,
    /// Whether a line can draw the window when it opens.
    is_main: bool,
}

impl<'a, Message> Easel<'a, Message> {
    pub(crate) const fn new(content: Element<'a, Message>, is_main: bool) -> Self {
        Self { content, is_main }
    }
}

#[derive(Default)]
struct State {
    /// Whether anything can look different from the last time.
    has_changed: Cell<bool>,
    /// When something wants to be drawn again.
    due: Option<Instant>,
    /// The counters of other threads.
    calls: render::Calls,
    /// The pictures of shows in the window.
    pictures: RefCell<Vec<Arc<Planes>>>,
    drawn: Cell<Option<Instant>>,
}

impl State {
    /// Whether the window has to be drawn, now that it is known what shows look like.
    fn is_due(&self, pictures: &[Arc<Planes>], renderer: &Renderer) -> bool {
        // Whoever shows something is asked again and again until somebody can see it.
        if !pictures.is_empty() && renderer.is_hidden() {
            return self.has_changed.get();
        }
        let before = self.pictures.borrow();
        let is_same = before.len() == pictures.len()
            && before.iter().zip(pictures).all(|(a, b)| Arc::ptr_eq(a, b));
        let is_recent = |drawn: Instant| drawn.elapsed() < REST;
        !is_same || self.has_changed.get() || !self.drawn.get().is_some_and(is_recent)
    }
}

impl<Message> Widget<Message, Theme, Renderer> for Easel<'_, Message> {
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
        tree.state.downcast_mut::<State>().has_changed.set(true);
        tree.diff_children(std::slice::from_ref(&self.content));
    }

    fn size(&self) -> Size<Length> {
        self.content.as_widget().size()
    }

    fn layout(&mut self, tree: &mut Tree, renderer: &Renderer, limits: &Limits) -> Node {
        tree.state.downcast_mut::<State>().has_changed.set(true);
        self.content
            .as_widget_mut()
            .layout(&mut tree.children[0], renderer, limits)
    }

    fn operate(
        &mut self,
        tree: &mut Tree,
        layout: Layout<'_>,
        renderer: &Renderer,
        operation: &mut dyn Operation,
    ) {
        // Whatever it is, it can move the focus or a list.
        tree.state.downcast_mut::<State>().has_changed.set(true);
        self.content
            .as_widget_mut()
            .operate(&mut tree.children[0], layout, renderer, operation);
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
        if self.is_main && opening::heed(event, shell) {
            state.has_changed.set(true);
            return;
        }
        let redraw = match event {
            Event::Window(window::Event::RedrawRequested(now)) => {
                render::begin();
                let is_time = state.due.take_if(|due| *due <= *now).is_some();
                if is_time || !state.calls.are_only_pictures() {
                    state.has_changed.set(true);
                }
                Some(*now)
            }
            Event::Window(_) => {
                state.has_changed.set(true);
                None
            }
            _ => None,
        };
        self.content.as_widget_mut().update(
            &mut children[0],
            event,
            layout,
            cursor,
            renderer,
            clipboard,
            shell,
            viewport,
        );
        if self.is_main && redraw.is_some() {
            opening::check(shell);
        }
        if !shell.is_empty() || shell.is_layout_invalid() || shell.are_widgets_invalid() {
            state.has_changed.set(true);
        }
        match (shell.redraw_request(), redraw) {
            (RedrawRequest::Wait, _) => {}
            (RedrawRequest::At(time), _) => {
                state.due = Some(state.due.map_or(time, |due| due.min(time)));
            }
            // This is about the next time, and not about this one.
            (RedrawRequest::NextFrame, Some(now)) => state.due = Some(now),
            (RedrawRequest::NextFrame, None) => state.has_changed.set(true),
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
        let content = self.content.as_widget();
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
        // What another window has shown does not matter here.
        drop(film::projected());
        let content = self.content.as_widget();
        content.draw(
            &tree.children[0],
            renderer,
            theme,
            style,
            layout,
            cursor,
            viewport,
        );
        let state = tree.state.downcast_ref::<State>();
        let pictures = film::projected();
        if state.is_due(&pictures, renderer) {
            state.pictures.replace(pictures);
            state.has_changed.set(false);
            state.drawn.set(Some(Instant::now()));
        } else {
            render::keep();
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
        let Tree {
            state, children, ..
        } = tree;
        let content = self.content.as_widget_mut();
        let overlay = content.overlay(&mut children[0], layout, renderer, viewport, translation);
        if overlay.is_some() {
            // Nothing that happens in there is heard of here.
            state.downcast_mut::<State>().has_changed.set(true);
        }
        overlay
    }
}

impl<'a, Message: 'a> From<Easel<'a, Message>> for Element<'a, Message> {
    fn from(easel: Easel<'a, Message>) -> Self {
        Self::new(easel)
    }
}
