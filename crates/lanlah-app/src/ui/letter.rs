//! People and groups as letters.
//!
//! There are no pictures in frames. Somebody is the first letter of their name,
//! and whoever is online stands on the line. How much of the line is there says
//! whether they want to be reached, so nothing depends on seeing colours. A group
//! is never a letter, so one can tell it from a person at once.

use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;

use iced::advanced::graphics::text::cosmic_text::{
    Buffer, Metrics, Shaping, SwashCache, SwashImage,
};
use iced::advanced::graphics::text::to_attributes;
use iced::advanced::layout::{self, Layout};
use iced::advanced::text::{self, Alignment, LineHeight, Renderer as _};
use iced::advanced::widget::{Tree, Widget, tree};
use iced::advanced::{Clipboard, Renderer as _, Shell, Text, mouse, renderer};
use iced::alignment::Vertical;
use iced::{
    Color, Event, Font, Length, Pixels, Point, Rectangle, Size, Theme, Vector, border, window,
};
use lanlah_engine::wire::control::Availability;
use unicode_segmentation::UnicodeSegmentation;

use super::blend::Blend;
use super::fonts::{self, Coverage, has_emblem};
use super::i18n::reads_rtl;
use super::loudness::Loudness;
use super::motion::{GLIDE, PRESS, Pace, Spring, keep_swinging};
use super::shaped::with_fonts;
use super::sparks::Sparks;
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
pub(super) const SAMPLE: f32 = 128.0;
/// How far the line below swings to each side at most.
const SWAY: f32 = 4.0;
/// Size of the mark next to a letter and its distance from it, relative to the size of the letter.
const MARK: f32 = 0.39;
const APART: f32 = 0.065;
/// The smallest mark that one can read, and the smallest letter that has one.
const READABLE: f32 = 11.0;
const MARKED: f32 = 20.0;

/// Somebody or something as a single letter.
pub(crate) struct Letter {
    content: String,
    font: Font,
    size: f32,
    width: f32,
    /// Overrides the colour of the text around it.
    color: Option<Color>,
    /// The colour of the text around it while the pointer is somewhere else.
    around: Option<Color>,
    /// What tells it from the same letter of somebody else.
    mark: Option<Mark>,
    /// Whether the column is as narrow as the letter and its mark.
    hugs: bool,
    /// Which part of the line is below, and in which colour.
    line: Option<(Availability, Color)>,
    /// How loud whoever stands there is.
    sound: Option<Loudness>,
    footing: Footing,
    rtl: bool,
}

/// Something small next to a letter.
struct Mark {
    content: String,
    font: Font,
    size: f32,
    /// Whether it is on the left of the letter. It follows it as the next letter of the name would.
    is_left: bool,
}

impl Mark {
    /// The size it is drawn in, and how wide its ink is then.
    fn drawn(&self) -> (f32, f32) {
        let ink = Ink::of(&self.content, self.font);
        // It is never higher than most of them are, and never wider than high.
        let size = ink.fit(self.size, self.size);
        (size, ink.width * size)
    }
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
            around: None,
            mark: None,
            hugs: false,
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

    /// Puts something small next to it, which tells it from the same letter of somebody else. Where
    /// letters are small, their names are close, and nobody could read it.
    pub(crate) fn mark(mut self, mark: Option<String>) -> Self {
        let size = (self.size * MARK).max(READABLE);
        let is_left = reads_rtl(&self.content).unwrap_or(self.rtl);
        let mark = mark.filter(|_| self.size >= MARKED);
        self.mark = mark.map(|content| Mark {
            content,
            font: text_font(size),
            size,
            is_left,
        });
        self
    }

    /// Makes the column as narrow as the letter and its mark.
    pub(crate) fn hug(mut self) -> Self {
        let ink = Ink::of(&self.content, self.font);
        self.hugs = true;
        self.width = ink.width * ink.fit(self.size, f32::INFINITY) + self.room();
        self
    }

    /// How much room the mark needs next to the letter.
    fn room(&self) -> f32 {
        let mark = self.mark.as_ref();
        mark.map_or(0.0, |mark| mark.drawn().1 + self.size * APART)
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

    /// Says which colour it inherits while the pointer is somewhere else, so that it takes its
    /// time when that becomes another one.
    pub(crate) fn around(mut self, color: Color) -> Self {
        self.around = Some(color);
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
        let room = if self.hugs { self.room() } else { 0.0 };
        Ink::of(&self.content, self.font).fit(self.size, self.width - room + 0.01)
    }

    /// Whatever of it stands where reading begins: the letter, or its mark. Says what that is, and
    /// the size it is drawn in.
    pub(super) fn front(&self) -> (&str, Font, f32) {
        match &self.mark {
            Some(mark) if mark.is_left != self.rtl => (&mark.content, mark.font, mark.drawn().0),
            _ => (&self.content, self.font, self.drawn()),
        }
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
        each_picture(content, font, |at, picture| {
            let area = picture.placement;
            left = left.min(at.x);
            top = top.min(at.y);
            right = right.max(at.x + area.width as f32);
            bottom = bottom.max(at.y + area.height as f32);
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

/// Goes through everything that a letter is made of, in the size in which letters are measured:
/// where it is, and what it looks like.
fn each_picture(content: &str, font: Font, mut visit: impl FnMut(Point, &SwashImage)) {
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
                visit(Point::new(x, y), &picture);
            }
        }
    });
}

/// Where a letter has how much ink, so that something can stand close to it. It is [`SAMPLE`]
/// large.
#[derive(Debug)]
pub(super) struct Stamp {
    width: usize,
    /// How much ink there is in each row up to each column, from the foot of the letter up.
    sums: Vec<Vec<u32>>,
}

impl Stamp {
    pub(super) fn of(content: &str, font: Font) -> Rc<Self> {
        thread_local! {
            static KNOWN: RefCell<HashMap<(String, Font, u32), Rc<Stamp>>> = RefCell::default();
        }
        let key = (content.to_owned(), font, fonts::edition());
        KNOWN.with_borrow_mut(|known| {
            let stamp = known.entry(key);
            let stamp = stamp.or_insert_with(|| Rc::new(Self::take(content, font)));
            Rc::clone(stamp)
        })
    }

    fn take(content: &str, font: Font) -> Self {
        let ink = Ink::of(content, font);
        let width = (ink.width * SAMPLE).ceil() as usize;
        let height = (ink.height * SAMPLE).ceil() as usize;
        let mut rows = vec![vec![0_u8; width]; height];
        each_picture(content, font, |at, picture| {
            let area = picture.placement;
            let (wide, high) = (area.width as usize, area.height as usize);
            // One number for each place, or one for each colour and how much of them there is.
            let each = picture.data.len() / (wide * high).max(1);
            let left = (at.x - ink.left * SAMPLE).round().max(0.0) as usize;
            let top = (at.y - ink.top * SAMPLE).round().max(0.0) as usize;
            let lines = picture.data.chunks_exact((wide * each).max(1));
            for (row, line) in rows.iter_mut().skip(top).zip(lines) {
                let inks = line.chunks_exact(each.max(1)).filter_map(|all| all.last());
                for (place, ink) in row.iter_mut().skip(left).zip(inks) {
                    *place = (*place).max(*ink);
                }
            }
        });
        let sums = rows.iter().rev().map(|row| {
            let mut sum = 0;
            let sums = row.iter().map(|ink| {
                sum += u32::from(*ink);
                sum
            });
            std::iter::once(0).chain(sums).collect()
        });
        Self {
            width,
            sums: sums.collect(),
        }
    }

    pub(super) const fn width(&self) -> f32 {
        self.width as f32
    }

    /// How many rows there are.
    pub(super) const fn height(&self) -> usize {
        self.sums.len()
    }

    /// How much ink there is between two places of a row.
    pub(super) fn between(&self, row: usize, from: f32, to: f32) -> f32 {
        let Some(sums) = self.sums.get(row) else {
            return 0.0;
        };
        let at = |place: f32| sums[(place.round().max(0.0) as usize).min(self.width)];
        at(to).saturating_sub(at(from)) as f32
    }
}

/// A letter or a mark, ready to be drawn.
#[derive(Default)]
struct Written {
    /// What the paragraph shows, the bits of its size, and whether all fonts were there.
    shaped: Option<(String, Font, u32, u32)>,
    coverage: Coverage,
    paragraph: <Renderer as text::Renderer>::Paragraph,
}

impl Written {
    /// Writes something, unless that is there already. Says whether there was something else.
    fn write(&mut self, content: &str, font: Font, size: f32) -> bool {
        let look = (font, size.to_bits(), fonts::edition());
        let before = self.shaped.as_ref();
        let is_other = before.is_some_and(|(before, ..)| *before != content);
        if before.is_some_and(|(_, font, bits, all)| !is_other && (*font, *bits, *all) == look) {
            return false;
        }
        self.paragraph = text::Paragraph::with_text(Text {
            content,
            bounds: Size::INFINITE,
            size: Pixels(size),
            line_height: LineHeight::Relative(LEADING),
            font,
            align_x: Alignment::Default,
            align_y: Vertical::Top,
            shaping: text::Shaping::Advanced,
            wrapping: text::Wrapping::None,
        });
        self.coverage = Coverage::of(self.paragraph.buffer());
        self.shaped = Some((content.to_owned(), look.0, look.1, look.2));
        is_other
    }

    fn draw(&self, renderer: &mut Renderer, corner: Point, color: Color, viewport: Rectangle) {
        if self.coverage.is_enough() {
            renderer.fill_paragraph(&self.paragraph, corner, color, viewport);
        }
    }
}

struct State {
    letter: Written,
    mark: Written,
    /// How far the line swings.
    swing: Spring,
    /// Which letter it was the last time, and what its line was like.
    before: Option<(String, Option<Color>)>,
    /// The line is cut because somebody has just gone. This was its colour.
    cut: Option<(Sparks, Color)>,
    /// How much of it is there again, from both ends, after they have come back.
    joined: Spring,
    /// The colour of the letter on the way to another one.
    blend: Blend,
    pace: Pace,
}

impl Default for State {
    fn default() -> Self {
        Self {
            letter: Written::default(),
            mark: Written::default(),
            swing: Spring::at(0.0, PRESS),
            before: None,
            cut: None,
            joined: Spring::at(1.0, GLIDE),
            blend: Blend::default(),
            pace: Pace::default(),
        }
    }
}

impl State {
    /// Finds out whether somebody has just gone or come back.
    fn compare(&mut self, content: &str, line: Option<Color>) {
        let before = self.before.as_ref();
        if before.is_some_and(|(known, before)| known == content && *before == line) {
            return;
        }
        let before = self.before.replace((content.to_owned(), line));
        // In a list, somebody else may stand here now.
        let before = before.filter(|(known, _)| known == content);
        match (before, line) {
            (Some((_, Some(color))), None) => {
                self.cut = Sparks::alone().map(|sparks| (sparks, color));
            }
            (Some((_, None)), Some(_)) => {
                self.cut = None;
                self.joined.jump(0.0);
                self.joined.aim(1.0);
            }
            (Some(_), _) => {}
            (None, _) => self.cut = None,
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
        if state.letter.write(&self.content, self.font, self.drawn()) {
            // Somebody else stands here now.
            state.blend.forget();
        }
        if let Some(mark) = &self.mark {
            state.mark.write(&mark.content, mark.font, mark.drawn().0);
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
        if self.footing == Footing::HasLine {
            state.compare(&self.content, self.line.map(|(_, color)| color));
        }
        match self.color.or(self.around) {
            Some(color) => state.blend.aim(color),
            None => state.blend.forget(),
        }
        let is_changing =
            state.cut.is_some() || state.joined.is_moving() || state.blend.is_moving();
        if state.swing.is_moving() || is_changing {
            let seconds = state.pace.tick(*now);
            state.swing.step(seconds);
            state.joined.step(seconds);
            state.blend.step(seconds);
            state.cut.take_if(|(sparks, _)| !sparks.step(seconds));
        } else {
            state.pace.rest();
        }
        if is_changing {
            shell.request_redraw();
        } else if loudness > 0.0 || state.swing.is_moving() {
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
        let size = self.drawn();
        let bottom = bounds.y + bounds.height - self.foot();
        // Where there is room for the mark, both of them fill it. Otherwise, the letter is in the
        // middle of its column as always.
        let aside = match &self.mark {
            Some(mark) if self.hugs => self.room() / if mark.is_left { 2.0 } else { -2.0 },
            _ => 0.0,
        };
        let left = bounds.x + (bounds.width - ink.width * size) / 2.0 + aside;
        // Next to text, letters hang from a common height. On the line, they
        // stand on it.
        let top = match self.footing {
            Footing::Hangs => bounds.y,
            Footing::Stands | Footing::HasLine => bottom - ink.height * size,
        };
        let corner = Point::new(left - ink.left * size, top - ink.top * size);
        let color = state.blend.over(self.color.unwrap_or(style.text_color));
        state.letter.draw(renderer, corner, color, *viewport);
        if let Some(mark) = &self.mark {
            let (small, width) = mark.drawn();
            let apart = self.size * APART;
            let left = if mark.is_left {
                left - apart - width
            } else {
                left + ink.width * size + apart
            };
            // Both of them end at the same height.
            let foot = top + ink.height * size;
            let ink = Ink::of(&mark.content, mark.font);
            let top = foot - ink.height * small;
            let corner = Point::new(left - ink.left * small, top - ink.top * small);
            state.mark.draw(renderer, corner, color, *viewport);
        }

        let width = (ink.width * size + 4.0)
            .max(self.size * 0.5)
            .min(self.width)
            .round();
        let start = (bounds.x + (bounds.width - width) / 2.0).round();
        let y = bounds.y + bounds.height - self.thickness() / 2.0;
        let ends = [Point::new(start, y), Point::new(start + width, y)];
        if let Some((sparks, color)) = &state.cut {
            let mut pen = Pen::new();
            sparks.draw_halves(&mut pen, ends, self.thickness(), *color);
            // They stay below the letter, or they would fly in front of the name.
            let reach = Vector::new(self.width * 0.45, self.size * 0.45);
            let middle = Point::new(start + width / 2.0, y);
            sparks.draw(&mut pen, middle, reach, *color);
            pen.finish(renderer, *viewport);
        }
        if let Some((availability, color)) = self.line {
            self.draw_line(state, renderer, ends, availability, color, *viewport);
        }
    }
}

impl Letter {
    /// Draws the line below, from one end to the other.
    fn draw_line(
        &self,
        state: &State,
        renderer: &mut Renderer,
        [start, end]: [Point; 2],
        availability: Availability,
        color: Color,
        viewport: Rectangle,
    ) {
        let (thickness, width) = (self.thickness(), end.x - start.x);
        let swing = state.swing.value();
        if swing > 0.15 {
            let out = Vector::new(3.0, 0.0);
            let mut pen = Pen::new();
            pen.swing(start - out, end + out, swing, thickness, color);
            pen.finish(renderer, viewport);
            return;
        }
        // It closes from both ends after somebody has come back.
        let joined = state.joined.value() / 2.0;
        let halves = [(0.0, joined), (1.0 - joined, 1.0)];
        let sides = if state.joined.is_moving() {
            &halves[..]
        } else {
            &[(0.0, 1.0)]
        };
        let pieces = pieces(availability).iter();
        for (piece, side) in pieces.flat_map(|piece| sides.iter().map(move |side| (piece, side))) {
            let (from, to) = overlap(*piece, *side);
            if to <= from {
                continue;
            }
            let begins = if self.rtl { 1.0 - to } else { from };
            let piece = Rectangle {
                x: start.x + width * begins,
                y: start.y - thickness / 2.0,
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

/// What belongs to both of two parts of something.
const fn overlap(one: (f32, f32), other: (f32, f32)) -> (f32, f32) {
    (one.0.max(other.0), one.1.min(other.1))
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
    fn a_stamp_has_the_ink_where_the_letter_has_it() {
        fonts::install();
        let middle = |letter: &str, height: f32| {
            let stamp = Stamp::of(letter, DISPLAY);
            let row = (stamp.height() as f32 * height) as usize;
            let all = stamp.between(row, 0.0, stamp.width());
            assert!(all > 0.0, "{letter}");
            stamp.between(row, 0.0, stamp.width() / 2.0) / all
        };
        // An L has all of its ink at the left, apart from its foot. A T has half of it there.
        assert!(middle("L", 0.5) > 0.99 && middle("L", 0.03) < 0.7);
        assert!((middle("T", 0.95) - 0.5).abs() < 0.05);
        // Somebody may have an emoji there, which has colours.
        fonts::install();
        assert!(Stamp::of("🎮", DISPLAY).height() > 10);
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
