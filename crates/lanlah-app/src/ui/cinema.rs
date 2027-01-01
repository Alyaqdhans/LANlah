//! A show or a film that fills everything.
//!
//! Nothing else is there, until the pointer moves. A moment later, the pointer
//! and what it was needed for are gone again.

use std::sync::Arc;
use std::time::Duration;

use iced::advanced::layout::{self, Layout};
use iced::advanced::widget::{Operation, Tree, Widget, tree};
use iced::advanced::{Clipboard, Renderer as _, Shell, mouse, overlay, renderer};
use iced::keyboard::key::Named;
use iced::keyboard::{self, Key};
use iced::time::Instant;
use iced::{Color, Event, Length, Point, Rectangle, Size, Theme, Vector, window};
use lanlah_engine::{Screening, Viewer};

use super::reel::{self, STEP};
use super::screens::Touch;
use super::{Element, Ui, film};
use crate::render::Renderer;

/// How long the controls stay after the pointer has moved.
const LINGER: Duration = Duration::from_millis(2200);
/// Distance of the controls from the edges.
const MARGIN: f32 = 24.0;

/// What is shown.
enum Picture {
    Show(Arc<Viewer>),
    Film(Arc<Screening>),
}

impl Picture {
    fn shape(&self) -> lanlah_engine::Size {
        match self {
            Self::Show(viewer) => film::shape(viewer),
            Self::Film(screening) => {
                let contents = screening.state().contents;
                let shown = contents.and_then(|contents| contents.shown());
                shown.map_or(film::USUAL, |(width, height)| {
                    lanlah_engine::Size::new(width, height)
                })
            }
        }
    }

    fn draw(&self, renderer: &mut Renderer, place: Rectangle, key: u64) {
        match self {
            Self::Show(viewer) => {
                film::show(renderer, place, key, viewer, false);
            }
            Self::Film(screening) => {
                if let Some(picture) = screening.picture() {
                    film::project(renderer, place, key, picture);
                }
            }
        }
    }
}

/// What somebody does with it.
enum Deed {
    /// It is seen now.
    Look,
    /// It was pressed.
    Press,
    /// It should not fill everything any more.
    Fill,
    /// It should not be heard any more, or again.
    Silence,
}

/// A show or a film that fills everything.
pub(crate) struct Cinema<'a, Message> {
    key: u64,
    picture: Picture,
    /// Appears while the pointer moves: something where reading starts, and
    /// something where it ends. A single one is as wide as there is room.
    controls: Vec<Element<'a, Message>>,
    density: f32,
    on_deed: Box<dyn Fn(Deed) -> Option<Message> + 'a>,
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
            picture: Picture::Show(viewer),
            controls: controls.into(),
            density,
            on_deed: Box::new(move |deed| match deed {
                Deed::Look => Some(on_touch(Touch::Look {
                    key,
                    is_large: true,
                })),
                Deed::Fill => Some(on_touch(Touch::Fill(key))),
                // Nobody can stop a show that somebody else makes.
                Deed::Press | Deed::Silence => None,
            }),
            rtl: ui.rtl(),
        }
    }

    /// A film, with everything that can be done with it in one place.
    pub(crate) fn of_film(
        key: u64,
        screening: Arc<Screening>,
        panel: Element<'a, Message>,
        density: f32,
        on_touch: impl Fn(reel::Touch) -> Message + 'a,
    ) -> Self {
        Self {
            key,
            picture: Picture::Film(screening),
            controls: vec![panel],
            density,
            on_deed: Box::new(move |deed| match deed {
                Deed::Look => None,
                Deed::Press => Some(on_touch(reel::Touch::Toggle)),
                Deed::Fill => Some(on_touch(reel::Touch::Fill)),
                Deed::Silence => Some(on_touch(reel::Touch::Silence)),
            }),
            rtl: false,
        }
    }

    /// Whether the controls are there although nobody moves the pointer.
    fn rests(&self) -> bool {
        match &self.picture {
            Picture::Show(_) => false,
            Picture::Film(screening) => !screening.state().is_playing,
        }
    }

    /// What a key does with a film. Returns whether it does anything.
    fn press_key(&self, key: &Key, shell: &mut Shell<'_, Message>) -> bool {
        let Picture::Film(screening) = &self.picture else {
            return false;
        };
        let skip = |by: i64| {
            let time = screening.state().time + by;
            screening.go(time.max(0));
        };
        let deed = match key.as_ref() {
            Key::Named(Named::Space) | Key::Character("k") => Deed::Press,
            Key::Character("f") => Deed::Fill,
            Key::Character("m") => Deed::Silence,
            Key::Named(Named::ArrowLeft) => {
                skip(-STEP);
                return true;
            }
            Key::Named(Named::ArrowRight) => {
                skip(STEP);
                return true;
            }
            Key::Named(Named::Home) => {
                screening.go(0);
                return true;
            }
            _ => return false,
        };
        if let Some(message) = (self.on_deed)(deed) {
            shell.publish(message);
        }
        true
    }

    /// The largest place in the middle that has the shape of what is shown.
    fn place(&self, bounds: Rectangle) -> Rectangle {
        let size = film::fit(self.picture.shape(), bounds.size(), self.density);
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
        let is_wide = self.controls.len() == 1;
        let inner = Size::new((size.width - 2.0 * MARGIN).max(0.0), size.height);
        let room = layout::Limits::new(Size::ZERO, if is_wide { inner } else { size });
        let trees = self.controls.iter_mut().zip(&mut tree.children);
        let nodes = trees
            .enumerate()
            .map(|(index, (control, tree))| {
                let node = control.as_widget_mut().layout(tree, renderer, &room);
                let own = node.size();
                let x = if (index == 0) == self.rtl && !is_wide {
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
        if let Event::Mouse(mouse::Event::CursorMoved { position }) = event {
            // Some systems report movement when a window appears.
            let moved = state.moved;
            if moved.is_none_or(|(_, at)| at.distance(*position) > 2.0) {
                state.moved = Some((Instant::now(), *position));
                if !std::mem::replace(&mut state.is_awake, true) {
                    shell.request_redraw();
                }
            }
        }
        if state.is_awake || self.rests() || matches!(event, Event::Window(_)) {
            let trees = self.controls.iter_mut().zip(children);
            for ((control, tree), layout) in trees.zip(layout.children()) {
                control.as_widget_mut().update(
                    tree, event, layout, cursor, renderer, clipboard, shell, viewport,
                );
            }
        }
        match event {
            Event::Keyboard(keyboard::Event::KeyPressed { key, modifiers, .. })
                if modifiers.is_empty() && !shell.is_event_captured() =>
            {
                if self.press_key(key, shell) {
                    shell.capture_event();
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
                // The second press takes back what the first one has done.
                let is_double = click.kind() == mouse::click::Kind::Double;
                let deeds = [Some(Deed::Press), is_double.then_some(Deed::Fill)];
                for deed in deeds.into_iter().flatten() {
                    if let Some(message) = (self.on_deed)(deed) {
                        shell.publish(message);
                    }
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
                if !std::mem::replace(&mut state.is_told, true)
                    && let Some(message) = (self.on_deed)(Deed::Look)
                {
                    shell.publish(message);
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
        if !tree.state.downcast_ref::<State>().is_awake && !self.rests() {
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
        self.picture.draw(renderer, self.place(bounds), self.key);
        if !tree.state.downcast_ref::<State>().is_awake && !self.rests() {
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
