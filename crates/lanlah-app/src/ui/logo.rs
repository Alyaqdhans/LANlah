//! The sign of LANlah: a line that comes from somebody, bends and goes on, and
//! somebody who stands on it. An L, and in Arabic a ل.

use iced::advanced::layout::{self, Layout};
use iced::advanced::widget::{Tree, Widget};
use iced::advanced::{mouse, renderer};
use iced::{Color, Length, Point, Rectangle, Size, Theme};

use super::wire::{Path, Pen};
use super::{Element, Ui};
use crate::render::Renderer;

/// Proportions of `assets/icon/lanlah.svg`, relative to the height of what is
/// left of it without the plate behind it.
const WIDTH: f32 = 0.9;
const LINE: f32 = 0.09;
const BEND: f32 = 0.2;
const HEAD: Point = Point::new(0.475, 0.767);
const RADIUS: f32 = 0.143;

/// The sign, as high as the text next to it needs it.
pub(crate) struct Logo {
    height: f32,
    line: Color,
    ink: Color,
    rtl: bool,
}

impl Logo {
    pub(crate) const fn new(ui: &Ui, height: f32) -> Self {
        Self {
            height,
            line: ui.colors.line,
            ink: ui.colors.ink,
            rtl: ui.rtl(),
        }
    }
}

impl<Message> Widget<Message, Theme, Renderer> for Logo {
    fn size(&self) -> Size<Length> {
        Size::new(
            Length::Fixed(self.height * WIDTH),
            Length::Fixed(self.height),
        )
    }

    fn layout(&mut self, _: &mut Tree, _: &Renderer, _: &layout::Limits) -> layout::Node {
        layout::Node::new(Size::new(self.height * WIDTH, self.height))
    }

    fn draw(
        &self,
        _tree: &Tree,
        renderer: &mut Renderer,
        _theme: &Theme,
        _style: &renderer::Style,
        layout: Layout<'_>,
        _cursor: mouse::Cursor,
        viewport: &Rectangle,
    ) {
        let bounds = layout.bounds();
        let place = |x: f32, y: f32| {
            let x = if self.rtl { WIDTH - x } else { x };
            Point::new(bounds.x + x * self.height, bounds.y + y * self.height)
        };
        let half = LINE / 2.0;
        let corners = [
            place(half, half),
            place(half, 1.0 - half),
            place(WIDTH - half, 1.0 - half),
        ];
        let mut pen = Pen::new();
        let path = Path::through(&corners, BEND * self.height);
        pen.line(&path, LINE * self.height, self.line);
        pen.dot(place(HEAD.x, HEAD.y), RADIUS * self.height, self.ink);
        pen.finish(renderer, *viewport);
    }
}

impl<'a, Message: 'a> From<Logo> for Element<'a, Message> {
    fn from(logo: Logo) -> Self {
        Self::new(logo)
    }
}
