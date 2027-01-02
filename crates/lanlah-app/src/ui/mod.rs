//! Building blocks of the interface.
//!
//! iced lays everything out from left to right and its text input does not
//! understand Arabic. The pieces in here do, and everything on screen is made of
//! them.

pub(crate) mod aside;
pub(crate) mod badge;
pub(crate) mod ballot;
pub(crate) mod beads;
mod blend;
pub(crate) mod block;
mod bond;
pub(crate) mod bowstring;
pub(crate) mod braid;
pub(crate) mod bubble;
pub(crate) mod choices;
pub(crate) mod cinema;
pub(crate) mod controls;
pub(crate) mod crowd;
pub(crate) mod desk;
pub(crate) mod easel;
pub(crate) mod emoji;
pub(crate) mod farewell;
pub(crate) mod field;
pub(crate) mod film;
pub(crate) mod floating;
pub(crate) mod flow;
pub(crate) mod fold;
pub(crate) mod fonts;
pub(crate) mod format;
pub(crate) mod gallery;
pub(crate) mod ghosts;
pub(crate) mod grid;
pub(crate) mod grow;
pub(crate) mod hint;
pub(crate) mod i18n;
pub(crate) mod icon;
pub(crate) mod icons;
pub(crate) mod letter;
pub(crate) mod line;
pub(crate) mod list;
pub(crate) mod logo;
pub(crate) mod loudness;
pub(crate) mod markup;
pub(crate) mod motion;
pub(crate) mod note;
pub(crate) mod opening;
pub(crate) mod orders;
pub(crate) mod pair;
pub(crate) mod parts;
pub(crate) mod passage;
pub(crate) mod pile;
pub(crate) mod press;
pub(crate) mod print;
pub(crate) mod prose;
pub(crate) mod rack;
pub(crate) mod reel;
pub(crate) mod row;
pub(crate) mod rows;
pub(crate) mod sample;
pub(crate) mod scene;
pub(crate) mod screens;
pub(crate) mod shaped;
pub(crate) mod shears;
pub(crate) mod showcase;
pub(crate) mod sign;
pub(crate) mod slider;
pub(crate) mod sparks;
pub(crate) mod stage;
pub(crate) mod steer;
pub(crate) mod steps;
pub(crate) mod switchboard;
pub(crate) mod table;
pub(crate) mod theme;
pub(crate) mod tile;
pub(crate) mod tint;
pub(crate) mod toggle;
pub(crate) mod tongue;
pub(crate) mod trace;
pub(crate) mod track;
pub(crate) mod turn;
pub(crate) mod twin;
pub(crate) mod wall;
pub(crate) mod whisper;
pub(crate) mod wire;

use iced::alignment::Horizontal;
use iced::keyboard::Key;
use iced::widget::{Space, container};
use iced::{Color, Fill, Padding};
use jiff::ZonedDateTime;
use lanlah_engine::settings::Clock;
use lanlah_engine::wire::clock::Clock as Time;

use crate::render::Renderer;
use field::FieldColors;
use i18n::{Lang, Phrase};
use passage::Passage;
use row::Row;
use theme::{Colors, size};

/// Anything that can be shown.
pub(crate) type Element<'a, Message> = iced::Element<'a, Message, iced::Theme, Renderer>;

/// The key somebody has pressed. On the number pad, that depends on Num Lock: `key` always says
/// where the arrow on it leads, and only `modified` knows that it is a digit right now.
pub(crate) const fn meant<'a>(key: &'a Key, modified: &'a Key) -> &'a Key {
    match (key, modified) {
        (Key::Named(_), Key::Character(_)) => modified,
        _ => key,
    }
}

/// How things are shown: in which language, direction and colours.
#[derive(Clone, Debug)]
pub(crate) struct Ui {
    pub(crate) colors: Colors,
    /// The colour of the line itself. It changes later than everything else, from below.
    pub(crate) wire: Color,
    pub(crate) lang: Lang,
    /// How times are written.
    pub(crate) clock: Clock,
    /// What time it is, even if the clock of this computer is wrong.
    pub(crate) time: Time,
    pub(crate) compact: bool,
}

impl Ui {
    /// A phrase in the language of the interface.
    pub(crate) fn say(&self, phrase: Phrase) -> &'static str {
        phrase.get(self.lang)
    }

    /// What time it is, in the user's time zone.
    pub(crate) fn now(&self) -> ZonedDateTime {
        i18n::local(self.time.now())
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

    /// The same in the reading order of what is in it, for instance a message.
    pub(crate) fn row_of<'a, Message: 'a>(
        is_rtl: bool,
        items: impl IntoIterator<Item = Element<'a, Message>>,
    ) -> Row<'a, Message> {
        Row::new(items.into_iter().collect(), is_rtl)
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

/// Takes up all the room between two things.
pub(crate) fn gap<'a, Message: 'a>() -> Element<'a, Message> {
    Space::new().width(Fill).into()
}
