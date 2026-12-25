//! Building blocks of the interface.
//!
//! iced lays everything out from left to right and its text input does not
//! understand Arabic. The pieces in here do, and everything on screen is made of
//! them.

pub(crate) mod avatar;
pub(crate) mod controls;
pub(crate) mod field;
pub(crate) mod floating;
pub(crate) mod fonts;
pub(crate) mod i18n;
pub(crate) mod icon;
#[expect(dead_code, reason = "generated for all planned features")]
pub(crate) mod icons;
pub(crate) mod line;
pub(crate) mod list;
pub(crate) mod markup;
pub(crate) mod prose;
pub(crate) mod row;
pub(crate) mod shaped;
pub(crate) mod theme;
pub(crate) mod tile;

use std::sync::LazyLock;

use iced::advanced::image;
use iced::alignment::Horizontal;
use iced::widget::text::LineHeight;
use iced::widget::{Space, Text, container, text};
use iced::{Border, Center, Color, Fill, Font, Padding, border};
use lanlah_engine::settings::Clock;

use crate::render::Renderer;
use field::FieldColors;
use i18n::{Lang, Phrase};
use row::Row;
use theme::{Colors, size};

/// Anything that can be shown.
pub(crate) type Element<'a, Message> = iced::Element<'a, Message, iced::Theme, Renderer>;

/// How things are shown: in which language, direction and colours.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Ui {
    pub(crate) colors: Colors,
    pub(crate) lang: Lang,
    pub(crate) clock: Clock,
    pub(crate) compact: bool,
}

impl Ui {
    /// A phrase in the language of the interface.
    pub(crate) const fn say(&self, phrase: Phrase) -> &'static str {
        phrase.get(self.lang)
    }

    /// Whether the interface runs from right to left.
    pub(crate) const fn rtl(&self) -> bool {
        self.lang.is_rtl()
    }

    /// The side where reading starts.
    pub(crate) const fn start(&self) -> Horizontal {
        if self.rtl() {
            Horizontal::Right
        } else {
            Horizontal::Left
        }
    }

    /// The side where reading ends.
    pub(crate) const fn end(&self) -> Horizontal {
        if self.rtl() {
            Horizontal::Left
        } else {
            Horizontal::Right
        }
    }

    /// Space on each side, clockwise from the top for left-to-right languages.
    pub(crate) const fn pad(&self, top: f32, end: f32, bottom: f32, start: f32) -> Padding {
        let (left, right) = if self.rtl() {
            (end, start)
        } else {
            (start, end)
        };
        Padding {
            top,
            right,
            bottom,
            left,
        }
    }

    /// Puts things next to each other in reading order.
    pub(crate) fn row<'a, Message: 'a>(
        &self,
        items: impl IntoIterator<Item = Element<'a, Message>>,
    ) -> Row<'a, Message> {
        Row::new(items.into_iter().collect(), self.rtl())
    }

    /// Text over as many lines as necessary.
    pub(crate) fn paragraph<'a>(
        &self,
        content: impl text::IntoFragment<'a>,
        text_size: f32,
        color: Color,
    ) -> Text<'a, iced::Theme, Renderer> {
        text(content)
            .size(text_size)
            .line_height(LineHeight::Relative(1.45))
            .color(color)
            .width(Fill)
            .align_x(self.start())
            .shaping(text::Shaping::Advanced)
    }

    /// Text in the middle, over as many lines as necessary.
    pub(crate) fn centered<'a>(
        &self,
        content: impl text::IntoFragment<'a>,
        text_size: f32,
        font: Font,
        color: Color,
    ) -> Text<'a, iced::Theme, Renderer> {
        self.paragraph(content, text_size, color)
            .font(font)
            .align_x(Center)
    }

    /// An explanation below something.
    pub(crate) fn hint<'a>(&self, phrase: Phrase) -> Text<'a, iced::Theme, Renderer> {
        self.paragraph(self.say(phrase), size::SMALL, self.colors.muted)
    }

    /// The colours of text fields.
    pub(crate) const fn field(&self) -> FieldColors {
        FieldColors {
            text: self.colors.text,
            placeholder: self.colors.faint,
            selection: self.colors.accent_soft,
            caret: self.colors.accent_text,
        }
    }

    /// A thin horizontal line.
    pub(crate) fn divider<'a, Message: 'a>(&self) -> Element<'a, Message> {
        let color = self.colors.border;
        container(Space::new().width(Fill).height(1.0))
            .style(move |_| container::background(color))
            .into()
    }

    /// A thin vertical line.
    pub(crate) fn vertical_divider<'a, Message: 'a>(&self) -> Element<'a, Message> {
        let color = self.colors.border;
        container(Space::new().width(1.0).height(Fill))
            .style(move |_| container::background(color))
            .into()
    }
}

/// A filled area with round corners and an optional outline.
pub(crate) fn filled(
    background: Color,
    radius: f32,
    outline: Option<Color>,
) -> impl Fn(&iced::Theme) -> container::Style {
    move |_| container::Style {
        background: Some(background.into()),
        border: outline.map_or_else(
            || border::rounded(radius),
            |color| Border {
                color,
                width: 1.0,
                radius: radius.into(),
            },
        ),
        ..container::Style::default()
    }
}

/// The logo, ready to be shown.
pub(crate) fn logo() -> image::Handle {
    static LOGO: LazyLock<image::Handle> = LazyLock::new(|| {
        let pixels = include_bytes!("../../../../assets/icon/logo-128.rgba");
        image::Handle::from_rgba(128, 128, pixels.as_slice())
    });
    LOGO.clone()
}

/// Takes up all the room between two things.
pub(crate) fn gap<'a, Message: 'a>() -> Element<'a, Message> {
    Space::new().width(Fill).into()
}
