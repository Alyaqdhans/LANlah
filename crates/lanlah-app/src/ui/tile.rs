//! An area that reacts to the pointer.

use iced::advanced::layout::{self, Layout};
use iced::advanced::widget::{Operation, Tree, Widget, tree};
use iced::advanced::{Clipboard, Renderer as _, Shell, mouse, overlay, renderer};
use iced::alignment::{Horizontal, Vertical};
use iced::{
    Alignment, Border, Color, Event, Length, Padding, Point, Rectangle, Size, Theme, Vector,
};

use super::Element;
use super::theme::{Colors, radius};
use crate::render::Renderer;

/// How a [`Tile`] looks while things happen to it.
#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct Look {
    /// Fill while nothing happens.
    pub(crate) idle: Option<Color>,
    /// Fill while the pointer is on it.
    pub(crate) hovered: Option<Color>,
    /// Fill while it is pressed, selected or its menu is open.
    pub(crate) pressed: Option<Color>,
    /// Colour of the text inside, inherited otherwise.
    pub(crate) text: Option<Color>,
    /// Colour of the text inside while the pointer is on it.
    pub(crate) text_hovered: Option<Color>,
    /// Colour of the outline.
    pub(crate) border: Option<Color>,
    /// Radius of the corners.
    pub(crate) radius: f32,
}

impl Look {
    /// A row in a list.
    pub(crate) fn row(colors: &Colors) -> Self {
        Self {
            hovered: Some(colors.hover),
            pressed: Some(colors.active),
            radius: radius::MEDIUM,
            ..Self::default()
        }
    }

    /// Something that only shows its shape under the pointer.
    pub(crate) fn ghost(colors: &Colors) -> Self {
        Self {
            hovered: Some(colors.active),
            pressed: Some(colors.active),
            text: Some(colors.muted),
            text_hovered: Some(colors.text),
            radius: radius::SMALL,
            ..Self::default()
        }
    }

    /// A button filled with a colour.
    pub(crate) fn solid(color: Color, on_color: Color, dark: bool) -> Self {
        let shade = if dark { Color::WHITE } else { Color::BLACK };
        Self {
            idle: Some(color),
            hovered: Some(super::theme::mix(color, shade, 0.09)),
            pressed: Some(super::theme::mix(color, shade, 0.17)),
            text: Some(on_color),
            radius: radius::MEDIUM,
            ..Self::default()
        }
    }

    /// A button that stands back.
    pub(crate) fn outlined(colors: &Colors) -> Self {
        Self {
            hovered: Some(colors.hover),
            pressed: Some(colors.active),
            border: Some(colors.border),
            text: Some(colors.text),
            radius: radius::MEDIUM,
            ..Self::default()
        }
    }
}

type OnPoint<'a, Message> = Box<dyn Fn(Point) -> Message + 'a>;
type OnBounds<'a, Message> = Box<dyn Fn(Rectangle) -> Message + 'a>;

/// Content that can be pressed.
pub(crate) struct Tile<'a, Message> {
    content: Element<'a, Message>,
    look: Look,
    width: Length,
    height: Length,
    padding: Padding,
    align: (Horizontal, Vertical),
    selected: bool,
    on_press: Option<Message>,
    on_press_at: Option<OnBounds<'a, Message>>,
    on_menu: Option<OnPoint<'a, Message>>,
}

impl<'a, Message> Tile<'a, Message> {
    /// Wraps `content`.
    pub(crate) fn new(content: impl Into<Element<'a, Message>>, look: Look) -> Self {
        Self {
            content: content.into(),
            look,
            width: Length::Shrink,
            height: Length::Shrink,
            padding: Padding::ZERO,
            align: (Horizontal::Left, Vertical::Center),
            selected: false,
            on_press: None,
            on_press_at: None,
            on_menu: None,
        }
    }

    /// Sets the width.
    pub(crate) fn width(mut self, width: impl Into<Length>) -> Self {
        self.width = width.into();
        self
    }

    /// Sets the height.
    pub(crate) fn height(mut self, height: impl Into<Length>) -> Self {
        self.height = height.into();
        self
    }

    /// Keeps the content away from the edges.
    pub(crate) fn padding(mut self, padding: impl Into<Padding>) -> Self {
        self.padding = padding.into();
        self
    }

    /// Puts the content in the middle.
    pub(crate) fn centered(mut self) -> Self {
        self.align = (Horizontal::Center, Vertical::Center);
        self
    }

    /// Makes it look pressed, because it is selected or its menu is open.
    pub(crate) fn selected(mut self, selected: bool) -> Self {
        self.selected = selected;
        self
    }

    /// Sent when it is pressed.
    pub(crate) fn on_press(mut self, message: Message) -> Self {
        self.on_press = Some(message);
        self
    }

    /// Sent when it is pressed, or never if there is no message.
    pub(crate) fn on_press_maybe(mut self, message: Option<Message>) -> Self {
        self.on_press = message;
        self
    }

    /// Sent with the position of the tile when it is pressed, so that a menu can
    /// open next to it.
    pub(crate) fn on_press_at(mut self, message: impl Fn(Rectangle) -> Message + 'a) -> Self {
        self.on_press_at = Some(Box::new(message));
        self
    }

    /// Sent with the position of the pointer when a context menu is asked for.
    pub(crate) fn on_menu(mut self, message: impl Fn(Point) -> Message + 'a) -> Self {
        self.on_menu = Some(Box::new(message));
        self
    }

    fn is_active(&self) -> bool {
        self.on_press.is_some() || self.on_press_at.is_some()
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
struct State {
    hovered: bool,
    pressed: bool,
}

impl<Message: Clone> Widget<Message, Theme, Renderer> for Tile<'_, Message> {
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
        Size::new(self.width, self.height)
    }

    fn layout(
        &mut self,
        tree: &mut Tree,
        renderer: &Renderer,
        limits: &layout::Limits,
    ) -> layout::Node {
        let (x, y) = self.align;
        layout::positioned(
            limits,
            self.width,
            self.height,
            self.padding,
            |limits| {
                let content = self.content.as_widget_mut();
                content.layout(&mut tree.children[0], renderer, &limits.loose())
            },
            |content, size| content.align(Alignment::from(x), Alignment::from(y), size),
        )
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
            let content = self.content.as_widget_mut();
            content.operate(&mut tree.children[0], layout.child(0), renderer, operation);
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
        let bounds = layout.bounds();
        let over = cursor.position_over(bounds);
        let mut now = State {
            hovered: over.is_some(),
            ..*state
        };
        match event {
            _ if shell.is_event_captured() => {}
            Event::Mouse(mouse::Event::ButtonPressed(mouse::Button::Left))
                if over.is_some() && self.is_active() =>
            {
                now.pressed = true;
                shell.capture_event();
            }
            Event::Mouse(mouse::Event::ButtonPressed(mouse::Button::Right)) => {
                if let (Some(position), Some(on_menu)) = (over, &self.on_menu) {
                    shell.publish(on_menu(position));
                    shell.capture_event();
                }
            }
            Event::Mouse(mouse::Event::ButtonReleased(mouse::Button::Left)) if state.pressed => {
                now.pressed = false;
                if over.is_some() {
                    if let Some(message) = &self.on_press {
                        shell.publish(message.clone());
                    }
                    if let Some(on_press_at) = &self.on_press_at {
                        shell.publish(on_press_at(bounds));
                    }
                }
                shell.capture_event();
            }
            _ => {}
        }
        if now != *state {
            *state = now;
            shell.request_redraw();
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
        match content.mouse_interaction(
            &tree.children[0],
            layout.child(0),
            cursor,
            viewport,
            renderer,
        ) {
            mouse::Interaction::None if self.is_active() && cursor.is_over(layout.bounds()) => {
                mouse::Interaction::Pointer
            }
            inner => inner,
        }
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
        let hovered = state.hovered && self.is_active();
        let look = &self.look;
        let fill = if self.selected || (state.pressed && hovered) {
            look.pressed.or(look.idle)
        } else if hovered {
            look.hovered.or(look.idle)
        } else {
            look.idle
        };
        if fill.is_some() || look.border.is_some() {
            renderer.fill_quad(
                renderer::Quad {
                    bounds: layout.bounds(),
                    border: Border {
                        color: look.border.unwrap_or(Color::TRANSPARENT),
                        width: if look.border.is_some() { 1.0 } else { 0.0 },
                        radius: look.radius.into(),
                    },
                    ..renderer::Quad::default()
                },
                fill.unwrap_or(Color::TRANSPARENT),
            );
        }
        let lit = hovered || self.selected;
        let text_color = look.text_hovered.filter(|_| lit).or(look.text);
        self.content.as_widget().draw(
            &tree.children[0],
            renderer,
            theme,
            &renderer::Style {
                text_color: text_color.unwrap_or(style.text_color),
            },
            layout.child(0),
            cursor,
            viewport,
        );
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

impl<'a, Message: Clone + 'a> From<Tile<'a, Message>> for Element<'a, Message> {
    fn from(tile: Tile<'a, Message>) -> Self {
        Self::new(tile)
    }
}
