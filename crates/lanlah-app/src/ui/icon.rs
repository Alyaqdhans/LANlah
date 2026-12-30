//! Icons are glyphs of a small font, so they are sharp at any size.

use iced::widget::text::{LineHeight, Shaping};
use iced::widget::{Text, text};
use iced::{Center, Color, Font};

use crate::render::Renderer;

/// One icon.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Icon(pub(super) char);

pub(super) const FONT: Font = Font::with_name("LANlah Icons");

impl Icon {
    /// The icon as a square of `size`.
    pub(crate) fn view<'a>(self, size: f32, color: Color) -> Text<'a, iced::Theme, Renderer> {
        self.inherit(size).color(color)
    }

    /// The icon in the colour of the text around it.
    pub(crate) fn inherit<'a>(self, size: f32) -> Text<'a, iced::Theme, Renderer> {
        text(self.0.to_string())
            .font(FONT)
            .size(size)
            .line_height(LineHeight::Relative(1.0))
            .shaping(Shaping::Basic)
            .align_x(Center)
            .width(size)
    }
}
