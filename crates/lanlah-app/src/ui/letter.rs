//! People and groups as letters.
//!
//! There are no pictures in frames. Somebody is the first letter of their name,
//! and whoever is online stands on the line. How much of the line is there says
//! whether they want to be reached, so nothing depends on seeing colours. A group
//! is never a letter, so one can tell it from a person at once.

use std::cell::RefCell;
use std::collections::HashMap;

use iced::advanced::graphics::text::cosmic_text::{Buffer, Metrics, Shaping, SwashCache};
use iced::advanced::graphics::text::to_attributes;
use iced::advanced::layout::{self, Layout};
use iced::advanced::text::{self, Alignment, LineHeight, Renderer as _};
use iced::advanced::widget::{Tree, Widget, tree};
use iced::advanced::{Clipboard, Renderer as _, Shell, Text, mouse, renderer};
use iced::alignment::Vertical;
use iced::{Color, Event, Font, Length, Pixels, Point, Rectangle, Size, Theme, border, window};
use lanlah_engine::wire::control::Availability;
use unicode_segmentation::UnicodeSegmentation;

use super::fonts::{self, Coverage, has_emblem};
use super::loudness::Loudness;
use super::motion::{PRESS, Pace, Spring, keep_swinging};
use super::shaped::with_fonts;
use super::switchboard::sway;
use super::theme::{DISPLAY, EMBLEM, EMOJI, LOUD, NAME};
use super::wire::{Pen, THIN, WIDTH};
use super::{Element, Ui, icon, icons};
use crate::render::Renderer;

/// The highest a letter gets, relative to its size. Higher ones are drawn
/// smaller.
const HEIGHT: f32 = 0.8;
/// Height of a line relative to the size of the text.
const LEADING: f32 = 1.6;
/// Size at which letters are measured.
const SAMPLE: f32 = 128.0;
/// How far the line below swings to each side at most.
const SWAY: f32 = 4.0;

/// Somebody or something as a single letter.
pub(crate) struct Letter {
    content: String,
    font: Font,
    size: f32,
    width: f32,
    /// Overrides the colour of the text around it.
    color: Option<Color>,
    /// Which part of the line is below, and in which colour.
    line: Option<(Availability, Color)>,
    /// How loud whoever stands there is.
    sound: Option<Loudness>,
    footing: Footing,
    rtl: bool,
}

/// What a letter is aligned to.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Footing {
    /// It hangs from the height of the text next to it.
    Hangs,
    /// It stands on a line that somebody else draws.
    Stands,
    /// It stands on its own line, or on the room for one.
    HasLine,
}

impl Letter {
    /// The first letter of somebody's name.
    pub(crate) fn person(ui: &Ui, name: &str, size: f32) -> Self {
        Self::new(ui, initial(name), text_font(size), size)
    }

    /// The emblem of a group, or else a few people.
    pub(crate) fn group(ui: &Ui, emblem: &str, size: f32) -> Self {
        if emblem.is_empty() {
            return Self::new(ui, icons::USERS.0.to_string(), icon::FONT, size);
        }
        let font = if has_emblem(emblem) { EMBLEM } else { EMOJI };
        Self::new(ui, emblem.to_owned(), font, size)
    }

    /// A number, or anything else that is written as large as a letter.
    pub(crate) fn text(ui: &Ui, content: String, size: f32) -> Self {
        Self::new(ui, content, text_font(size), size)
    }

    fn new(ui: &Ui, content: String, font: Font, size: f32) -> Self {
        Self {
            content,
            font,
            size,
            width: size,
            color: None,
            line: None,
            sound: None,
            footing: Footing::Hangs,
            rtl: ui.rtl(),
        }
    }

    /// The column it stands in the middle of.
    pub(crate) fn width(mut self, width: f32) -> Self {
        self.width = width;
        self
    }

    /// Makes the column as narrow as the letter.
    pub(crate) fn hug(mut self) -> Self {
        let ink = Ink::of(&self.content, self.font);
        self.width = ink.width * ink.fit(self.size, f32::INFINITY);
        self
    }

    /// The width of its column.
    pub(crate) const fn wide(&self) -> f32 {
        self.width
    }

    /// Changes the colour, which is inherited otherwise.
    pub(crate) fn color(mut self, color: Color) -> Self {
        self.color = Some(color);
        self
    }

    /// Lets the line below swing with a voice.
    pub(crate) fn sound(mut self, loudness: Loudness) -> Self {
        self.sound = Some(loudness);
        self
    }

    /// Puts it on the line if somebody is there, and steps back if not.
    pub(crate) fn standing(mut self, ui: &Ui, availability: Option<Availability>) -> Self {
        self.footing = Footing::HasLine;
        self.line = availability.map(|mode| (mode, ui.colors.mode(mode)));
        if availability.is_none() {
            self.color = Some(ui.colors.muted);
        }
        self
    }

    /// Leaves the room for a line without saying anything about it.
    pub(crate) fn level(mut self) -> Self {
        self.footing = Footing::HasLine;
        self
    }

    /// Ends exactly at the bottom, where there is a line already.
    pub(crate) fn grounded(mut self) -> Self {
        self.footing = Footing::Stands;
        self
    }

    /// Thickness of the line below.
    fn thickness(&self) -> f32 {
        if self.size > 30.0 { WIDTH } else { THIN }
    }

    /// The size that it is drawn in, which is smaller for letters that are very high or wide.
    pub(super) fn drawn(&self) -> f32 {
        Ink::of(&self.content, self.font).fit(self.size, self.width)
    }

    /// Height of what is below the letter.
    pub(super) fn foot(&self) -> f32 {
        if self.footing == Footing::HasLine {
            (self.size * 0.11).clamp(3.0, 6.0).round() + self.thickness()
        } else {
            0.0
        }
    }

    /// Height of everything together.
    pub(crate) fn height(&self) -> f32 {
        (self.size * HEIGHT).ceil() + self.foot()
    }
}

/// Small letters are heavier, so that all of them look equally strong.
fn text_font(size: f32) -> Font {
    if size > 30.0 {
        DISPLAY
    } else if size > 20.0 {
        NAME
    } else {
        LOUD
    }
}

/// The letter that stands for a name.
fn initial(name: &str) -> String {
    let mut letters = name.graphemes(true);
    let letter = letters
        .find(|letter| letter.chars().any(char::is_alphanumeric))
        .or_else(|| name.graphemes(true).next());
    letter.unwrap_or("?").to_uppercase()
}

/// Where the ink of a letter is, for a size of 1: from the corner where the text
/// is put.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Ink {
    left: f32,
    top: f32,
    width: f32,
    height: f32,
}

impl Ink {
    /// Finds the ink, or remembers where it was.
    fn of(content: &str, font: Font) -> Self {
        thread_local! {
            static KNOWN: RefCell<HashMap<(String, Font, u32), Ink>> = RefCell::default();
        }
        let key = (content.to_owned(), font, fonts::edition());
        if let Some(known) = KNOWN.with_borrow(|known| known.get(&key).copied()) {
            return known;
        }
        let ink = Self::measure(content, font);
        KNOWN.with_borrow_mut(|known| known.insert(key, ink));
        ink
    }

    fn measure(content: &str, font: Font) -> Self {
        let (mut left, mut top) = (f32::MAX, f32::MAX);
        let (mut right, mut bottom) = (f32::MIN, f32::MIN);
        with_fonts(|fonts| {
            let mut buffer = Buffer::new(fonts, Metrics::new(SAMPLE, SAMPLE * LEADING));
            let attributes = to_attributes(font);
            buffer.set_text(fonts, content, &attributes, Shaping::Advanced, None);
            buffer.shape_until_scroll(fonts, false);
            let mut pictures = SwashCache::new();
            for run in buffer.layout_runs() {
                for glyph in run.glyphs {
                    let glyph = glyph.physical((0.0, 0.0), 1.0);
                    let Some(picture) = pictures.get_image_uncached(fonts, glyph.cache_key) else {
                        continue;
                    };
                    let area = picture.placement;
                    let x = (glyph.x + area.left) as f32;
                    let y = run.line_y + (glyph.y - area.top) as f32;
                    left = left.min(x);
                    top = top.min(y);
                    right = right.max(x + area.width as f32);
                    bottom = bottom.max(y + area.height as f32);
                }
            }
        });
        if left >= right || top >= bottom {
            // Nothing visible.
            return Self {
                left: 0.0,
                top: 0.0,
                width: 0.5,
                height: HEIGHT,
            };
        }
        Self {
            left: left / SAMPLE,
            top: top / SAMPLE,
            width: (right - left) / SAMPLE,
            height: (bottom - top) / SAMPLE,
        }
    }

    /// The largest size up to `size` that fits.
    fn fit(self, size: f32, width: f32) -> f32 {
        size.min(size * HEIGHT / self.height)
            .min(width / self.width)
    }
}

struct State {
    /// What the paragraph shows, the bits of its size, and whether all fonts were there.
    shaped: Option<(String, Font, u32, u32)>,
    coverage: Coverage,
    paragraph: <Renderer as text::Renderer>::Paragraph,
    /// How far the line swings.
    swing: Spring,
    pace: Pace,
}

impl Default for State {
    fn default() -> Self {
        Self {
            shaped: None,
            coverage: Coverage::default(),
            paragraph: <_>::default(),
            swing: Spring::at(0.0, PRESS),
            pace: Pace::default(),
        }
    }
}

impl<Message> Widget<Message, Theme, Renderer> for Letter {
    fn tag(&self) -> tree::Tag {
        tree::Tag::of::<State>()
    }

    fn state(&self) -> tree::State {
        tree::State::new(State::default())
    }

    fn size(&self) -> Size<Length> {
        Size::new(Length::Fixed(self.width), Length::Fixed(self.height()))
    }

    fn layout(
        &mut self,
        tree: &mut Tree,
        _renderer: &Renderer,
        _limits: &layout::Limits,
    ) -> layout::Node {
        let state = tree.state.downcast_mut::<State>();
        let size = Ink::of(&self.content, self.font).fit(self.size, self.width);
        let look = (self.font, size.to_bits(), fonts::edition());
        let is_known = state
            .shaped
            .as_ref()
            .is_some_and(|(content, font, bits, all)| {
                *content == self.content && (*font, *bits, *all) == look
            });
        if !is_known {
            state.paragraph = text::Paragraph::with_text(Text {
                content: &self.content,
                bounds: Size::INFINITE,
                size: Pixels(size),
                line_height: LineHeight::Relative(LEADING),
                font: self.font,
                align_x: Alignment::Default,
                align_y: Vertical::Top,
                shaping: text::Shaping::Advanced,
                wrapping: text::Wrapping::None,
            });
            state.coverage = Coverage::of(state.paragraph.buffer());
            state.shaped = Some((self.content.clone(), look.0, look.1, look.2));
        }
        layout::Node::new(Size::new(self.width, self.height()))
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
        let loudness = self.sound.as_ref().map_or(0.0, Loudness::get);
        state.swing.aim(sway(loudness, SWAY));
        if state.swing.is_moving() {
            state.swing.step(state.pace.tick(*now));
        } else {
            state.pace.rest();
        }
        if loudness > 0.0 || state.swing.is_moving() {
            keep_swinging(shell, *now);
        }
    }

    fn draw(
        &self,
        tree: &Tree,
        renderer: &mut Renderer,
        _theme: &Theme,
        style: &renderer::Style,
        layout: Layout<'_>,
        _cursor: mouse::Cursor,
        viewport: &Rectangle,
    ) {
        let bounds = layout.bounds();
        if bounds.intersection(viewport).is_none() {
            return;
        }
        let state = tree.state.downcast_ref::<State>();
        let ink = Ink::of(&self.content, self.font);
        let size = ink.fit(self.size, self.width);
        let bottom = bounds.y + bounds.height - self.foot();
        let left = bounds.x + (bounds.width - ink.width * size) / 2.0;
        // Next to text, letters hang from a common height. On the line, they
        // stand on it.
        let top = match self.footing {
            Footing::Hangs => bounds.y,
            Footing::Stands | Footing::HasLine => bottom - ink.height * size,
        };
        let corner = Point::new(left - ink.left * size, top - ink.top * size);
        let color = self.color.unwrap_or(style.text_color);
        if state.coverage.is_enough() {
            renderer.fill_paragraph(&state.paragraph, corner, color, *viewport);
        }

        if let Some((availability, color)) = self.line {
            let thickness = self.thickness();
            let width = (ink.width * size + 4.0)
                .max(self.size * 0.5)
                .min(self.width)
                .round();
            let start = (bounds.x + (bounds.width - width) / 2.0).round();
            let swing = state.swing.value();
            if swing > 0.15 {
                let y = bounds.y + bounds.height - thickness / 2.0;
                let mut pen = Pen::new();
                pen.swing(
                    Point::new(start - 3.0, y),
                    Point::new(start + width + 3.0, y),
                    swing,
                    thickness,
                    color,
                );
                pen.finish(renderer, *viewport);
                return;
            }
            for (from, to) in pieces(availability) {
                let (from, to) = if self.rtl {
                    (1.0 - to, 1.0 - from)
                } else {
                    (*from, *to)
                };
                let piece = Rectangle {
                    x: start + width * from,
                    y: bounds.y + bounds.height - thickness,
                    width: width * (to - from),
                    height: thickness,
                };
                renderer.fill_quad(
                    renderer::Quad {
                        bounds: piece,
                        border: border::rounded(thickness / 2.0),
                        ..renderer::Quad::default()
                    },
                    color,
                );
            }
        }
    }
}

/// The pieces of the line that are there, from where reading starts.
const fn pieces(availability: Availability) -> &'static [(f32, f32)] {
    match availability {
        Availability::Online => &[(0.0, 1.0)],
        Availability::Idle => &[(0.0, 0.5)],
        Availability::Busy => &[(0.0, 0.38), (0.62, 1.0)],
        Availability::Hidden => &[(0.0, 0.16), (0.42, 0.58), (0.84, 1.0)],
    }
}

impl<'a, Message: 'a> From<Letter> for Element<'a, Message> {
    fn from(letter: Letter) -> Self {
        Self::new(letter)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_begin_with_their_first_letter() {
        assert_eq!(initial("salim al harthy"), "S");
        assert_eq!(initial("سالم الحارثي"), "س");
        assert_eq!(initial("(guest) 7"), "G");
        assert_eq!(initial("🎮"), "🎮");
        assert_eq!(initial(""), "?");
    }

    #[test]
    fn ink_is_found_in_both_scripts() {
        fonts::install();
        for letter in ["S", "M", "I", "ن", "ع", "ر", "ل", "ج", "?"] {
            let ink = Ink::of(letter, DISPLAY);
            assert!(
                (0.05..1.2).contains(&ink.width) && (0.2..1.2).contains(&ink.height),
                "{letter}: {ink:?}"
            );
            let size = ink.fit(40.0, 44.0);
            assert!(ink.height * size <= 40.0 * HEIGHT + 0.01, "{letter}");
            assert!(ink.width * size <= 44.01, "{letter}");
        }
        // A capital letter ends at the line, an Arabic one may reach below it.
        assert!(Ink::of("ع", DISPLAY).height > Ink::of("S", DISPLAY).height);
    }

    #[test]
    fn every_state_looks_different() {
        let all = [
            Availability::Online,
            Availability::Idle,
            Availability::Busy,
            Availability::Hidden,
        ];
        for (index, one) in all.iter().enumerate() {
            for other in &all[index + 1..] {
                assert_ne!(pieces(*one), pieces(*other));
            }
        }
    }
}
