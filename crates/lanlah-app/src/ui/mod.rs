//! Building blocks of the interface.
//!
//! iced lays everything out from left to right and its text input does not
//! understand Arabic. The pieces in here do, and everything on screen is made of
//! them.

pub(crate) mod block;
pub(crate) mod bowstring;
pub(crate) mod choices;
pub(crate) mod controls;
pub(crate) mod crowd;
pub(crate) mod field;
pub(crate) mod floating;
pub(crate) mod fonts;
pub(crate) mod hook;
pub(crate) mod i18n;
pub(crate) mod icon;
#[expect(dead_code, reason = "generated for all planned features")]
pub(crate) mod icons;
pub(crate) mod letter;
pub(crate) mod line;
pub(crate) mod list;
pub(crate) mod markup;
pub(crate) mod motion;
pub(crate) mod passage;
pub(crate) mod prose;
pub(crate) mod row;
pub(crate) mod shaped;
pub(crate) mod slider;
pub(crate) mod stage;
pub(crate) mod switchboard;
pub(crate) mod theme;
pub(crate) mod tile;
pub(crate) mod toggle;
pub(crate) mod wire;

use std::sync::LazyLock;

use iced::advanced::image;
use iced::alignment::Horizontal;
use iced::widget::{Space, container};
use iced::{Color, Fill, Padding};
use lanlah_engine::settings::Clock;

use crate::render::Renderer;
use field::FieldColors;
use i18n::{Lang, Phrase};
use passage::Passage;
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
    pub(crate) fn paragraph(
        &self,
        content: impl Into<String>,
        text_size: f32,
        color: Color,
    ) -> Passage {
        Passage::new(content, text_size, color, self.rtl())
    }

    /// An explanation below something.
    pub(crate) fn hint(&self, phrase: Phrase) -> Passage {
        self.paragraph(self.say(phrase), size::SMALL, self.colors.muted)
    }

    /// The colours of text fields.
    pub(crate) const fn field(&self) -> FieldColors {
        FieldColors {
            text: self.colors.ink,
            placeholder: self.colors.muted,
            selection: self.colors.selection,
            caret: self.colors.line,
        }
    }
}

/// A filled area.
pub(crate) fn filled(background: Color) -> impl Fn(&iced::Theme) -> container::Style {
    move |_| container::background(background)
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
