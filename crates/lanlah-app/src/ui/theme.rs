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
use iced::time::Instant;
use iced::{Color, Font, Theme, color};
use lanlah_engine::settings::{Sheet, Wire};
use lanlah_plugins::looks::{Colours, Rgb};

use lanlah_engine::wire::control::Availability;

use super::markup::Shade;
use super::motion::{self, Pace, gently};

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
    /// How dark it is: 0 by day, 1 by night, and in between while one becomes the other.
    night: f32,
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
    /// What cannot be used, thin lines, and the edges of whatever can be pressed. All of that can
    /// still be told from what it lies on.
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
    /// Screens that are shared, and whoever shares one.
    pub(crate) share: Color,
    /// Pictures, films and sounds.
    pub(crate) media: Color,
    /// Something wants attention, or is worth keeping.
    pub(crate) alert: Color,
    /// Below somebody who can be reached.
    there: Color,
    /// Below somebody who has stepped away.
    away: Color,
    /// Below somebody who does not want to be disturbed.
    busy: Color,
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
            // Nothing is written in black, which would be too hard on white.
            let night = if night == Color::BLACK {
                GRAPHITE
            } else {
                night
            };
            (day, mix(night, Color::BLACK, 0.25))
        };
        Self::mixed(dark, sheet, ink, line_color(wire, dark, ink))
    }

    /// The colours that somebody else has chosen. Whatever could not be read that way comes
    /// closer to black or white until it can be, so nobody ends up in front of a window in which
    /// they cannot find the way back.
    pub(crate) fn made(dark: bool, colours: &Colours, wire: Wire) -> Self {
        let palette = if dark { &colours.dark } else { &colours.light };
        let color = |Rgb([r, g, b])| Color::from_rgb8(r, g, b);
        // What everything is written on goes one way, and what is written the other way.
        let (near, far) = if dark {
            (Color::BLACK, Color::WHITE)
        } else {
            (Color::WHITE, Color::BLACK)
        };
        let ground = |wanted, least| toward(wanted, near, |color| contrast(color, far) >= least);
        let sheet = ground(color(palette.sheet), 14.0);
        let legible = |wanted, behind: &[Color], least| {
            toward(wanted, far, |color| {
                behind
                    .iter()
                    .all(|behind| contrast(color, *behind) >= least)
            })
        };
        let mixed = Self::mixed(dark, sheet, color(palette.ink), Color::BLACK);
        let raised = ground(palette.raised.map_or(mixed.raised, color), 11.0);
        let sheets = [sheet, raised];
        let ink = legible(color(palette.ink), &sheets, 9.0);
        let line = match wire {
            Wire::Added => color(palette.line),
            wire => line_color(wire, dark, ink),
        };
        let line = legible(line, &sheets, 4.6);
        let mixed = Self::mixed(dark, sheet, ink, line);
        // Somebody may be pointing at it.
        let under_pointer = sheets.map(|sheet| covered(sheet, mixed.hover));
        let muted = palette.muted.map_or(mixed.muted, color);
        let muted = legible(muted, &[sheets, under_pointer].concat(), 4.6);
        // Selected text has to be readable as well.
        let shares = (0..=28_u8).rev().map(|share| f32::from(share) / 100.0);
        let selections = shares.map(|share| line.scale_alpha(share));
        let is_fine = |selection: &Color| {
            let mut sheets = sheets.into_iter();
            sheets.all(|sheet| contrast(ink, covered(sheet, *selection)) >= 5.0)
        };
        Self {
            raised,
            muted,
            selection: { selections }.find(is_fine).unwrap_or(mixed.selection),
            good: legible(palette.good.map_or(mixed.good, color), &sheets, 4.6),
            bad: legible(palette.bad.map_or(mixed.bad, color), &sheets, 4.6),
            faint: legible(mixed.faint, &sheets, EDGE),
            share: legible(mixed.share, &sheets, 4.6),
            media: legible(mixed.media, &sheets, 4.6),
            alert: legible(mixed.alert, &sheets, 4.6),
            there: legible(mixed.there, &sheets, 4.6),
            away: legible(mixed.away, &sheets, 4.6),
            busy: legible(mixed.busy, &sheets, 4.6),
            ..mixed
        }
    }

    /// Everything that follows from what is written on, with what, and the line.
    fn mixed(dark: bool, sheet: Color, ink: Color, line: Color) -> Self {
        let raised = if dark {
            // Next to black, a little light is nearly nothing.
            let share = if sheet == Color::BLACK { 0.1 } else { 0.065 };
            mix(sheet, Color::WHITE, share)
        } else if contrast(sheet, Color::WHITE) < 1.05 {
            // Nothing is lighter than white, and one should see where a menu ends.
            mix(sheet, ink, 0.05)
        } else {
            mix(sheet, Color::WHITE, 0.62)
        };
        Self {
            night: if dark { 1.0 } else { 0.0 },
            sheet,
            raised,
            hover: ink.scale_alpha(0.06),
            pressed: ink.scale_alpha(0.115),
            veil: sheet.scale_alpha(0.7),
            ink,
            muted: mix(ink, sheet, if dark { 0.34 } else { 0.3 }),
            faint: toward(mix(ink, sheet, 0.62), ink, |color| {
                contrast(color, sheet).min(contrast(color, raised)) >= EDGE
            }),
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
            share: share_color(dark, line),
            media: if dark {
                color!(0x7db6f0)
            } else {
                color!(0x1d5a9c)
            },
            alert: if dark {
                color!(0xe5c065)
            } else {
                color!(0x7a5200)
            },
            // There can be many of them at once, so they are quieter than good and bad news.
            there: if dark {
                color!(0x7cc29c)
            } else {
                color!(0x226a48)
            },
            away: if dark {
                color!(0xddbd6e)
            } else {
                color!(0x75530c)
            },
            busy: if dark {
                color!(0xe87f84)
            } else {
                color!(0xa8384a)
            },
        }
    }

    /// The colour of the line below somebody, depending on whether they want to be reached. Its
    /// pattern says the same, so nothing depends on seeing colours.
    pub(crate) const fn mode(&self, availability: Availability) -> Color {
        match availability {
            Availability::Online => self.there,
            Availability::Idle => self.away,
            Availability::Busy => self.busy,
            Availability::Hidden => self.muted,
        }
    }

    /// What is on the way from these colours to others, at a share from 0 to 1.
    #[must_use]
    fn toward(&self, other: &Self, share: f32) -> Self {
        let mix = |from: Color, to: Color| {
            let a = from.a + (to.a - from.a) * share;
            Color {
                a,
                ..mix(from, to, share)
            }
        };
        Self {
            night: self.night + (other.night - self.night) * share,
            sheet: mix(self.sheet, other.sheet),
            raised: mix(self.raised, other.raised),
            hover: mix(self.hover, other.hover),
            pressed: mix(self.pressed, other.pressed),
            veil: mix(self.veil, other.veil),
            ink: mix(self.ink, other.ink),
            muted: mix(self.muted, other.muted),
            faint: mix(self.faint, other.faint),
            line: mix(self.line, other.line),
            on_line: mix(self.on_line, other.on_line),
            selection: mix(self.selection, other.selection),
            good: mix(self.good, other.good),
            bad: mix(self.bad, other.bad),
            share: mix(self.share, other.share),
            media: mix(self.media, other.media),
            alert: mix(self.alert, other.alert),
            there: mix(self.there, other.there),
            away: mix(self.away, other.away),
            busy: mix(self.busy, other.busy),
        }
    }

    /// Whether this is a dark theme.
    pub(crate) fn is_dark(&self) -> bool {
        self.night >= 0.5
    }

    /// The line where the user is heard, for everybody who cannot see whether it swings. It is
    /// never mistaken for the usual one.
    pub(crate) fn heard(&self) -> Color {
        if is_apart(self.good, self.line) {
            self.good
        } else {
            self.ink
        }
    }

    /// What the line would look like with another one of our colours.
    pub(crate) fn wire(&self, wire: Wire) -> Color {
        mix(wire_color(wire, false), wire_color(wire, true), self.night)
    }

    /// The letter of somebody who has chosen this colour for their line.
    pub(crate) fn letter(&self, wire: Wire) -> Color {
        if wire == Wire::Silver {
            self.ink
        } else {
            self.wire(wire)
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
            if self.is_dark() {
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

/// The least contrast of an edge that shows where something can be pressed, as in WCAG 1.4.11.
const EDGE: f32 = 3.05;

/// The colour of whatever is shared. It lies between cobalt and rose, as far from both as it can
/// be, so that it is never mistaken for a line or for the letter of anybody. Only colours that
/// somebody has made can come too close to it.
fn share_color(dark: bool, line: Color) -> Color {
    let [purple, blue] = if dark {
        [color!(0xdd98fa), color!(0x7db6f0)]
    } else {
        [color!(0x932aa6), color!(0x1d5a9c)]
    };
    if distance(purple, line) > SHARED {
        purple
    } else {
        blue
    }
}

/// The least distance between what is shared and a line.
const SHARED: f32 = 0.36;

/// Whether nobody takes one colour for the other, so they can mean something else.
pub(crate) fn is_apart(a: Color, b: Color) -> bool {
    distance(a, b) >= 0.45
}

/// How far two colours are apart.
pub(super) fn distance(a: Color, b: Color) -> f32 {
    (a.r - b.r).abs() + (a.g - b.g).abs() + (a.b - b.b).abs()
}

/// How long one set of colours takes to become another, in seconds.
const FADE: f32 = 0.36;

/// The colours of the interface, which change while one watches.
#[derive(Clone, Debug)]
pub(crate) struct Fade {
    from: Colors,
    to: Colors,
    /// How far they have come, from 0 to 1.
    share: f32,
    pace: Pace,
}

impl Fade {
    /// They are what they are.
    pub(crate) const fn at(colors: &Colors) -> Self {
        Self {
            from: *colors,
            to: *colors,
            share: 1.0,
            pace: Pace::resting(),
        }
    }

    /// Goes to other colours, from wherever it is by now.
    pub(crate) fn aim(&mut self, colors: &Colors) {
        if *colors == self.to {
            return;
        }
        if !motion::is_allowed() {
            *self = Self::at(colors);
            return;
        }
        *self = Self {
            from: self.colors(),
            to: *colors,
            share: 0.0,
            pace: Pace::resting(),
        };
    }

    /// Goes on to the next picture.
    pub(crate) fn go_on(&mut self, now: Instant) {
        self.share = (self.share + self.pace.tick(now) / FADE).min(1.0);
    }

    /// Whether another picture is needed.
    pub(crate) fn is_moving(&self) -> bool {
        self.share < 1.0
    }

    /// What everything looks like right now.
    pub(crate) fn colors(&self) -> Colors {
        if !self.is_moving() {
            return self.to;
        }
        self.from.toward(&self.to, gently(self.share))
    }

    /// The colour of the line in the end. It takes its own time, see
    /// [`super::switchboard::Switchboard`].
    pub(crate) const fn line(&self) -> Color {
        self.to.line
    }
}

/// The sheet without any colour, by night.
const GRAPHITE: Color = color!(0x1c1d1e);

/// A sheet by day and by night.
fn sheet_colors(sheet: Sheet) -> (Color, Color) {
    match sheet {
        Sheet::Verdigris => (color!(0xdfe5e0), color!(0x182120)),
        Sheet::Night => (color!(0xe2e4ec), color!(0x1b1d26)),
        Sheet::Umber => (color!(0xeae4db), color!(0x231e1b)),
        Sheet::Graphite => (color!(0xe5e6e5), GRAPHITE),
        Sheet::Black => (Color::WHITE, Color::BLACK),
    }
}

/// The colour of the line. Silver is like the text.
fn line_color(wire: Wire, dark: bool, ink: Color) -> Color {
    if wire == Wire::Silver {
        ink
    } else {
        wire_color(wire, dark)
    }
}

/// A line on a dark or a light sheet.
fn wire_color(wire: Wire, dark: bool) -> Color {
    let (by_day, by_night) = match wire {
        // The colours it belongs to are gone.
        Wire::Copper | Wire::Added => (color!(0x9f4417), color!(0xe98b55)),
        Wire::Silver => (color!(0x1c2121), color!(0xe8e9e9)),
        Wire::Brass => (color!(0x735300), color!(0xd9b45b)),
        Wire::Cobalt => (color!(0x2b46c4), color!(0x93a8ff)),
        Wire::Jade => (color!(0x0b6644), color!(0x63cb9b)),
        Wire::Rose => (color!(0xa92158), color!(0xf08aa8)),
        Wire::Turquoise => (color!(0x00616a), color!(0x4fc4cf)),
        Wire::Sky => (color!(0x085f91), color!(0x6ec5f7)),
        Wire::Olive => (color!(0x4c5f00), color!(0xb4c64f)),
        Wire::Clay => (color!(0x63342c), color!(0xe8bdb0)),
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

/// The contrast ratio of two opaque colours as defined by WCAG.
fn contrast(a: Color, b: Color) -> f32 {
    let luminance = |color: Color| {
        let [r, g, b, _] = color.into_linear();
        0.2126 * r + 0.7152 * g + 0.0722 * b
    };
    let (a, b) = (luminance(a), luminance(b));
    (a.max(b) + 0.05) / (a.min(b) + 0.05)
}

/// What a colour looks like with another one laid over it that one can see through.
fn covered(background: Color, overlay: Color) -> Color {
    Color {
        a: 1.0,
        ..mix(background, overlay, overlay.a)
    }
}

/// Moves a colour as little as possible toward another one until it is good enough.
fn toward(color: Color, other: Color, is_fine: impl Fn(Color) -> bool) -> Color {
    let mut steps = (0..=100_u8).map(|step| mix(color, other, f32::from(step) / 100.0));
    steps.find(|color| is_fine(*color)).unwrap_or(other)
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use lanlah_plugins::looks::Palette;
    use proptest::prelude::*;

    use super::*;

    const MODES: [Availability; 4] = [
        Availability::Online,
        Availability::Idle,
        Availability::Busy,
        Availability::Hidden,
    ];

    /// Whether everything can be read, and what is in the way if not.
    fn check(c: &Colors, name: &str, ink: [f32; 2]) {
        let check = |what: &str, text, behind, least: f32| {
            let ratio = contrast(text, behind);
            assert!(ratio >= least, "{what} on {name}: {ratio}");
        };
        for behind in [c.sheet, c.raised] {
            check("ink", c.ink, behind, ink[0]);
            check(
                "ink under the pointer",
                c.ink,
                covered(behind, c.pressed),
                ink[1],
            );
            check("muted", c.muted, behind, 4.5);
            check(
                "muted under the pointer",
                c.muted,
                covered(behind, c.hover),
                4.5,
            );
            check("line", c.line, behind, 4.5);
            check("good", c.good, behind, 4.5);
            check("bad", c.bad, behind, 4.5);
            check("share", c.share, behind, 4.5);
            check("media", c.media, behind, 4.5);
            check("alert", c.alert, behind, 4.5);
            check("an edge", c.faint, behind, 3.0);
            for mode in MODES {
                check("a mode", c.mode(mode), behind, 4.5);
            }
            check("selected text", c.ink, covered(behind, c.selection), 4.9);
        }
        check("a button", c.on_line, c.line, 4.5);
    }

    #[test]
    fn everything_is_readable_on_every_sheet() {
        for dark in [false, true] {
            for sheet in Sheet::ALL {
                for wire in Wire::ALL {
                    let colors = Colors::new(dark, sheet, wire);
                    let name = format!("{sheet:?}, {wire:?}, dark: {dark}");
                    check(&colors, &name, [11.0, 7.0]);
                }
            }
        }
    }

    #[test]
    fn black_is_black_and_menus_can_be_told_from_it() {
        for (dark, sheet) in [(true, Color::BLACK), (false, Color::WHITE)] {
            let colors = Colors::new(dark, Sheet::Black, Wire::Copper);
            assert_eq!(colors.sheet, sheet);
            assert!(contrast(colors.raised, sheet) > 1.08, "dark: {dark}");
        }
    }

    /// Any colours at all, and often those that do not go together.
    fn colours() -> impl Strategy<Value = Palette> {
        let rgb = || {
            prop_oneof![
                any::<[u8; 3]>().prop_map(Rgb),
                (0..=8_u8).prop_map(|step| Rgb([step.saturating_mul(32); 3])),
            ]
        };
        let maybe = || proptest::option::of(rgb());
        (rgb(), rgb(), rgb(), maybe(), maybe(), maybe(), maybe()).prop_map(
            |(sheet, ink, line, raised, muted, good, bad)| Palette {
                sheet,
                ink,
                line,
                raised,
                muted,
                good,
                bad,
            },
        )
    }

    proptest! {
        #[test]
        fn whatever_somebody_chooses_can_be_read(light in colours(), dark in colours()) {
            let colours = Colours { light, dark };
            for is_dark in [false, true] {
                for wire in Wire::ALL.into_iter().chain([Wire::Added]) {
                    let colors = Colors::made(is_dark, &colours, wire);
                    let name = format!("{colours:?}, {wire:?}, dark: {is_dark}");
                    check(&colors, &name, [8.9, 5.5]);
                    // The names of others stand next to their letters, which are large.
                    for behind in [colors.sheet, colors.raised] {
                        let contrast = contrast(colors.letter(wire), behind);
                        assert!(contrast >= 3.0, "{name}: a letter, {contrast}");
                    }
                }
            }
        }
    }

    #[test]
    fn colours_that_can_be_read_stay_as_they_are() {
        let rgb = |text: &str| Rgb::try_from(text.to_owned()).unwrap();
        let palette = |sheet, ink, line| Palette {
            sheet: rgb(sheet),
            ink: rgb(ink),
            line: rgb(line),
            raised: None,
            muted: None,
            good: None,
            bad: None,
        };
        let sand = Colours {
            light: palette("#f2ecdf", "#1c1a16", "#2b46c4"),
            dark: palette("#1f1c16", "#efe9db", "#93a8ff"),
        };
        for (is_dark, palette) in [(false, sand.light), (true, sand.dark)] {
            let colors = Colors::made(is_dark, &sand, Wire::Added);
            let wanted = [palette.sheet, palette.ink, palette.line];
            let wanted = wanted.map(|Rgb([r, g, b])| Color::from_rgb8(r, g, b));
            assert_eq!([colors.sheet, colors.ink, colors.line], wanted);
            assert_eq!(colors.is_dark(), is_dark);
            // Whoever likes another line better gets it.
            let jade = Colors::made(is_dark, &sand, Wire::Jade);
            assert_eq!(jade.line, wire_color(Wire::Jade, is_dark));
            assert_eq!(jade.sheet, colors.sheet);
        }
    }

    #[test]
    fn colours_change_without_a_jump_whenever_somebody_changes_their_mind() {
        let day = Colors::new(false, Sheet::Umber, Wire::Brass);
        let night = Colors::new(true, Sheet::Verdigris, Wire::Copper);
        let mut fade = Fade::at(&day);
        assert_eq!(fade.colors(), day);
        let mut now = Instant::now();
        let mut before = fade.colors();
        fade.aim(&night);
        assert_eq!(fade.line(), night.line);
        for picture in 0..60 {
            if picture == 9 {
                // Half way there, they want it to be day again.
                fade.aim(&day);
            }
            fade.go_on(now);
            now += Duration::from_millis(16);
            let after = fade.colors();
            let step = (after.sheet.g - before.sheet.g).abs();
            assert!(step < 0.08, "{picture}: {step}");
            before = after;
        }
        assert!(!fade.is_moving());
        assert_eq!(fade.colors(), day);
    }

    #[test]
    fn failure_does_not_look_like_the_line() {
        for dark in [false, true] {
            for wire in Wire::ALL {
                let c = Colors::new(dark, Sheet::default(), wire);
                let distance = distance(c.bad, c.line);
                // Rose is a choice; there, words and icons have to do.
                assert!(distance > 0.2 || wire == Wire::Rose, "{wire:?}: {distance}");
            }
        }
    }

    #[test]
    fn whoever_shares_does_not_look_like_anybody_else() {
        for dark in [false, true] {
            let usual = Colors::new(dark, Sheet::default(), Wire::default());
            for wire in Wire::ALL {
                let own = Colors::new(dark, Sheet::default(), wire);
                assert_eq!(own.share, usual.share, "it means the same for everybody");
                let distance = distance(usual.share, usual.letter(wire));
                assert!(distance > SHARED, "{wire:?}, dark: {dark}: {distance}");
            }
        }
        // Whoever has made colours with a line like that still sees who shares something.
        let purple = color!(0xd79af5);
        assert!(distance(share_color(true, purple), purple) > SHARED);
    }

    #[test]
    fn letters_can_be_told_from_each_other_and_from_whoever_is_away() {
        for dark in [false, true] {
            for sheet in Sheet::ALL {
                let c = Colors::new(dark, sheet, Wire::default());
                for (place, one) in Wire::ALL.into_iter().enumerate() {
                    let name = format!("{one:?}, {sheet:?}, dark: {dark}");
                    let letter = c.letter(one);
                    for behind in [c.sheet, c.raised] {
                        let contrast = contrast(letter, behind);
                        assert!(contrast >= 4.5, "{name}: {contrast}");
                    }
                    let grey = distance(letter, c.muted);
                    assert!(grey > 0.25, "{name}, somebody who is not there: {grey}");
                    for other in &Wire::ALL[place + 1..] {
                        let distance = distance(letter, c.letter(*other));
                        assert!(distance > 0.18, "{name}, {other:?}: {distance}");
                    }
                }
            }
        }
    }

    #[test]
    fn modes_do_not_look_like_each_other() {
        for dark in [false, true] {
            for sheet in Sheet::ALL {
                let c = Colors::new(dark, sheet, Wire::default());
                for (place, one) in MODES.iter().enumerate() {
                    for other in &MODES[place + 1..] {
                        let distance = distance(c.mode(*one), c.mode(*other));
                        assert!(distance > 0.25, "{one:?}, {other:?}: {distance}");
                    }
                }
            }
        }
    }
}
