//! The one thing to do next: a solid block at the end of the line.
//!
//! It is not there until it can be used. Then the line swells into it, and it
//! sinks back when there is nothing to do any more.

use iced::advanced::layout::{self, Layout};
use iced::advanced::widget::{Operation, Tree, Widget, tree};
use iced::advanced::{Clipboard, Renderer as _, Shell, mouse, renderer};
use iced::{Alignment, Color, Event, Length, Padding, Point, Rectangle, Size, Theme, window};

use super::motion::{GLIDE, Pace, Spring, is_allowed};
use super::steer::{self, Kind};
use super::theme::mix;
use super::{Element, Ui};
use crate::render::Renderer;

/// Height of blocks.
pub(crate) const HEIGHT: f32 = 48.0;

/// A label or icon that becomes a solid block when it can be pressed.
pub(crate) struct Block<'a, Message> {
    content: Element<'a, Message>,
    width: Length,
    height: f32,
    padding: f32,
    fill: Color,
    /// Colour of the content on the block, and while there is none.
    text: (Color, Color),
    ink: Color,
    on_press: Option<Message>,
    /// Whether it swells even if it can be pressed as soon as it appears.
    swells: bool,
    /// How much of it stands there, no matter whether it can be pressed.
    grown: Option<f32>,
}

impl<'a, Message> Block<'a, Message> {
    /// Wraps `content`, which should inherit its colour. Without a message there
    /// is no block.
    pub(crate) fn new(
        ui: &Ui,
        content: impl Into<Element<'a, Message>>,
        on_press: Option<Message>,
    ) -> Self {
        Self {
            content: content.into(),
            width: Length::Shrink,
            height: HEIGHT,
            padding: 24.0,
            fill: ui.colors.line,
            text: (ui.colors.on_line, ui.colors.muted),
            ink: ui.colors.ink,
            on_press,
            swells: false,
            grown: None,
        }
    }

    /// Lets only so much of it stand on the line, from 0 to 1, for instance while time passes
    /// until something can be done.
    pub(crate) const fn grown(mut self, share: f32) -> Self {
        self.grown = Some(share);
        self
    }

    /// How much of it should be there.
    fn target(&self) -> f32 {
        let usual = if self.on_press.is_some() { 1.0 } else { 0.0 };
        self.grown.unwrap_or(usual)
    }

    /// Lets it swell out of the line when it appears, because it has not been there before.
    pub(crate) const fn swelling(mut self) -> Self {
        self.swells = true;
        self
    }

    /// Changes the size and leaves out the space at the sides.
    pub(crate) fn sized(mut self, width: f32, height: f32) -> Self {
        self.width = Length::Fixed(width);
        self.height = height;
        self.padding = 0.0;
        self
    }

    /// Changes the colour of the block.
    pub(crate) fn fill(mut self, color: Color) -> Self {
        self.fill = color;
        self
    }
}

struct State {
    /// How much of the block is there.
    rise: Spring,
    pace: Pace,
    hovered: bool,
    pressed: bool,
}

impl<Message: Clone> Widget<Message, Theme, Renderer> for Block<'_, Message> {
    fn tag(&self) -> tree::Tag {
        tree::Tag::of::<State>()
    }

    fn state(&self) -> tree::State {
        // Whatever can be done when a page appears is there at once.
        let swells = self.swells && is_allowed();
        let share = if swells { 0.0 } else { self.target() };
        tree::State::new(State {
            rise: Spring::at(share, GLIDE),
            pace: Pace::default(),
            hovered: false,
            pressed: false,
        })
    }

    fn children(&self) -> Vec<Tree> {
        vec![Tree::new(&self.content)]
    }

    fn diff(&self, tree: &mut Tree) {
        tree.diff_children(std::slice::from_ref(&self.content));
    }

    fn size(&self) -> Size<Length> {
        Size::new(self.width, Length::Fixed(self.height))
    }

    fn layout(
        &mut self,
        tree: &mut Tree,
        renderer: &Renderer,
        limits: &layout::Limits,
    ) -> layout::Node {
        layout::positioned(
            limits,
            self.width,
            Length::Fixed(self.height),
            Padding::from([0.0, self.padding]),
            |limits| {
                let content = self.content.as_widget_mut();
                content.layout(&mut tree.children[0], renderer, &limits.loose())
            },
            |content, size| content.align(Alignment::Center, Alignment::Center, size),
        )
    }

    fn operate(
        &mut self,
        tree: &mut Tree,
        layout: Layout<'_>,
        renderer: &Renderer,
        operation: &mut dyn Operation,
    ) {
        if self.on_press.is_some() {
            steer::stop(operation, layout.bounds(), Kind::Press);
        }
        let content = self.content.as_widget_mut();
        content.operate(&mut tree.children[0], layout.child(0), renderer, operation);
    }

    fn update(
        &mut self,
        tree: &mut Tree,
        event: &Event,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        _renderer: &Renderer,
        _clipboard: &mut dyn Clipboard,
        shell: &mut Shell<'_, Message>,
        _viewport: &Rectangle,
    ) {
        let state = tree.state.downcast_mut::<State>();
        let is_over = cursor.is_over(layout.bounds());
        if is_over != state.hovered {
            state.hovered = is_over;
            shell.request_redraw();
        }
        match event {
            _ if shell.is_event_captured() => {}
            Event::Mouse(mouse::Event::ButtonPressed(mouse::Button::Left))
                if is_over && self.on_press.is_some() =>
            {
                state.pressed = true;
                shell.capture_event();
                shell.request_redraw();
            }
            Event::Mouse(mouse::Event::ButtonReleased(mouse::Button::Left)) if state.pressed => {
                state.pressed = false;
                if is_over && let Some(message) = &self.on_press {
                    shell.publish(message.clone());
                }
                shell.capture_event();
                shell.request_redraw();
            }
            Event::Window(window::Event::RedrawRequested(now)) => {
                state.rise.aim(self.target());
                if state.rise.is_moving() {
                    state.rise.step(state.pace.tick(*now));
                    shell.request_redraw();
                } else {
                    state.pace.rest();
                }
            }
            _ => {}
        }
    }

    fn mouse_interaction(
        &self,
        _tree: &Tree,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        _viewport: &Rectangle,
        _renderer: &Renderer,
    ) -> mouse::Interaction {
        if self.on_press.is_some() && cursor.is_over(layout.bounds()) {
            mouse::Interaction::Pointer
        } else {
            mouse::Interaction::None
        }
    }

    fn draw(
        &self,
        tree: &Tree,
        renderer: &mut Renderer,
        theme: &Theme,
        _style: &renderer::Style,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        viewport: &Rectangle,
    ) {
        let state = tree.state.downcast_ref::<State>();
        let bounds = layout.bounds();
        let share = state.rise.value();
        if share > 0.01 {
            let height = bounds.height * share;
            let tint = match (state.hovered, state.pressed) {
                (true, true) => 0.17,
                (true, false) if self.on_press.is_some() => 0.09,
                _ => 0.0,
            };
            renderer.fill_quad(
                renderer::Quad {
                    bounds: Rectangle::new(
                        Point::new(bounds.x, bounds.y + bounds.height - height),
                        Size::new(bounds.width, height),
                    ),
                    ..renderer::Quad::default()
                },
                mix(self.fill, self.ink, tint),
            );
        }
        let write = |renderer: &mut Renderer, text_color, viewport: &Rectangle| {
            self.content.as_widget().draw(
                &tree.children[0],
                renderer,
                theme,
                &renderer::Style { text_color },
                layout.child(0),
                cursor,
                viewport,
            );
        };
        if self.grown.is_none() {
            let text_color = if share > 0.5 {
                self.text.0
            } else {
                self.text.1
            };
            write(renderer, text_color, viewport);
            return;
        }
        // It rises slowly, so its edge passes the text, which has another colour on each side.
        let edge = bounds.height * (1.0 - share.clamp(0.0, 1.0));
        let above = Rectangle {
            height: edge,
            ..bounds
        };
        let below = Rectangle {
            y: bounds.y + edge,
            height: bounds.height - edge,
            ..bounds
        };
        for (part, color) in [(above, self.ink), (below, self.text.0)] {
            if let Some(clip) = part.intersection(viewport) {
                renderer.with_layer(clip, |renderer| write(renderer, color, &clip));
            }
        }
    }
}

impl<'a, Message: Clone + 'a> From<Block<'a, Message>> for Element<'a, Message> {
    fn from(block: Block<'a, Message>) -> Self {
        Self::new(block)
    }
}
