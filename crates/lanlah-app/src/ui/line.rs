//! A single line of text that ends in an ellipsis when it does not fit.

use iced::advanced::layout::{self, Layout};
use iced::advanced::text::{self, Alignment, LineHeight, Paragraph as _, Renderer as _};
use iced::advanced::widget::{Tree, Widget, tree};
use iced::advanced::{Text, mouse, renderer};
use iced::alignment::{Horizontal, Vertical};
use iced::{Color, Element, Font, Length, Pixels, Point, Rectangle, Size, Theme};
use unicode_segmentation::UnicodeSegmentation;

use super::fonts::{self, Coverage};
use super::theme::{SANS, size};
use crate::render::Renderer;

type Paragraph = <Renderer as text::Renderer>::Paragraph;

/// A single line of text.
pub(crate) struct Line {
    content: String,
    font: Font,
    text_size: f32,
    color: Option<Color>,
    align: Horizontal,
    width: Length,
    /// How many letters at the end are always shown.
    tail: usize,
}

impl Line {
    /// Shows `content` as wide as it is, or shortened to the space there is.
    pub(crate) fn new(content: impl Into<String>) -> Self {
        Self {
            content: content.into(),
            font: SANS,
            text_size: size::BODY,
            color: None,
            align: Horizontal::Left,
            width: Length::Shrink,
            tail: 0,
        }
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

    /// Changes the colour, which is inherited otherwise.
    pub(crate) fn color(mut self, color: Color) -> Self {
        self.color = Some(color);
        self
    }

    /// Takes all the width there is and aligns the text within it.
    pub(crate) fn fill(mut self, align: Horizontal) -> Self {
        self.width = Length::Fill;
        self.align = align;
        self
    }

    fn shape(&self, content: &str) -> Paragraph {
        Paragraph::with_text(Text {
            content,
            bounds: Size::INFINITE,
            size: Pixels(self.text_size),
            line_height: LineHeight::Relative(1.4),
            font: self.font,
            align_x: Alignment::Default,
            align_y: Vertical::Top,
            shaping: text::Shaping::Advanced,
            wrapping: text::Wrapping::None,
        })
    }

    /// The longest beginning of the text that fits together with an ellipsis, and the end if
    /// that has to be shown as well.
    fn shorten(&self, width: f32) -> Paragraph {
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
        let mut best = self.shape("…");
        while fits + 1 < too_long {
            let middle = usize::midpoint(fits, too_long);
            let beginning = self.content[..ends[middle]].trim_end();
            let candidate = self.shape(&format!("{beginning}…{end}"));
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

#[derive(Default)]
struct State {
    content: String,
    /// The font and size, and whether all fonts were there.
    look: Option<(Font, f32, bool)>,
    coverage: Coverage,
    full: Paragraph,
    /// The shortened text and the width it was shortened to.
    short: Option<(f32, Paragraph)>,
}

impl State {
    fn shown(&self) -> &Paragraph {
        self.short.as_ref().map_or(&self.full, |(_, short)| short)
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
        let look = Some((self.font, self.text_size, fonts::are_complete()));
        if state.look != look || state.content != self.content {
            // A line break would hide everything after it.
            state.full = self.shape(&self.content.replace('\n', " "));
            state.coverage = Coverage::of(state.full.buffer());
            state.content.clone_from(&self.content);
            state.look = look;
            state.short = None;
        }
        let available = limits.max().width;
        let natural = state.full.min_bounds();
        if natural.width <= available + 0.5 {
            state.short = None;
        } else if state
            .short
            .as_ref()
            .is_none_or(|(width, _)| (width - available).abs() > 0.5)
        {
            state.short = Some((available, self.shorten(available)));
        }
        let shown = state.shown().min_bounds();
        layout::Node::new(limits.resolve(self.width, Length::Shrink, shown))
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
        let state = tree.state.downcast_ref::<State>();
        if !state.coverage.is_enough() {
            return;
        }
        let bounds = layout.bounds();
        let shown = state.shown();
        let slack = bounds.width - shown.min_width();
        let x = match self.align {
            Horizontal::Left => bounds.x,
            Horizontal::Center => bounds.x + slack / 2.0,
            Horizontal::Right => bounds.x + slack,
        };
        renderer.fill_paragraph(
            shown,
            Point::new(x, bounds.y),
            self.color.unwrap_or(style.text_color),
            *viewport,
        );
    }
}

impl<'a, Message: 'a> From<Line> for Element<'a, Message, Theme, Renderer> {
    fn from(line: Line) -> Self {
        Self::new(line)
    }
}
