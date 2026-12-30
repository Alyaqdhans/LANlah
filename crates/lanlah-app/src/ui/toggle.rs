//! A bead on a wire that turns something on and off.
//!
//! What it is about stands in front of it, and pressing that does the same: nobody has to aim at
//! something so small.

use iced::advanced::layout::{Layout, Limits, Node};
use iced::advanced::widget::{Operation, Tree, Widget, tree};
use iced::advanced::{Clipboard, Shell, mouse, overlay, renderer};
use iced::{Color, Event, Length, Point, Rectangle, Size, Theme, Vector, window};

use super::motion::{PRESS, Pace, Spring};
use super::steer::{self, Kind};
use super::theme::mix;
use super::wire::{Path, Pen, THIN};
use super::{Element, Ui};
use crate::render::Renderer;

const SIZE: Size = Size::new(44.0, 24.0);
/// Radius of the bead.
const BEAD: f32 = 8.0;
/// How much larger it is under the pointer.
const SWELL: f32 = 1.6;
/// Distance to what it is about.
const DISTANCE: f32 = 24.0;
/// Room above and below both of them.
const ROOM: f32 = 11.0;

/// Slides to where reading ends when it is on, and takes the colour of the line
/// with it.
pub(crate) struct Toggle<'a, Message> {
    is_on: bool,
    message: Message,
    /// What it is about.
    about: Option<Element<'a, Message>>,
    room: f32,
    rtl: bool,
    line: Color,
    off: Color,
    faint: Color,
}

impl<'a, Message> Toggle<'a, Message> {
    /// Sends `message` when it is pressed.
    pub(crate) const fn new(ui: &Ui, is_on: bool, message: Message) -> Self {
        Self {
            is_on,
            message,
            about: None,
            room: ROOM,
            rtl: ui.rtl(),
            line: ui.colors.line,
            off: ui.colors.muted,
            faint: ui.colors.faint,
        }
    }

    /// Stands at the end of a line that says what it is about. All of that line can be pressed.
    pub(crate) fn beside(mut self, about: impl Into<Element<'a, Message>>) -> Self {
        self.about = Some(about.into());
        self
    }

    /// Changes how much room there is above and below the line.
    pub(crate) const fn room(mut self, room: f32) -> Self {
        self.room = room;
        self
    }

    const fn share(&self) -> f32 {
        if self.is_on { 1.0 } else { 0.0 }
    }

    /// Where the bead and its wire are.
    fn wire(&self, layout: Layout<'_>) -> Rectangle {
        match &self.about {
            Some(_) => layout.child(0).bounds(),
            None => layout.bounds(),
        }
    }

    /// Whether the pointer is where it can be pressed, and not on something else there.
    fn is_over(
        &self,
        tree: &Tree,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        viewport: &Rectangle,
        renderer: &Renderer,
    ) -> bool {
        let Some(about) = &self.about else {
            return cursor.is_over(layout.bounds().expand(6.0));
        };
        let inside = about.as_widget().mouse_interaction(
            &tree.children[0],
            layout.child(1),
            cursor,
            viewport,
            renderer,
        );
        cursor.is_over(layout.bounds()) && inside == mouse::Interaction::None
    }
}

struct State {
    place: Spring,
    /// How much larger or smaller the bead is.
    swell: Spring,
    pace: Pace,
    is_over: bool,
    is_pressed: bool,
}

impl<Message: Clone> Widget<Message, Theme, Renderer> for Toggle<'_, Message> {
    fn tag(&self) -> tree::Tag {
        tree::Tag::of::<State>()
    }

    fn state(&self) -> tree::State {
        tree::State::new(State {
            place: Spring::at(self.share(), PRESS * 1.6),
            swell: Spring::at(0.0, PRESS),
            pace: Pace::default(),
            is_over: false,
            is_pressed: false,
        })
    }

    fn children(&self) -> Vec<Tree> {
        self.about.iter().map(Tree::new).collect()
    }

    fn diff(&self, tree: &mut Tree) {
        tree.diff_children(self.about.as_slice());
    }

    fn size(&self) -> Size<Length> {
        if self.about.is_some() {
            Size::new(Length::Fill, Length::Shrink)
        } else {
            Size::new(SIZE.width.into(), SIZE.height.into())
        }
    }

    fn layout(&mut self, tree: &mut Tree, renderer: &Renderer, limits: &Limits) -> Node {
        let Some(about) = &mut self.about else {
            return Node::new(SIZE);
        };
        let width = limits.max().width;
        let room = Size::new((width - SIZE.width - DISTANCE).max(0.0), f32::INFINITY);
        let limits = Limits::new(Size::ZERO, room);
        let about = about.as_widget_mut();
        let about = about.layout(&mut tree.children[0], renderer, &limits);
        let height = about.size().height.max(SIZE.height) + 2.0 * self.room;
        // What is read first stands at the side where reading begins.
        let place = |node: Node, is_first: bool| {
            let size = node.size();
            let x = if is_first == self.rtl {
                width - size.width
            } else {
                0.0
            };
            node.move_to(Point::new(x, (height - size.height) / 2.0))
        };
        let parts = vec![place(Node::new(SIZE), false), place(about, true)];
        Node::with_children(Size::new(width, height), parts)
    }

    fn operate(
        &mut self,
        tree: &mut Tree,
        layout: Layout<'_>,
        renderer: &Renderer,
        operation: &mut dyn Operation,
    ) {
        steer::stop(operation, self.wire(layout).expand(2.0), Kind::Press);
        if let Some(about) = &mut self.about {
            let (about, layout) = (about.as_widget_mut(), layout.child(1));
            about.operate(&mut tree.children[0], layout, renderer, operation);
        }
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
        if let Some(about) = &mut self.about {
            about.as_widget_mut().update(
                &mut tree.children[0],
                event,
                layout.child(1),
                cursor,
                renderer,
                clipboard,
                shell,
                viewport,
            );
        }
        let is_over = self.is_over(tree, layout, cursor, viewport, renderer);
        let state = tree.state.downcast_mut::<State>();
        match event {
            Event::Mouse(mouse::Event::ButtonPressed(mouse::Button::Left))
                if is_over && !shell.is_event_captured() =>
            {
                state.is_pressed = true;
                shell.capture_event();
                shell.request_redraw();
            }
            Event::Mouse(mouse::Event::ButtonReleased(mouse::Button::Left)) if state.is_pressed => {
                state.is_pressed = false;
                if is_over {
                    shell.publish(self.message.clone());
                }
                shell.capture_event();
                shell.request_redraw();
            }
            Event::Window(window::Event::RedrawRequested(now)) => {
                state.place.aim(self.share());
                state.swell.aim(match (is_over, state.is_pressed) {
                    (true, true) => -SWELL,
                    (true, false) => SWELL,
                    (false, _) => 0.0,
                });
                if state.place.is_moving() || state.swell.is_moving() {
                    let seconds = state.pace.tick(*now);
                    state.place.step(seconds);
                    state.swell.step(seconds);
                    shell.request_redraw();
                } else {
                    state.pace.rest();
                }
            }
            _ => {}
        }
        if std::mem::replace(&mut state.is_over, is_over) != is_over {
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
        if self.is_over(tree, layout, cursor, viewport, renderer) {
            return mouse::Interaction::Pointer;
        }
        self.about.as_ref().map_or_default(|about| {
            about.as_widget().mouse_interaction(
                &tree.children[0],
                layout.child(1),
                cursor,
                viewport,
                renderer,
            )
        })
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
        if let Some(about) = &self.about {
            about.as_widget().draw(
                &tree.children[0],
                renderer,
                theme,
                style,
                layout.child(1),
                cursor,
                viewport,
            );
        }
        let state = tree.state.downcast_ref::<State>();
        let share = state.place.value();
        let radius = BEAD + state.swell.value();
        let bounds = self.wire(layout);
        let y = bounds.y + bounds.height / 2.0;
        let place = |x: f32| {
            let x = if self.rtl { bounds.width - x } else { x };
            Point::new(bounds.x + x, y)
        };
        let (first, last) = (BEAD + 1.0, bounds.width - BEAD - 1.0);
        let bead = first + (last - first) * share;
        let mut pen = Pen::new();
        let mut wire = |from: f32, to: f32, color| {
            if to - from > 1.0 {
                pen.line(&Path::through(&[place(from), place(to)], 0.0), THIN, color);
            }
        };
        wire(2.0, bead - radius, self.line);
        wire(bead + radius, bounds.width - 2.0, self.faint);
        let hole = (radius - THIN) * (1.0 - share);
        pen.ring(place(bead), hole, radius, mix(self.off, self.line, share));
        pen.finish(renderer, *viewport);
    }

    fn overlay<'b>(
        &'b mut self,
        tree: &'b mut Tree,
        layout: Layout<'b>,
        renderer: &Renderer,
        viewport: &Rectangle,
        translation: Vector,
    ) -> Option<overlay::Element<'b, Message, Theme, Renderer>> {
        let about = self.about.as_mut()?.as_widget_mut();
        let (tree, layout) = (&mut tree.children[0], layout.child(1));
        about.overlay(tree, layout, renderer, viewport, translation)
    }
}

impl<'a, Message: Clone + 'a> From<Toggle<'a, Message>> for Element<'a, Message> {
    fn from(toggle: Toggle<'a, Message>) -> Self {
        Self::new(toggle)
    }
}
