//! A single line of text that ends in an ellipsis when it does not fit.

use iced::advanced::layout::{self, Layout};
use iced::advanced::text::{self, Alignment, LineHeight, Paragraph as _, Renderer as _};
use iced::advanced::widget::{Tree, Widget, tree};
use iced::advanced::{Renderer as _, Text, mouse, renderer};
use iced::alignment::{Horizontal, Vertical};
use iced::{Color, Element, Font, Length, Pixels, Point, Rectangle, Size, Theme};
use unicode_segmentation::UnicodeSegmentation;

use super::fonts::{self, Coverage};
use super::theme::{SANS, size};
use crate::render::Renderer;

type Paragraph = <Renderer as text::Renderer>::Paragraph;

/// How much of its colour is left for something less important.
const SOFT: f32 = 0.72;

/// A single line of text.
pub(crate) struct Line {
    content: String,
    font: Font,
    text_size: f32,
    /// How small the text may become before something is left out.
    least_size: f32,
    /// The height, relative to the size of the text.
    leading: f32,
    color: Option<Color>,
    /// Whether it is less important than what stands next to it in the same colour.
    is_soft: bool,
    align: Horizontal,
    width: Length,
    /// How many letters at the end are always shown.
    tail: usize,
    /// Whether there is a thin line below it.
    is_underlined: bool,
    /// Whether nothing of it may be missing.
    #[cfg(feature = "remote")]
    is_whole: bool,
}

impl Line {
    /// Shows `content` as wide as it is, or shortened to the space there is.
    pub(crate) fn new(content: impl Into<String>) -> Self {
        Self {
            content: content.into(),
            font: SANS,
            text_size: size::BODY,
            least_size: f32::INFINITY,
            leading: 1.4,
            color: None,
            is_soft: false,
            align: Horizontal::Left,
            width: Length::Shrink,
            tail: 0,
            is_underlined: false,
            #[cfg(feature = "remote")]
            is_whole: false,
        }
    }

    /// Says what happens when something is pressed. Nobody presses three dots, so tests complain
    /// if there is no room for all of it.
    #[cfg_attr(
        not(feature = "remote"),
        expect(unused_mut, reason = "only tests look for it")
    )]
    pub(super) fn whole(mut self) -> Self {
        #[cfg(feature = "remote")]
        {
            self.is_whole = true;
        }
        self
    }

    /// Puts a thin line below it, so that one sees that it can be pressed.
    pub(crate) fn underlined(mut self) -> Self {
        self.is_underlined = true;
        self
    }

    /// Leaves something out in the middle if there is no room for all of it, because what a
    /// file is called at the end says what it is.
    pub(crate) fn middle(mut self) -> Self {
        self.tail = 8;
        self
    }

    /// Changes the font.
    pub(crate) fn font(mut self, font: Font) -> Self {
        self.font = font;
        self
    }

    /// Changes the size of the text.
    pub(crate) fn size(mut self, text_size: f32) -> Self {
        self.text_size = text_size;
        self
    }

    /// Lets the text become smaller, down to this size, before something is left out.
    pub(crate) fn at_least(mut self, least_size: f32) -> Self {
        self.least_size = least_size;
        self
    }

    /// Changes the height, relative to the size of the text.
    pub(super) fn leading(mut self, leading: f32) -> Self {
        self.leading = leading;
        self
    }

    /// Changes the colour, which is inherited otherwise.
    pub(crate) fn color(mut self, color: Color) -> Self {
        self.color = Some(color);
        self
    }

    /// Steps back a little from what stands next to it in the same colour.
    pub(crate) fn soft(mut self) -> Self {
        self.is_soft = true;
        self
    }

    /// Takes all the width there is and aligns the text within it.
    pub(crate) fn fill(mut self, align: Horizontal) -> Self {
        self.width = Length::Fill;
        self.align = align;
        self
    }

    fn shape(&self, content: &str, text_size: f32) -> Paragraph {
        Paragraph::with_text(Text {
            // A line break would hide everything after it.
            content: &content.replace('\n', " "),
            bounds: Size::INFINITE,
            size: Pixels(text_size),
            line_height: LineHeight::Relative(self.leading),
            font: self.font,
            align_x: Alignment::Default,
            align_y: Vertical::Top,
            shaping: text::Shaping::Advanced,
            wrapping: text::Wrapping::None,
        })
    }

    /// The text in less than the `wanted` width.
    fn squeeze(&self, width: f32, wanted: f32) -> Paragraph {
        // Smaller letters are not narrower to the same extent, but almost.
        let smaller = self.text_size * width / wanted * 0.99;
        let text_size = smaller.max(self.least_size).min(self.text_size);
        if text_size < self.text_size {
            let all = self.shape(&self.content, text_size);
            if all.min_width() <= width {
                return all;
            }
        }
        self.shorten(width, text_size)
    }

    /// The longest beginning of the text that fits together with an ellipsis, and the end if
    /// that has to be shown as well.
    fn shorten(&self, width: f32, text_size: f32) -> Paragraph {
        let ends: Vec<usize> = self
            .content
            .grapheme_indices(true)
            .map(|(index, _)| index)
            .collect();
        // Something in the middle is only left out if the rest is long enough to be useful.
        let tail = if ends.len() > self.tail * 2 {
            self.tail
        } else {
            0
        };
        let tail = ends.len() - tail;
        let end = ends.get(tail).map_or("", |start| &self.content[*start..]);
        let (mut fits, mut too_long) = (0, tail);
        let mut best = self.shape("…", text_size);
        while fits + 1 < too_long {
            let middle = usize::midpoint(fits, too_long);
            let beginning = self.content[..ends[middle]].trim_end();
            let candidate = self.shape(&format!("{beginning}…{end}"), text_size);
            if candidate.min_width() <= width {
                fits = middle;
                best = candidate;
            } else {
                too_long = middle;
            }
        }
        best
    }
}

/// A line that was shaped, so that this happens only once.
#[derive(Default)]
pub(super) struct State {
    content: String,
    /// The font and size, and whether all fonts were there.
    look: Option<(Font, f32, u32)>,
    coverage: Coverage,
    full: Paragraph,
    /// The smaller or shortened text, and the width it was made for.
    short: Option<(f32, Paragraph)>,
}

impl State {
    fn shown(&self) -> &Paragraph {
        self.short.as_ref().map_or(&self.full, |(_, short)| short)
    }

    /// Whether something had to be left out.
    #[cfg(feature = "remote")]
    fn is_cut(&self) -> bool {
        let text = |shape: &Paragraph| {
            let line = shape.buffer().lines.first();
            line.map(|line| line.text().to_owned())
        };
        text(self.shown()) != text(&self.full)
    }

    /// Gets a line ready for so much room. Returns how much of that it takes.
    pub(super) fn arrange(&mut self, line: &Line, available: f32) -> Size {
        let look = Some((line.font, line.text_size, fonts::edition()));
        if self.look != look || self.content != line.content {
            self.full = line.shape(&line.content, line.text_size);
            self.coverage = Coverage::of(self.full.buffer());
            self.content.clone_from(&line.content);
            self.look = look;
            self.short = None;
        }
        if self.full.min_width() <= available + 0.5 {
            self.short = None;
        } else if self
            .short
            .as_ref()
            .is_none_or(|(width, _)| (width - available).abs() > 0.5)
        {
            let squeezed = line.squeeze(available, self.full.min_width());
            self.short = Some((available, squeezed));
        }
        self.shown().min_bounds()
    }

    pub(super) fn draw(
        &self,
        renderer: &mut Renderer,
        room: Rectangle,
        align: Horizontal,
        color: Color,
        clip: Rectangle,
    ) {
        if !self.coverage.is_enough() {
            return;
        }
        let shown = self.shown();
        let slack = room.width - shown.min_width();
        let x = match align {
            Horizontal::Left => room.x,
            Horizontal::Center => room.x + slack / 2.0,
            Horizontal::Right => room.x + slack,
        };
        renderer.fill_paragraph(shown, Point::new(x, room.y), color, clip);
    }
}

impl<Message> Widget<Message, Theme, Renderer> for Line {
    fn tag(&self) -> tree::Tag {
        tree::Tag::of::<State>()
    }

    fn state(&self) -> tree::State {
        tree::State::new(State::default())
    }

    fn size(&self) -> Size<Length> {
        Size::new(self.width, Length::Shrink)
    }

    fn layout(
        &mut self,
        tree: &mut Tree,
        _renderer: &Renderer,
        limits: &layout::Limits,
    ) -> layout::Node {
        let state = tree.state.downcast_mut::<State>();
        let shown = state.arrange(self, limits.max().width);
        layout::Node::new(limits.resolve(self.width, Length::Shrink, shown))
    }

    /// Tests press things by what they are called.
    #[cfg(feature = "remote")]
    fn operate(
        &mut self,
        tree: &mut Tree,
        layout: Layout<'_>,
        _renderer: &Renderer,
        operation: &mut dyn iced::advanced::widget::Operation,
    ) {
        operation.text(None, layout.bounds(), &self.content);
        if self.is_whole && tree.state.downcast_ref::<State>().is_cut() {
            let mut cut = crate::remote::Cut(self.content.clone());
            operation.custom(None, layout.bounds(), &mut cut);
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
        let color = self.color.unwrap_or(style.text_color);
        let color = color.scale_alpha(if self.is_soft { SOFT } else { 1.0 });
        let state = tree.state.downcast_ref::<State>();
        let room = layout.bounds();
        state.draw(renderer, room, self.align, color, *viewport);
        if self.is_underlined {
            let width = state.shown().min_width();
            let slack = room.width - width;
            let x = match self.align {
                Horizontal::Left => 0.0,
                Horizontal::Center => slack / 2.0,
                Horizontal::Right => slack,
            };
            let below = renderer::Quad {
                bounds: Rectangle {
                    x: room.x + x,
                    y: (room.y + room.height - 1.0).round(),
                    width,
                    height: 1.0,
                },
                ..renderer::Quad::default()
            };
            renderer.fill_quad(below, color.scale_alpha(0.6));
        }
    }
}

impl<'a, Message: 'a> From<Line> for Element<'a, Message, Theme, Renderer> {
    fn from(line: Line) -> Self {
        Self::new(line)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_does_not_fit_ends_in_dots() {
        fonts::install();
        let mut state = State::default();
        let mut shown = |line: &Line, width: f32| {
            let size = state.arrange(line, width);
            let text = state.shown().buffer().lines[0].text().to_owned();
            (text, size.width)
        };
        for text in ["Write to Friday gaming", "اكتب إلى أصدقاء الجمعة"] {
            let line = Line::new(text);
            let (whole, width) = shown(&line, f32::INFINITY);
            assert_eq!(whole, text);
            let room = width * 0.7;
            let (part, width) = shown(&line, room);
            let start = part.strip_suffix('…').unwrap();
            assert!(text.starts_with(start) && start.len() > 8, "{part}");
            assert!(width <= room, "{part}: {width} of {room}");
            assert_eq!(shown(&line, room * 2.0).0, text);
            // Whatever may become smaller does that first, and is only cut below its limit.
            let line = Line::new(text).at_least(size::BODY * 0.6);
            let (all, width) = shown(&line, room);
            assert_eq!(all, text);
            assert!(width <= room && width > room * 0.9, "{width} of {room}");
            let (part, width) = shown(&line, room / 2.0);
            assert!(part.ends_with('…') && width <= room / 2.0, "{part}");
        }
        // The end of a name says what it is.
        let line = Line::new("holiday in the mountains.jpeg").middle();
        let (part, _) = shown(&line, 100.0);
        assert!(
            part.starts_with("hol") && part.ends_with("ins.jpeg"),
            "{part}"
        );
    }
}
