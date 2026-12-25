//! Menus and dialogs: content that floats above everything else.

use iced::advanced::layout::{self, Layout};
use iced::advanced::widget::{Operation, Tree, Widget, tree};
use iced::advanced::{Clipboard, Renderer as _, Shell, mouse, overlay, renderer};
use iced::keyboard::{self, Key, key::Named};
use iced::{Color, Event, Length, Point, Rectangle, Size, Theme, Vector};

use super::Element;
use crate::render::Renderer;

/// Space that is always left between the content and the edges of the window.
const MARGIN: f32 = 8.0;

/// Where floating content appears.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum Place {
    /// In the middle of the window.
    Center,
    /// Next to a control, below it if there is room.
    Beside(Rectangle),
    /// Where the pointer was.
    At(Point),
    /// Along the edge where reading ends, from top to bottom.
    Edge,
    /// Over the whole window.
    Cover,
}

impl Place {
    /// The corner of content of a certain size in a window of a certain size.
    fn corner(self, content: Size, window: Size, rtl: bool) -> Point {
        let (x, y) = match self {
            Self::Center => (
                (window.width - content.width) / 2.0,
                (window.height - content.height) / 2.0,
            ),
            Self::Beside(anchor) => {
                let x = if rtl {
                    anchor.x + anchor.width - content.width
                } else {
                    anchor.x
                };
                let below = anchor.y + anchor.height + 4.0;
                let above = anchor.y - content.height - 4.0;
                let fits = below + content.height + MARGIN <= window.height;
                (x, if fits || above < MARGIN { below } else { above })
            }
            Self::Edge => {
                let x = if rtl {
                    0.0
                } else {
                    window.width - content.width
                };
                return Point::new(x, 0.0);
            }
            Self::Cover => return Point::ORIGIN,
            Self::At(point) => {
                let x = if rtl {
                    point.x - content.width
                } else {
                    point.x
                };
                let above = point.y - content.height;
                let fits = point.y + content.height + MARGIN <= window.height;
                (
                    x,
                    if fits || above < MARGIN {
                        point.y
                    } else {
                        above
                    },
                )
            }
        };
        let within = |value: f32, content: f32, window: f32| {
            value.min(window - content - MARGIN).max(MARGIN).round()
        };
        Point::new(
            within(x, content.width, window.width),
            within(y, content.height, window.height),
        )
    }
}

/// Content above everything else. Nothing below reacts to the pointer.
pub(crate) struct Floating<'a, Message> {
    content: Element<'a, Message>,
    place: Place,
    rtl: bool,
    scrim: Option<Color>,
    on_dismiss: Option<Message>,
}

impl<'a, Message> Floating<'a, Message> {
    /// Shows `content` at a place. `rtl` is the direction of the interface.
    pub(crate) fn new(content: impl Into<Element<'a, Message>>, place: Place, rtl: bool) -> Self {
        Self {
            content: content.into(),
            place,
            rtl,
            scrim: None,
            on_dismiss: None,
        }
    }

    /// Dims everything below.
    pub(crate) fn scrim(mut self, color: Color) -> Self {
        self.scrim = Some(color);
        self
    }

    /// Sent when the user presses escape or somewhere else.
    pub(crate) fn on_dismiss(mut self, message: Message) -> Self {
        self.on_dismiss = Some(message);
        self
    }
}

impl<Message: Clone> Widget<Message, Theme, Renderer> for Floating<'_, Message> {
    fn tag(&self) -> tree::Tag {
        tree::Tag::stateless()
    }

    fn children(&self) -> Vec<Tree> {
        vec![Tree::new(&self.content)]
    }

    fn diff(&self, tree: &mut Tree) {
        tree.diff_children(std::slice::from_ref(&self.content));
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
        let window = limits.max();
        let margin = if matches!(self.place, Place::Edge | Place::Cover) {
            0.0
        } else {
            MARGIN
        };
        let room = Size::new(window.width - 2.0 * margin, window.height - 2.0 * margin);
        let limits = layout::Limits::new(Size::ZERO, room);
        let content = self.content.as_widget_mut();
        let node = content.layout(&mut tree.children[0], renderer, &limits);
        let corner = self.place.corner(node.size(), window, self.rtl);
        layout::Node::with_children(window, vec![node.move_to(corner)])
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
        if shell.is_event_captured() {
            return;
        }
        let dismissed = match event {
            Event::Mouse(mouse::Event::ButtonPressed(_)) => {
                // Pressing anywhere else has no effect on what is below.
                shell.capture_event();
                !cursor.is_over(layout.child(0).bounds())
            }
            Event::Mouse(mouse::Event::WheelScrolled { .. }) => {
                shell.capture_event();
                false
            }
            Event::Keyboard(keyboard::Event::KeyPressed {
                key: Key::Named(Named::Escape),
                ..
            }) => {
                shell.capture_event();
                true
            }
            _ => false,
        };
        if dismissed && let Some(message) = &self.on_dismiss {
            shell.publish(message.clone());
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
        // Anything but `None` keeps the pointer away from what is below.
        content
            .mouse_interaction(
                &tree.children[0],
                layout.child(0),
                cursor,
                viewport,
                renderer,
            )
            .max(mouse::Interaction::Idle)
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
        if let Some(scrim) = self.scrim {
            let everything = renderer::Quad {
                bounds: layout.bounds(),
                ..renderer::Quad::default()
            };
            renderer.fill_quad(everything, scrim);
        }
        self.content.as_widget().draw(
            &tree.children[0],
            renderer,
            theme,
            style,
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

impl<'a, Message: Clone + 'a> From<Floating<'a, Message>> for Element<'a, Message> {
    fn from(floating: Floating<'a, Message>) -> Self {
        Self::new(floating)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const WINDOW: Size = Size::new(1000.0, 700.0);
    const MENU: Size = Size::new(200.0, 300.0);

    #[test]
    fn menus_open_towards_the_reading_direction() {
        let anchor = Rectangle::new(Point::new(400.0, 100.0), Size::new(50.0, 30.0));
        let beside = Place::Beside(anchor);
        assert_eq!(beside.corner(MENU, WINDOW, false), Point::new(400.0, 134.0));
        assert_eq!(beside.corner(MENU, WINDOW, true), Point::new(250.0, 134.0));
        let at = Place::At(Point::new(400.0, 100.0));
        assert_eq!(at.corner(MENU, WINDOW, true), Point::new(200.0, 100.0));
    }

    #[test]
    fn menus_stay_inside_the_window() {
        let anchor = Rectangle::new(Point::new(950.0, 650.0), Size::new(40.0, 40.0));
        let corner = Place::Beside(anchor).corner(MENU, WINDOW, false);
        assert_eq!(corner, Point::new(792.0, 346.0));
        let corner = Place::At(Point::new(5.0, 690.0)).corner(MENU, WINDOW, true);
        assert_eq!(corner, Point::new(8.0, 390.0));
        let corner = Place::Center.corner(Size::new(2000.0, 2000.0), WINDOW, false);
        assert_eq!(corner, Point::new(8.0, 8.0));
    }
}
