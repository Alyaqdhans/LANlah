//! A piece of a line in a colour that somebody can choose. The one that is chosen swells.

use iced::advanced::layout::{Layout, Limits, Node};
use iced::advanced::widget::{Tree, Widget, tree};
use iced::advanced::{Clipboard, Renderer as _, Shell, mouse, renderer};
use iced::{Color, Event, Length, Rectangle, Size, Theme, window};

use super::Element;
use super::motion::{Pace, Spring};
use crate::render::Renderer;

/// How wide it is.
pub(crate) const LENGTH: f32 = 34.0;
/// How thick it is, and how thick if it is chosen. It swells to the bottom, because there is
/// something that stands on it.
const THICK: (f32, f32) = (3.0, 11.0);
/// How large it is, with the room around it.
const ROOM: Size = Size::new(LENGTH, GAP + THICK.1 + 3.0);
/// Room between the line and what stands on it.
const GAP: f32 = 4.0;
/// How long it takes to swell.
const SWELL: f32 = 0.2;

/// A piece of a colour.
pub(crate) struct Sample {
    color: Color,
    is_chosen: bool,
}

impl Sample {
    pub(crate) const fn new(color: Color, is_chosen: bool) -> Self {
        Self { color, is_chosen }
    }

    const fn thickness(&self) -> f32 {
        if self.is_chosen { THICK.1 } else { THICK.0 }
    }
}

struct State {
    thickness: Spring,
    pace: Pace,
}

impl<Message> Widget<Message, Theme, Renderer> for Sample {
    fn tag(&self) -> tree::Tag {
        tree::Tag::of::<State>()
    }

    fn state(&self) -> tree::State {
        tree::State::new(State {
            thickness: Spring::at(self.thickness(), SWELL),
            pace: Pace::default(),
        })
    }

    fn size(&self) -> Size<Length> {
        Size::new(Length::Fixed(ROOM.width), Length::Fixed(ROOM.height))
    }

    fn layout(&mut self, _tree: &mut Tree, _renderer: &Renderer, _limits: &Limits) -> Node {
        Node::new(ROOM)
    }

    fn update(
        &mut self,
        tree: &mut Tree,
        event: &Event,
        _layout: Layout<'_>,
        _cursor: mouse::Cursor,
        _renderer: &Renderer,
        _clipboard: &mut dyn Clipboard,
        shell: &mut Shell<'_, Message>,
        _viewport: &Rectangle,
    ) {
        let Event::Window(window::Event::RedrawRequested(now)) = event else {
            return;
        };
        let state = tree.state.downcast_mut::<State>();
        state.thickness.aim(self.thickness());
        if state.thickness.is_moving() {
            let seconds = state.pace.tick(*now);
            state.thickness.step(seconds);
            shell.request_redraw();
        } else {
            state.pace.rest();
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
        _viewport: &Rectangle,
    ) {
        let state = tree.state.downcast_ref::<State>();
        let area = layout.bounds();
        let height = state.thickness.value();
        let piece = renderer::Quad {
            bounds: Rectangle {
                y: area.y + GAP,
                height,
                ..area
            },
            ..renderer::Quad::default()
        };
        renderer.fill_quad(piece, self.color);
    }
}

impl<'a, Message: 'a> From<Sample> for Element<'a, Message> {
    fn from(sample: Sample) -> Self {
        Self::new(sample)
    }
}
