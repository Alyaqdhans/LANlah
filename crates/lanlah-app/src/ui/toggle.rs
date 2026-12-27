//! A bead on a wire that turns something on and off.

use iced::advanced::layout::{self, Layout};
use iced::advanced::widget::{Operation, Tree, Widget, tree};
use iced::advanced::{Clipboard, Shell, mouse, renderer};
use iced::{Color, Event, Length, Point, Rectangle, Size, Theme, window};

use super::motion::{PRESS, Pace, Spring};
use super::steer::{self, Kind};
use super::theme::mix;
use super::wire::{Path, Pen, THIN};
use super::{Element, Ui};
use crate::render::Renderer;

const SIZE: Size = Size::new(44.0, 24.0);
/// Radius of the bead.
const BEAD: f32 = 8.0;

/// Slides to where reading ends when it is on, and takes the colour of the line
/// with it.
pub(crate) struct Toggle<Message> {
    is_on: bool,
    message: Message,
    rtl: bool,
    line: Color,
    off: Color,
    faint: Color,
}

impl<Message> Toggle<Message> {
    /// Sends `message` when it is pressed.
    pub(crate) const fn new(ui: &Ui, is_on: bool, message: Message) -> Self {
        Self {
            is_on,
            message,
            rtl: ui.rtl(),
            line: ui.colors.line,
            off: ui.colors.muted,
            faint: ui.colors.faint,
        }
    }

    const fn share(&self) -> f32 {
        if self.is_on { 1.0 } else { 0.0 }
    }
}

struct State {
    place: Spring,
    pace: Pace,
    pressed: bool,
}

impl<Message: Clone> Widget<Message, Theme, Renderer> for Toggle<Message> {
    fn tag(&self) -> tree::Tag {
        tree::Tag::of::<State>()
    }

    fn state(&self) -> tree::State {
        tree::State::new(State {
            place: Spring::at(self.share(), PRESS * 1.6),
            pace: Pace::default(),
            pressed: false,
        })
    }

    fn size(&self) -> Size<Length> {
        Size::new(Length::Fixed(SIZE.width), Length::Fixed(SIZE.height))
    }

    fn layout(&mut self, _: &mut Tree, _: &Renderer, _: &layout::Limits) -> layout::Node {
        layout::Node::new(SIZE)
    }

    fn operate(
        &mut self,
        _tree: &mut Tree,
        layout: Layout<'_>,
        _renderer: &Renderer,
        operation: &mut dyn Operation,
    ) {
        steer::stop(operation, layout.bounds().expand(2.0), Kind::Press);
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
        let is_over = cursor.is_over(layout.bounds().expand(6.0));
        match event {
            Event::Mouse(mouse::Event::ButtonPressed(mouse::Button::Left)) if is_over => {
                state.pressed = true;
                shell.capture_event();
            }
            Event::Mouse(mouse::Event::ButtonReleased(mouse::Button::Left)) if state.pressed => {
                state.pressed = false;
                if is_over {
                    shell.publish(self.message.clone());
                }
                shell.capture_event();
            }
            Event::Window(window::Event::RedrawRequested(now)) => {
                state.place.aim(self.share());
                if state.place.is_moving() {
                    state.place.step(state.pace.tick(*now));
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
        if cursor.is_over(layout.bounds().expand(6.0)) {
            mouse::Interaction::Pointer
        } else {
            mouse::Interaction::None
        }
    }

    fn draw(
        &self,
        tree: &Tree,
        renderer: &mut Renderer,
        _theme: &Theme,
        _style: &renderer::Style,
        layout: Layout<'_>,
        _cursor: mouse::Cursor,
        viewport: &Rectangle,
    ) {
        let share = tree.state.downcast_ref::<State>().place.value();
        let bounds = layout.bounds();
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
        wire(2.0, bead - BEAD, self.line);
        wire(bead + BEAD, bounds.width - 2.0, self.faint);
        let hole = (BEAD - THIN) * (1.0 - share);
        pen.ring(place(bead), hole, BEAD, mix(self.off, self.line, share));
        pen.finish(renderer, *viewport);
    }
}

impl<'a, Message: Clone + 'a> From<Toggle<Message>> for Element<'a, Message> {
    fn from(toggle: Toggle<Message>) -> Self {
        Self::new(toggle)
    }
}
