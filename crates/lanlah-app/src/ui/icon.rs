//! Icons are glyphs of a small font, so they are sharp at any size.

use iced::widget::text::{LineHeight, Shaping};
use iced::widget::{Text, text};
use iced::{Center, Color, Font};

use super::icons;
use super::theme::Colors;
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

impl Colors {
    /// The colour of something that can be done: red if it ends or removes something, and none
    /// for everything else.
    pub(crate) fn ending(&self, icon: Icon) -> Option<Color> {
        self.meaning(icon).filter(|color| *color == self.bad)
    }

    /// The colour of an icon that means the same everywhere: green begins something or is done,
    /// red ends or removes something, violet shares, blue is something to look at or listen to,
    /// and yellow wants attention. Plain tools have none.
    ///
    /// It says what something is or what has happened. Among things that can be done, a single
    /// colour would look like a mistake, so there it is [`ending`](Self::ending) that counts.
    ///
    /// It is never the only sign. There is always the icon itself, and mostly a word.
    pub(crate) fn meaning(&self, icon: Icon) -> Option<Color> {
        const GOOD: [Icon; 6] = [
            icons::CHECK,
            icons::CIRCLE_CHECK,
            icons::PHONE,
            icons::PHONE_CALL,
            icons::PHONE_INCOMING,
            icons::PHONE_TWO,
        ];
        const BAD: [Icon; 8] = [
            icons::TRASH_2,
            icons::BAN,
            icons::LOG_OUT,
            icons::PHONE_OFF,
            icons::USER_MINUS,
            icons::USER_X,
            icons::CIRCLE_X,
            icons::CIRCLE_ALERT,
        ];
        const SHARE: [Icon; 5] = [
            icons::SCREEN_SHARE,
            icons::MONITOR,
            icons::MONITOR_UP,
            icons::CAST,
            icons::APP_WINDOW,
        ];
        const MEDIA: [Icon; 6] = [
            icons::IMAGE,
            icons::FILE_IMAGE,
            icons::FILE_PLAY,
            icons::FILE_HEADPHONE,
            icons::FILM,
            icons::VIDEO,
        ];
        const ALERT: [Icon; 7] = [
            icons::BELL,
            icons::FILE_ARCHIVE,
            icons::HAND,
            icons::STAR,
            icons::PIN,
            icons::TRIANGLE_ALERT,
            icons::SHIELD_ALERT,
        ];
        let among = |all: &[Icon]| all.contains(&icon);
        match icon {
            _ if among(&GOOD) => Some(self.good),
            _ if among(&BAD) => Some(self.bad),
            _ if among(&SHARE) => Some(self.share),
            _ if among(&MEDIA) => Some(self.media),
            _ if among(&ALERT) => Some(self.alert),
            _ => None,
        }
    }
}
