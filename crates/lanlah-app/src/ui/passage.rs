//! Text over as many lines as necessary.
//!
//! iced's own text widget places a single line of Arabic outside its bounds when
//! it is told to align it. This one lets every line follow its own direction and
//! puts the whole block where reading starts.

use iced::advanced::layout::{self, Layout};
use iced::advanced::text::{self, Alignment, LineHeight, Paragraph as _, Renderer as _};
use iced::advanced::widget::{Tree, Widget, tree};
use iced::advanced::{Text, mouse, renderer};
use iced::alignment::Vertical;
use iced::{Color, Font, Length, Pixels, Point, Rectangle, Size, Theme};

use super::Element;
use super::fonts::{self, Coverage};
use super::theme::SANS;
use crate::render::Renderer;

type Paragraph = <Renderer as text::Renderer>::Paragraph;

/// A block of text that takes all the width there is, unless it should be snug.
pub(crate) struct Passage {
    content: String,
    text_size: f32,
    leading: f32,
    font: Font,
    color: Color,
    is_right: bool,
    is_snug: bool,
}

impl Passage {
    pub(super) fn new(
        content: impl Into<String>,
        text_size: f32,
        color: Color,
        is_right: bool,
    ) -> Self {
        Self {
            content: content.into(),
            text_size,
            leading: 1.45,
            font: SANS,
            color,
            is_right,
            is_snug: false,
        }
    }

    /// Takes no more width than its longest line, so that something can stand next to it.
    pub(crate) fn snug(mut self) -> Self {
        self.is_snug = true;
        self
    }

    /// Changes the font.
    pub(crate) fn font(mut self, font: Font) -> Self {
        self.font = font;
        self
    }

    /// Changes the height of a line relative to the size of the text.
    pub(crate) fn leading(mut self, leading: f32) -> Self {
        self.leading = leading;
        self
    }

    fn shape(&self, width: f32) -> Paragraph {
        Paragraph::with_text(Text {
            content: &self.content,
            bounds: Size::new(width, f32::INFINITY),
            size: Pixels(self.text_size),
            line_height: LineHeight::Relative(self.leading),
            font: self.font,
            align_x: Alignment::Default,
            align_y: Vertical::Top,
            shaping: text::Shaping::Advanced,
            wrapping: text::Wrapping::Word,
        })
    }

    /// Lays the text out, so that no line is wider than it may be.
    ///
    /// Names and numbers are marked as parts of their own, because they can have another
    /// direction than what is around them. cosmic-text does not see that a line can end
    /// right before such a part, and lets it reach out of its block. If it hears of less room
    /// than there is, the line ends one word earlier.
    fn fit(&self, width: f32) -> Paragraph {
        let mut best = self.shape(width);
        let mut room = width;
        loop {
            let excess = best.min_width() - width;
            room -= excess;
            if excess <= 0.5 || room <= 0.0 {
                return best;
            }
            let next = self.shape(room);
            // A single word can be too long as well, and nothing helps against that.
            if next.min_width() >= best.min_width() {
                return best;
            }
            best = next;
        }
    }
}

#[derive(Default)]
struct State {
    content: String,
    /// The font, size, leading and width the text was laid out with, and whether all fonts
    /// were there.
    look: Option<(Font, f32, f32, f32, u32)>,
    coverage: Coverage,
    paragraph: Paragraph,
}

impl<Message> Widget<Message, Theme, Renderer> for Passage {
    fn tag(&self) -> tree::Tag {
        tree::Tag::of::<State>()
    }

    fn state(&self) -> tree::State {
        tree::State::new(State::default())
    }

    fn size(&self) -> Size<Length> {
        let width = if self.is_snug {
            Length::Shrink
        } else {
            Length::Fill
        };
        Size::new(width, Length::Shrink)
    }

    fn layout(
        &mut self,
        tree: &mut Tree,
        _renderer: &Renderer,
        limits: &layout::Limits,
    ) -> layout::Node {
        let width = limits.max().width;
        let state = tree.state.downcast_mut::<State>();
        let edition = fonts::edition();
        let look = Some((self.font, self.text_size, self.leading, width, edition));
        if state.look != look || state.content != self.content {
            state.paragraph = self.fit(width);
            state.coverage = Coverage::of(state.paragraph.buffer());
            state.content.clone_from(&self.content);
            state.look = look;
        }
        let mut size = Size::new(width, state.paragraph.min_height());
        if self.is_snug {
            size.width = width.min(state.paragraph.min_width().ceil());
        }
        layout::Node::new(size)
    }

    /// Tests press things by what they are called.
    #[cfg(feature = "remote")]
    fn operate(
        &mut self,
        _tree: &mut Tree,
        layout: Layout<'_>,
        _renderer: &Renderer,
        operation: &mut dyn iced::advanced::widget::Operation,
    ) {
        operation.text(None, layout.bounds(), &self.content);
    }

    fn draw(
        &self,
        tree: &Tree,
        renderer: &mut Renderer,
        _theme: &Theme,
        _style: &renderer::Style,
        layout: Layout<'_>,
        _cursor: mouse::Cursor,
        viewport: &Rectangle,
    ) {
        let State {
            coverage,
            paragraph,
            ..
        } = tree.state.downcast_ref();
        if !coverage.is_enough() {
            return;
        }
        let bounds = layout.bounds();
        let x = if self.is_right {
            bounds.x + bounds.width - paragraph.min_width()
        } else {
            bounds.x
        };
        renderer.fill_paragraph(paragraph, Point::new(x, bounds.y), self.color, *viewport);
    }
}

impl<'a, Message: 'a> From<Passage> for Element<'a, Message> {
    fn from(passage: Passage) -> Self {
        Self::new(passage)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Where the ink of a text begins and ends, relative to its block.
    fn extent(content: &str, width: f32) -> (f32, f32, f32) {
        fonts::install();
        let paragraph = Passage::new(content, 13.0, Color::BLACK, false).fit(width);
        let glyphs = paragraph.buffer().layout_runs().flat_map(|run| run.glyphs);
        let (left, right) = glyphs.fold((f32::MAX, f32::MIN), |(left, right), glyph| {
            (left.min(glyph.x), right.max(glyph.x + glyph.w))
        });
        (left, right, paragraph.min_width())
    }

    #[test]
    fn text_stays_inside_its_block() {
        for content in [
            "Short",
            "قصير",
            "عند الإيقاف يصل كل شيء فورًا",
            "ترسم النافذة. في الحاسوب المحمول توفّر المدمجة طاقة البطارية وتبقى هادئة.",
            "A longer text that needs more than a single line to say what it has to say.",
            "\u{2068}2\u{2069} of \u{2068}5\u{2069} agree, one more is enough, until Thursday, \
             \u{2068}1:17 PM\u{2069}",
            "وافق \u{2068}2\u{2069} من \u{2068}5\u{2069}، يكفي صوت واحد، حتى الخميس، \
             \u{2068}1:17 م\u{2069}، كما اقترح \u{2068}Salim Al Harthy\u{2069} في المجموعة",
        ] {
            for width in [180.0, 230.0, 294.0, 640.0] {
                let (left, right, block) = extent(content, width);
                assert!(left >= -0.5 && right <= block + 0.5, "{content} at {width}");
                assert!(block <= width, "{content} at {width}");
            }
        }
    }
}
