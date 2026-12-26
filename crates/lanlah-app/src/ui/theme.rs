//! Colours, sizes and fonts.
//!
//! There are two colours: what everything is written with and the line. All the
//! others are mixed from the sheet they lie on, so light and dark stay
//! consistent. Red and green only appear where something failed or worked.

#![expect(
    clippy::unreadable_literal,
    reason = "colours are known by their six digits"
)]

use iced::font::{Family, Weight};
use iced::theme::Palette;
use iced::{Color, Font, Theme, color};
use lanlah_engine::settings::{Sheet, Wire};

use super::markup::Shade;

/// Regular text.
pub(crate) const SANS: Font = font("LANlah Sans", Weight::Normal);
/// Buttons, and whatever is chosen.
pub(crate) const MEDIUM: Font = font("LANlah Sans", Weight::Medium);
/// Emphasis inside messages.
pub(crate) const BOLD: Font = font("LANlah Sans", Weight::Bold);
/// Large letters, numbers and titles. The larger they are, the lighter.
pub(crate) const DISPLAY: Font = font("LANlah Display", Weight::Normal);
/// Names.
pub(crate) const NAME: Font = font("LANlah Display", Weight::Medium);
/// Names that want attention.
pub(crate) const LOUD: Font = font("LANlah Display", Weight::Semibold);
/// Code.
pub(crate) const MONO: Font = Font::with_name("LANlah Mono");
/// Emoji on their own. In other text they are found without this.
pub(crate) const EMOJI: Font = Font::with_name(super::fonts::EMOJI);
/// Emoji in the colour of the text.
pub(crate) const EMBLEM: Font = Font::with_name(super::fonts::EMBLEM);

const fn font(family: &'static str, weight: Weight) -> Font {
    Font {
        family: Family::Name(family),
        weight,
        ..Font::DEFAULT
    }
}

/// Text sizes.
pub(crate) mod size {
    /// Times and remarks.
    pub(crate) const TINY: f32 = 12.0;
    /// Secondary text.
    pub(crate) const SMALL: f32 = 13.0;
    /// Everything else.
    pub(crate) const BODY: f32 = 15.0;
    /// Names that want attention.
    pub(crate) const LOUD: f32 = 17.5;
    /// The conversation that is open.
    pub(crate) const TITLE: f32 = 23.0;
    /// What a dialog or page is about.
    pub(crate) const LARGE: f32 = 32.0;
}

/// Every colour of the interface.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Colors {
    /// Whether this is a dark theme.
    pub(crate) dark: bool,
    /// What everything is written on.
    pub(crate) sheet: Color,
    /// Menus and dialogs, which lie on the sheet.
    pub(crate) raised: Color,
    /// Laid over whatever the pointer is on.
    pub(crate) hover: Color,
    /// Laid over whatever is pressed, or has its menu open.
    pub(crate) pressed: Color,
    /// Laid over what is behind a dialog.
    pub(crate) veil: Color,
    /// Text and icons.
    pub(crate) ink: Color,
    /// Text and icons that stand back.
    pub(crate) muted: Color,
    /// What cannot be used, and lines nobody has to see.
    pub(crate) faint: Color,
    /// The line, and whatever hangs on it.
    pub(crate) line: Color,
    /// Text and icons on [`Colors::line`].
    pub(crate) on_line: Color,
    /// Behind selected text.
    pub(crate) selection: Color,
    /// Something worked.
    pub(crate) good: Color,
    /// Something failed, or destroys something.
    pub(crate) bad: Color,
}

impl Colors {
    /// The colours for a theme.
    pub(crate) fn new(dark: bool, sheet: Sheet, wire: Wire) -> Self {
        let (day, night) = sheet_colors(sheet);
        // By day the dark sheet writes on the light one, by night the other way
        // round.
        let (sheet, ink) = if dark {
            (night, mix(night, Color::WHITE, 0.9))
        } else {
            (day, mix(night, Color::BLACK, 0.25))
        };
        let line = if wire == Wire::Silver {
            ink
        } else {
            wire_color(wire, dark)
        };
        Self {
            dark,
            sheet,
            raised: if dark {
                mix(sheet, Color::WHITE, 0.065)
            } else {
                mix(sheet, Color::WHITE, 0.62)
            },
            hover: ink.scale_alpha(0.06),
            pressed: ink.scale_alpha(0.115),
            veil: sheet.scale_alpha(0.7),
            ink,
            muted: mix(ink, sheet, if dark { 0.34 } else { 0.3 }),
            faint: mix(ink, sheet, 0.62),
            line,
            on_line: sheet,
            selection: line.scale_alpha(0.28),
            good: if dark {
                color!(0x6fd3a0)
            } else {
                color!(0x146b47)
            },
            bad: if dark {
                color!(0xff8590)
            } else {
                color!(0xab1235)
            },
        }
    }

    /// The colour of a piece of code, if it differs from that of the text.
    pub(crate) fn shade(&self, shade: Shade) -> Option<Color> {
        match shade {
            Shade::Plain => None,
            Shade::Comment => Some(self.muted),
            Shade::Keyword => Some(self.line),
            Shade::Value => Some(mix(self.ink, self.line, 0.5)),
            Shade::Added => Some(self.good),
            Shade::Removed => Some(self.bad),
        }
    }

    /// iced's own theme, for the few widgets that are used as they come.
    pub(crate) fn theme(&self) -> Theme {
        Theme::custom(
            if self.dark {
                "LANlah dark"
            } else {
                "LANlah light"
            },
            Palette {
                background: self.sheet,
                text: self.ink,
                primary: self.line,
                success: self.good,
                warning: self.line,
                danger: self.bad,
            },
        )
    }
}

/// A sheet by day and by night.
fn sheet_colors(sheet: Sheet) -> (Color, Color) {
    match sheet {
        Sheet::Verdigris => (color!(0xdfe5e0), color!(0x182120)),
        Sheet::Night => (color!(0xe2e4ec), color!(0x1b1d26)),
        Sheet::Umber => (color!(0xeae4db), color!(0x231e1b)),
        Sheet::Graphite => (color!(0xe5e6e5), color!(0x1c1d1e)),
    }
}

/// A line on a dark or a light sheet.
pub(crate) fn wire_color(wire: Wire, dark: bool) -> Color {
    let (by_day, by_night) = match wire {
        Wire::Copper => (color!(0x9f4417), color!(0xe98b55)),
        Wire::Silver => (color!(0x1c2121), color!(0xe8e9e9)),
        Wire::Brass => (color!(0x735300), color!(0xd9b45b)),
        Wire::Cobalt => (color!(0x2b46c4), color!(0x93a8ff)),
        Wire::Jade => (color!(0x0b6644), color!(0x63cb9b)),
        Wire::Rose => (color!(0xa92158), color!(0xf08aa8)),
    };
    if dark { by_night } else { by_day }
}

/// Blends `amount` of `other` into `base`.
pub(crate) fn mix(base: Color, other: Color, amount: f32) -> Color {
    let blend = |a: f32, b: f32| a + (b - a) * amount;
    Color {
        r: blend(base.r, other.r),
        g: blend(base.g, other.g),
        b: blend(base.b, other.b),
        a: base.a,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The contrast ratio of two opaque colours as defined by WCAG.
    fn contrast(a: Color, b: Color) -> f32 {
        let luminance = |color: Color| {
            let [r, g, b, _] = color.into_linear();
            0.2126 * r + 0.7152 * g + 0.0722 * b
        };
        let (a, b) = (luminance(a), luminance(b));
        (a.max(b) + 0.05) / (a.min(b) + 0.05)
    }

    fn on(background: Color, overlay: Color) -> Color {
        Color {
            a: 1.0,
            ..mix(background, overlay, overlay.a)
        }
    }

    #[test]
    fn everything_is_readable_on_every_sheet() {
        for dark in [false, true] {
            for sheet in Sheet::ALL {
                for wire in Wire::ALL {
                    let c = Colors::new(dark, sheet, wire);
                    let name = format!("{sheet:?}, {wire:?}, dark: {dark}");
                    let check = |what: &str, text, behind, least: f32| {
                        let ratio = contrast(text, behind);
                        assert!(ratio >= least, "{what} on {name}: {ratio}");
                    };
                    for behind in [c.sheet, c.raised] {
                        check("ink", c.ink, behind, 11.0);
                        check("ink under the pointer", c.ink, on(behind, c.pressed), 7.0);
                        check("muted", c.muted, behind, 4.5);
                        check("muted under the pointer", c.muted, on(behind, c.hover), 4.5);
                        check("line", c.line, behind, 4.5);
                        check("good", c.good, behind, 4.5);
                        check("bad", c.bad, behind, 4.5);
                        check("selected text", c.ink, on(behind, c.selection), 5.0);
                    }
                    check("a button", c.on_line, c.line, 4.5);
                }
            }
        }
    }

    #[test]
    fn failure_does_not_look_like_the_line() {
        for dark in [false, true] {
            for wire in Wire::ALL {
                let c = Colors::new(dark, Sheet::default(), wire);
                let distance = (c.bad.r - c.line.r).abs()
                    + (c.bad.g - c.line.g).abs()
                    + (c.bad.b - c.line.b).abs();
                // Rose is a choice; there, words and icons have to do.
                assert!(distance > 0.2 || wire == Wire::Rose, "{wire:?}: {distance}");
            }
        }
    }
}
