//! Colours, sizes and fonts.
//!
//! Every colour on screen comes from [`Colors`], so light and dark stay
//! consistent and nothing is left behind when the theme changes.

#![expect(
    clippy::unreadable_literal,
    reason = "colours are known by their six digits"
)]

use iced::font::{Family, Weight};
use iced::theme::Palette;
use iced::{Color, Font, Shadow, Theme, Vector, color};
use lanlah_engine::settings::Accent;

/// Regular text.
pub(crate) const SANS: Font = weight(Weight::Normal);
/// Names and buttons.
pub(crate) const MEDIUM: Font = weight(Weight::Medium);
/// Headings.
pub(crate) const SEMIBOLD: Font = weight(Weight::Semibold);
/// Emphasis inside messages.
pub(crate) const BOLD: Font = weight(Weight::Bold);
/// Code.
pub(crate) const MONO: Font = Font::with_name("LANlah Mono");
/// Emoji on their own. In other text they are found without this.
pub(crate) const EMOJI: Font = Font::with_name(super::fonts::EMOJI);

const fn weight(weight: Weight) -> Font {
    Font {
        family: Family::Name("LANlah Sans"),
        weight,
        ..Font::DEFAULT
    }
}

/// Text sizes.
pub(crate) mod size {
    /// Times, badges and hints.
    pub(crate) const TINY: f32 = 11.5;
    /// Secondary text.
    pub(crate) const SMALL: f32 = 12.5;
    /// Everything else.
    pub(crate) const BODY: f32 = 14.0;
    /// Titles of panels and dialogs.
    pub(crate) const TITLE: f32 = 16.0;
    /// Titles of pages.
    pub(crate) const HEADING: f32 = 21.0;
}

/// Corner radii.
pub(crate) mod radius {
    /// Badges and small buttons.
    pub(crate) const SMALL: f32 = 6.0;
    /// Rows, inputs and buttons.
    pub(crate) const MEDIUM: f32 = 9.0;
    /// Cards, menus and dialogs.
    pub(crate) const LARGE: f32 = 13.0;
}

/// Every colour of the interface.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Colors {
    /// Whether this is a dark theme.
    pub(crate) dark: bool,
    /// Behind the sidebar.
    pub(crate) window: Color,
    /// Behind conversations and settings.
    pub(crate) surface: Color,
    /// Behind inputs and cards.
    pub(crate) raised: Color,
    /// Behind menus and dialogs, which float above everything.
    pub(crate) floating: Color,
    /// Laid over whatever the pointer is on.
    pub(crate) hover: Color,
    /// Laid over whatever is pressed or selected.
    pub(crate) active: Color,
    /// Separates areas.
    pub(crate) border: Color,
    /// Primary text.
    pub(crate) text: Color,
    /// Secondary text.
    pub(crate) muted: Color,
    /// Placeholders and disabled controls.
    pub(crate) faint: Color,
    /// Buttons and highlights.
    pub(crate) accent: Color,
    /// Text and icons on [`Colors::accent`].
    pub(crate) on_accent: Color,
    /// Links and selected icons.
    pub(crate) accent_text: Color,
    /// Tints selections.
    pub(crate) accent_soft: Color,
    /// Good news and people who are online.
    pub(crate) success: Color,
    /// People who are idle, and warnings.
    pub(crate) warning: Color,
    /// Errors, and buttons that destroy something.
    pub(crate) danger: Color,
    /// Dims the window behind a dialog.
    pub(crate) scrim: Color,
}

impl Colors {
    /// The colours for a theme and accent.
    pub(crate) fn new(dark: bool, accent: Accent) -> Self {
        let (on_light, on_dark) = accent_colors(accent);
        let accent = if dark { on_dark } else { on_light };
        if dark {
            Self {
                dark,
                window: color!(0x111216),
                surface: color!(0x17181d),
                raised: color!(0x20222a),
                floating: color!(0x24262f),
                hover: Color::from_rgba8(255, 255, 255, 0.045),
                active: Color::from_rgba8(255, 255, 255, 0.085),
                border: Color::from_rgba8(255, 255, 255, 0.075),
                text: color!(0xeceef3),
                muted: color!(0xa0a5b3),
                faint: color!(0x6d7281),
                accent,
                on_accent: readable_on(accent),
                accent_text: mix(accent, Color::WHITE, 0.25),
                accent_soft: accent.scale_alpha(0.22),
                success: color!(0x3fbf82),
                warning: color!(0xe6a93c),
                danger: color!(0xf0565d),
                scrim: Color::from_rgba8(0, 0, 0, 0.55),
            }
        } else {
            Self {
                dark,
                window: color!(0xf1f2f6),
                surface: color!(0xffffff),
                raised: color!(0xf4f5f8),
                floating: color!(0xffffff),
                hover: Color::from_rgba8(20, 24, 44, 0.045),
                active: Color::from_rgba8(20, 24, 44, 0.085),
                border: Color::from_rgba8(20, 24, 44, 0.11),
                text: color!(0x191b22),
                muted: color!(0x5a6070),
                faint: color!(0x8b91a0),
                accent,
                on_accent: readable_on(accent),
                accent_text: mix(accent, Color::BLACK, 0.12),
                accent_soft: accent.scale_alpha(0.14),
                success: color!(0x1f9d61),
                warning: color!(0xb97a0a),
                danger: color!(0xd93a42),
                scrim: Color::from_rgba8(20, 22, 34, 0.38),
            }
        }
    }

    /// The colour of somebody's avatar and name.
    pub(crate) fn person(&self, hue: u16) -> Color {
        let (saturation, mut lightness, step) = if self.dark {
            (0.6, 0.62, 0.02)
        } else {
            (0.62, 0.44, -0.02)
        };
        loop {
            let color = from_hsl(f32::from(hue % 360), saturation, lightness);
            if !(0.15..0.9).contains(&lightness) || contrast(color, self.surface) >= 4.5 {
                return color;
            }
            lightness += step;
        }
    }

    /// The colour behind somebody's initials, which are white.
    pub(crate) fn avatar(&self, hue: u16) -> Color {
        let saturation = if self.dark { 0.5 } else { 0.58 };
        let mut lightness = 0.56;
        loop {
            let color = from_hsl(f32::from(hue % 360), saturation, lightness);
            // Yellow and green look brighter than blue of the same lightness.
            if lightness < 0.2 || contrast(color, Color::WHITE) >= 3.4 {
                return color;
            }
            lightness -= 0.02;
        }
    }

    /// The track of a switch that is off.
    pub(crate) fn switch_off(&self) -> Color {
        mix(self.surface, self.muted, if self.dark { 0.4 } else { 0.55 })
    }

    /// The shadow of menus and dialogs.
    pub(crate) fn shadow(&self) -> Shadow {
        Shadow {
            color: Color::from_rgba8(0, 0, 0, if self.dark { 0.45 } else { 0.18 }),
            offset: Vector::new(0.0, 6.0),
            blur_radius: 24.0,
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
                background: self.surface,
                text: self.text,
                primary: self.accent,
                success: self.success,
                warning: self.warning,
                danger: self.danger,
            },
        )
    }
}

/// An accent on light and on dark surfaces.
pub(crate) fn accent_colors(accent: Accent) -> (Color, Color) {
    match accent {
        Accent::Indigo => (color!(0x5557e0), color!(0x6c6ef5)),
        Accent::Blue => (color!(0x1d6fe0), color!(0x3d8bfa)),
        Accent::Teal => (color!(0x0c8580), color!(0x24b3aa)),
        Accent::Green => (color!(0x1c8a50), color!(0x35b26f)),
        Accent::Amber => (color!(0xa9700a), color!(0xe3a63a)),
        Accent::Orange => (color!(0xc9540f), color!(0xf07f45)),
        Accent::Rose => (color!(0xcf3563), color!(0xef5f8d)),
        Accent::Graphite => (color!(0x474d5c), color!(0x9aa2b4)),
    }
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

/// Black or white, whichever is easier to read on `background`.
pub(crate) fn readable_on(background: Color) -> Color {
    if contrast(background, Color::WHITE) >= 3.2 {
        Color::WHITE
    } else {
        color!(0x14151a)
    }
}

/// The contrast ratio of two opaque colours as defined by WCAG.
fn contrast(a: Color, b: Color) -> f32 {
    let (a, b) = (luminance(a), luminance(b));
    (a.max(b) + 0.05) / (a.min(b) + 0.05)
}

fn luminance(color: Color) -> f32 {
    let [r, g, b, _] = color.into_linear();
    0.2126 * r + 0.7152 * g + 0.0722 * b
}

fn from_hsl(hue: f32, saturation: f32, lightness: f32) -> Color {
    let chroma = saturation * lightness.min(1.0 - lightness);
    let channel = |n: f32| {
        let k = (n + hue / 30.0) % 12.0;
        lightness - chroma * (k - 3.0).min(9.0 - k).clamp(-1.0, 1.0)
    };
    Color::from_rgb(channel(0.0), channel(8.0), channel(4.0))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn on(background: Color, overlay: Color) -> Color {
        Color {
            a: 1.0,
            ..mix(background, overlay, overlay.a)
        }
    }

    #[test]
    fn text_is_readable_in_every_theme() {
        for dark in [false, true] {
            for accent in Accent::ALL {
                let c = Colors::new(dark, accent);
                for surface in [c.window, c.surface, c.raised, c.floating] {
                    assert!(contrast(c.text, surface) >= 10.0, "text {dark} {accent:?}");
                    assert!(contrast(c.muted, surface) >= 4.5, "muted {dark} {accent:?}");
                    assert!(
                        contrast(c.accent_text, surface) >= 4.0,
                        "link {dark} {accent:?}"
                    );
                    assert!(contrast(c.danger, surface) >= 3.9, "danger {dark}");
                    let selected = on(surface, c.active);
                    assert!(contrast(c.text, selected) >= 9.0, "selected {dark}");
                }
                assert!(
                    contrast(c.on_accent, c.accent) >= 3.2,
                    "button {dark} {accent:?}"
                );
            }
        }
    }

    #[test]
    fn names_are_readable_in_every_hue() {
        for dark in [false, true] {
            let c = Colors::new(dark, Accent::Indigo);
            for hue in 0..360 {
                let ratio = contrast(c.person(hue), c.surface);
                assert!(ratio >= 4.4, "hue {hue}, dark {dark}: {ratio}");
                let initials = contrast(c.avatar(hue), Color::WHITE);
                assert!(initials >= 3.2, "avatar {hue}, dark {dark}: {initials}");
            }
        }
    }

    #[test]
    fn hues_are_converted_correctly() {
        assert_eq!(from_hsl(0.0, 1.0, 0.5), Color::from_rgb(1.0, 0.0, 0.0));
        assert_eq!(from_hsl(120.0, 1.0, 0.5), Color::from_rgb(0.0, 1.0, 0.0));
        assert_eq!(from_hsl(240.0, 1.0, 0.5), Color::from_rgb(0.0, 0.0, 1.0));
    }
}
