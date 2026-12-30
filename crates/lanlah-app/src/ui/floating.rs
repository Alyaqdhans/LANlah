//! Things that lie above the rest of the window: menus, dialogs and pages.
//!
//! A menu or dialog hangs on the line. The line comes down from whatever was
//! pressed, unrolls the block behind it like a blind and curls under it. A page
//! that covers everything is drawn up in front of the window in the same way.

use std::cell::RefCell;
use std::hash::Hash;
use std::time::{Duration, Instant};

use iced::advanced::layout::{self, Layout};
use iced::advanced::widget::{Operation, Tree, Widget, tree};
use iced::advanced::{Clipboard, Renderer as _, Shell, mouse, overlay, renderer};
use iced::keyboard::{self, Key, key::Named};
use iced::{Border, Color, Event, Length, Point, Rectangle, Size, Theme, Vector, border, window};

use super::Element;
use super::ghosts;
use super::motion::{Pace, Spring, UNROLL};
use super::steer;
use super::switchboard::FOOT;
use super::theme::Colors;
use super::wire::{BEND, Path, Pen, WIDTH};
use crate::render::{Afterimage, Renderer};

/// Distance from the edges of the window.
const MARGIN: f32 = 12.0;
/// The same at the bottom. It ends on the line of the window, because short notes stand below that.
const BOTTOM: f32 = FOOT - WIDTH / 2.0;
/// Distance between a menu and what it belongs to.
const GAP: f32 = 4.0;
/// Distance of a dialog from the pointer.
const REACH: f32 = 16.0;
/// How long it takes to draw up a page, and how long it takes to let it down again. It has a
/// longer way than a menu.
const DRAW_UP: f32 = 0.38;
const LET_DOWN: f32 = 0.28;

/// How quickly somebody has to press what a menu belongs to again for a double click. That is
/// what Windows waits as well.
const AGAIN: Duration = Duration::from_millis(500);

/// Where something floats.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum Place {
    /// Below something, or above it where there is no room.
    Beside(Rectangle),
    /// At a point, such as that of the pointer.
    At(Point),
    /// Where the pointer was when it opened, so that nobody has to go far.
    Pointer,
    /// Everywhere.
    Cover,
}

/// Where a block is and which way it hangs.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Hang {
    corner: Point,
    /// Whether the line runs along the right side.
    is_right: bool,
    /// Whether it opens upwards.
    is_up: bool,
}

impl Hang {
    /// The same for a dialog. The next step is a block at the free end of its line, so the
    /// line begins where reading does. If there is no room below, it moves up instead of
    /// opening upwards.
    const fn of_dialog(self, rtl: bool) -> Self {
        Self {
            is_right: rtl,
            is_up: false,
            ..self
        }
    }
}

impl Place {
    /// Finds a place inside the window.
    fn hang(self, content: Size, window: Size, rtl: bool) -> Hang {
        let within =
            |value: f32, content: f32, end: f32| value.min(end - content).max(MARGIN).round();
        let (right_end, bottom) = (window.width - MARGIN, window.height - BOTTOM);
        let (source, gap) = match self {
            Self::Beside(anchor) => (anchor, GAP),
            Self::At(point) => (Rectangle::new(point, Size::ZERO), 0.0),
            Self::Pointer => {
                // Opened without a pointer.
                let x = if rtl {
                    window.width * 0.7
                } else {
                    window.width * 0.3
                };
                let point = Point::new(x, window.height * 0.14);
                (Rectangle::new(point, Size::ZERO), REACH)
            }
            // The way there is at the bottom of the window.
            Self::Cover => {
                return Hang {
                    corner: Point::ORIGIN,
                    is_right: false,
                    is_up: true,
                };
            }
        };
        // It opens towards where reading goes, or else towards the room there is.
        let (left, right) = (source.x, source.x + source.width);
        let fits_right = left + content.width <= right_end;
        let fits_left = right - content.width >= MARGIN;
        let is_right = if rtl {
            fits_left || !fits_right
        } else {
            !fits_right && fits_left
        };
        let x = if is_right {
            right - content.width
        } else {
            left
        };
        let below = source.y + source.height + gap;
        let above = source.y - content.height - gap;
        // A dialog is tall and may cover what it came from, a menu may not.
        let is_up =
            !matches!(self, Self::Pointer) && below + content.height > bottom && above >= MARGIN;
        let y = if is_up { above } else { below };
        Hang {
            corner: Point::new(
                within(x, content.width, right_end),
                within(y, content.height, bottom),
            ),
            is_right,
            is_up,
        }
    }
}

/// Content above everything else. Nothing below reacts to the pointer.
pub(crate) struct Floating<'a, Message> {
    content: Element<'a, Message>,
    place: Place,
    rtl: bool,
    fill: Color,
    line: Color,
    veil: Option<Color>,
    on_dismiss: Option<Message>,
    on_again: Option<Message>,
    key: u64,
}

impl<'a, Message> Floating<'a, Message> {
    /// Shows `content` at a place. `rtl` is the direction of the interface.
    pub(crate) fn new(
        content: impl Into<Element<'a, Message>>,
        place: Place,
        rtl: bool,
        colors: &Colors,
    ) -> Self {
        Self {
            content: content.into(),
            place,
            rtl,
            fill: if place == Place::Cover {
                colors.sheet
            } else {
                colors.raised
            },
            line: colors.line,
            veil: None,
            on_dismiss: None,
            on_again: None,
            key: 0,
        }
    }

    /// Says what is shown, so that something else unrolls anew.
    pub(crate) fn key(mut self, identity: impl Hash) -> Self {
        self.key = super::list::key_of(identity);
        self
    }

    /// Lets everything below fade.
    pub(crate) fn veil(mut self, color: Color) -> Self {
        self.veil = Some(color);
        self
    }

    /// Sent when the user presses escape or somewhere else.
    pub(crate) fn on_dismiss(mut self, message: Message) -> Self {
        self.on_dismiss = Some(message);
        self
    }

    /// Sent instead when what it belongs to is pressed twice in a row.
    pub(crate) fn on_again(mut self, message: Option<Message>) -> Self {
        self.on_again = message;
        self
    }
}

struct State {
    key: u64,
    /// How much of the block is unrolled.
    opening: Spring,
    pace: Pace,
    /// Where the pointer was at the beginning.
    pointer: Option<Point>,
    /// When it appeared.
    since: Option<Instant>,
    hang: Hang,
    /// What it looked like the last time.
    seen: RefCell<Option<(Blind, Afterimage)>>,
}

impl Drop for State {
    /// Nothing is there any more that could be drawn, so its last picture is rolled up.
    fn drop(&mut self) {
        if let Some((blind, image)) = self.seen.take() {
            let share = self.opening.value();
            let paint = move |renderer: &mut Renderer, viewport: &Rectangle, share: f32| {
                blind.draw(renderer, viewport, share, |renderer, clip| {
                    renderer.recall(&image, clip);
                });
            };
            if blind.is_page {
                ghosts::leave_within(LET_DOWN, share, paint);
            } else {
                ghosts::leave(share, paint);
            }
        }
    }
}

/// A block that hangs from the line, and the line around it.
#[derive(Clone, Copy, Debug)]
struct Blind {
    block: Rectangle,
    hang: Hang,
    fill: Color,
    line: Color,
    veil: Option<Color>,
    /// Whether it covers everything. Then the line is only there while it moves.
    is_page: bool,
}

impl Blind {
    /// The part of it that has been unrolled.
    fn unrolled(&self, share: f32) -> Rectangle {
        let height = self.block.height * share;
        Rectangle {
            y: if self.hang.is_up {
                self.block.y + self.block.height - height
            } else {
                self.block.y
            },
            height,
            ..self.block
        }
    }

    /// Draws as much of it as there is.
    fn draw(
        &self,
        renderer: &mut Renderer,
        viewport: &Rectangle,
        share: f32,
        content: impl FnOnce(&mut Renderer, &Rectangle),
    ) {
        if let Some(veil) = self.veil {
            let everything = renderer::Quad {
                bounds: *viewport,
                ..renderer::Quad::default()
            };
            renderer.fill_quad(everything, veil.scale_alpha(share.clamp(0.0, 1.0)));
        }
        let visible = self.unrolled(share);
        if visible.height < 1.0 {
            return;
        }
        let radius = border::Radius::default();
        let radius = if self.is_page {
            radius
        } else if self.hang.is_right {
            radius.bottom_right(BEND)
        } else {
            radius.bottom_left(BEND)
        };
        let border = Border {
            radius,
            ..Border::default()
        };
        let block = renderer::Quad {
            bounds: visible,
            border,
            ..renderer::Quad::default()
        };
        renderer.fill_quad(block, self.fill);
        let Some(clip) = visible.intersection(viewport) else {
            return;
        };
        renderer.with_layer(clip, |renderer| content(renderer, &clip));
        if self.is_page && share > 0.999 {
            return;
        }
        renderer.with_layer(*viewport, |renderer| {
            let half = WIDTH / 2.0;
            let (near, far) = if self.hang.is_right {
                (visible.x + visible.width - half, visible.x + half)
            } else {
                (visible.x + half, visible.x + visible.width - half)
            };
            let bottom = visible.y + visible.height - half;
            let corners = [
                Point::new(near, visible.y + half),
                Point::new(near, bottom),
                Point::new(far, bottom),
            ];
            // Of a page, one only sees the edge that moves.
            let edge = [visible.x, visible.x + visible.width].map(|x| Point::new(x, visible.y));
            let corners = if self.is_page { &edge[..] } else { &corners };
            let mut pen = Pen::new();
            pen.line(&Path::through(corners, BEND), WIDTH, self.line);
            pen.finish(renderer, *viewport);
        });
    }
}

impl<Message: Clone> Widget<Message, Theme, Renderer> for Floating<'_, Message> {
    fn tag(&self) -> tree::Tag {
        tree::Tag::of::<State>()
    }

    fn state(&self) -> tree::State {
        let seconds = if self.place == Place::Cover {
            DRAW_UP
        } else {
            UNROLL
        };
        let mut opening = Spring::at(0.0, seconds);
        opening.aim(1.0);
        tree::State::new(State {
            key: self.key,
            opening,
            pace: Pace::default(),
            pointer: None,
            since: None,
            hang: Hang {
                corner: Point::ORIGIN,
                is_right: self.rtl,
                is_up: false,
            },
            seen: RefCell::default(),
        })
    }

    fn children(&self) -> Vec<Tree> {
        vec![Tree::new(&self.content)]
    }

    fn diff(&self, tree: &mut Tree) {
        if tree.state.downcast_ref::<State>().key != self.key {
            tree.state = Widget::state(self);
            tree.children = Widget::children(self);
            return;
        }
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
        let room = if self.place == Place::Cover {
            window
        } else {
            Size::new(window.width - 2.0 * MARGIN, window.height - MARGIN - BOTTOM)
        };
        let limits = layout::Limits::new(Size::ZERO, room);
        let content = self.content.as_widget_mut();
        let node = content.layout(&mut tree.children[0], renderer, &limits);

        let state = tree.state.downcast_mut::<State>();
        let place = match (self.place, state.pointer) {
            (Place::Pointer, Some(point)) => {
                let below = Rectangle::new(point, Size::new(0.0, REACH - GAP));
                Place::Beside(below)
            }
            (place, _) => place,
        };
        state.hang = place.hang(node.size(), window, self.rtl);
        if self.place == Place::Pointer {
            state.hang = state.hang.of_dialog(self.rtl);
        }
        layout::Node::with_children(window, vec![node.move_to(state.hang.corner)])
    }

    fn operate(
        &mut self,
        tree: &mut Tree,
        layout: Layout<'_>,
        renderer: &Renderer,
        operation: &mut dyn Operation,
    ) {
        steer::layer(operation, layout.bounds());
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
        if state.since.is_none() {
            state.since = Some(Instant::now());
            state.pointer = cursor.land().position();
            if self.place == Place::Pointer {
                shell.invalidate_layout();
            }
            shell.request_redraw();
        }
        if let Event::Window(window::Event::RedrawRequested(now)) = event
            && state.opening.is_moving()
        {
            let seconds = state.pace.tick(*now);
            state.opening.step(seconds);
            shell.request_redraw();
        }

        // Everything can be used while it is still unrolling.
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
        if let Event::Mouse(mouse::Event::ButtonPressed(mouse::Button::Left)) = event
            && let Some(message) = &self.on_again
            && let Place::Beside(anchor) = self.place
            && cursor.is_over(anchor)
            && state.since.is_some_and(|since| since.elapsed() < AGAIN)
        {
            shell.capture_event();
            shell.publish(message.clone());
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
        let state = tree.state.downcast_ref::<State>();
        let block = layout.child(0).bounds();
        let content = |renderer: &mut Renderer, clip: &Rectangle| {
            self.content.as_widget().draw(
                &tree.children[0],
                renderer,
                theme,
                style,
                layout.child(0),
                cursor,
                clip,
            );
        };
        let blind = Blind {
            block,
            hang: state.hang,
            fill: self.fill,
            line: self.line,
            veil: self.veil,
            is_page: self.place == Place::Cover,
        };
        let mut image = Afterimage::default();
        blind.draw(
            renderer,
            viewport,
            state.opening.value(),
            |renderer, clip| {
                image = renderer.remember(|renderer| content(renderer, clip));
            },
        );
        state.seen.replace(Some((blind, image)));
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
        let english = beside.hang(MENU, WINDOW, false);
        assert_eq!(english.corner, Point::new(400.0, 134.0));
        assert!(!english.is_right && !english.is_up);
        let arabic = beside.hang(MENU, WINDOW, true);
        assert_eq!(arabic.corner, Point::new(250.0, 134.0));
        assert!(arabic.is_right);
        let at = Place::At(Point::new(400.0, 100.0));
        assert_eq!(at.hang(MENU, WINDOW, true).corner, Point::new(200.0, 100.0));
    }

    #[test]
    fn menus_open_towards_the_room_there_is() {
        let anchor = Rectangle::new(Point::new(950.0, 650.0), Size::new(40.0, 40.0));
        let hang = Place::Beside(anchor).hang(MENU, WINDOW, false);
        assert_eq!(hang.corner, Point::new(788.0, 346.0));
        assert!(hang.is_right && hang.is_up);
        let dialog = hang.of_dialog(false);
        assert!(!dialog.is_right && !dialog.is_up);
        let hang = Place::At(Point::new(5.0, 690.0)).hang(MENU, WINDOW, true);
        assert_eq!(
            hang.corner,
            Point::new(MARGIN, (700.0 - BOTTOM - 300.0).round())
        );
        assert!(!hang.is_right);
    }

    #[test]
    fn nothing_leaves_the_window() {
        for rtl in [false, true] {
            for place in [
                Place::Pointer,
                Place::At(Point::new(999.0, 699.0)),
                Place::At(Point::ORIGIN),
            ] {
                let tall = Size::new(500.0, 650.0);
                let corner = place.hang(tall, WINDOW, rtl).corner;
                assert!(corner.x >= MARGIN && corner.x + tall.width <= WINDOW.width);
                assert!(corner.y >= MARGIN, "{place:?}: {corner:?}");
                assert!(corner.y + tall.height <= WINDOW.height - FOOT + WIDTH);
            }
        }
    }

    #[test]
    fn a_block_unrolls_from_its_source() {
        let block = Rectangle::new(Point::new(10.0, 100.0), Size::new(50.0, 200.0));
        let hang = Hang {
            corner: block.position(),
            is_right: false,
            is_up: false,
        };
        let mut blind = Blind {
            block,
            hang,
            fill: Color::WHITE,
            line: Color::BLACK,
            veil: None,
            is_page: false,
        };
        assert_eq!(blind.unrolled(0.25).y, 100.0);
        blind.hang.is_up = true;
        let part = blind.unrolled(0.25);
        assert_eq!((part.y, part.height), (250.0, 50.0));
    }

    #[test]
    fn a_page_is_drawn_up_from_the_bottom() {
        for rtl in [false, true] {
            let hang = Place::Cover.hang(WINDOW, WINDOW, rtl);
            assert_eq!(hang.corner, Point::ORIGIN);
            assert!(hang.is_up);
        }
    }
}
